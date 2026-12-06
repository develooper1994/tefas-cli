# Architecture

## Crate Dependency Graph

```
tefas-cli  (binary: CLI, HTTP API, MCP, TUI)
  └── tefas  (crates/lib: tek kütüphane crate'i)
        ├── api       (Operation/OperationOld descriptor: endpoint, referer, payload)
        ├── config    (AppConfig, AuthConfig, TEFAS default URL/UA/referer)
        ├── domain    (QueryOperationName)
        ├── usecase   (query/fundpage/fetch batch policy ve orkestrasyon planları)
        ├── http      (WAF farkındalıklı istemci: reqwest / hyper / impcurl / wreq; retry, TLS)
        ├── parser    (fon sayfası HTML + Next.js RSC parser'ı)
        ├── media     (getLogo alan eşleme + görsel dönüştürme)
        └── executors, status, fundstatus, analysis, archive, portfolio, report, snapshot, runtime

tefas-ffi    (C ABI giriş noktası, yayımlanmaz)  ──► tefas
tefas-cli (Python, PyO3)                           ──► tefas-cli
tefas-tools  (bağımlılık kurulum yardımcıları, yayımlanmaz)
xtask        (geliştirici komutları: version, bench, fuzz, ...)
```

1.0 öncesinde ayrı crate'ler (`tefas-api`, `tefas-config`, `tefas-domain`,
`tefas-usecase`, `tefas-network`, `tefas-http-client`, `tefas-http-config`,
`tefas-parser`, `tefas-media`, `tefas-image-util`) `tefas` crate'inin
modüllerine taşındı. Böylece tek bir sürümlenen, SemVer kapsamındaki Rust API'si
kaldı: [crates/lib/SEMVER_POLICY.md](../crates/lib/SEMVER_POLICY.md).

Hatalar tek bir tipte toplanır: `tefas::Error` (`#[non_exhaustive]`), `tefas::Result<T>`.

---

## Design Principles

### 0 — Domain + Use-Case ayrımı
Domain tipleri (`tefas::domain`) IO bağımsız tutulur. Komutlara özgü concurrency/pipeline kararları `tefas::usecase` içinde toplanır.

Bu sayede:

- CLI yalnızca adapter görevi görür (arg parse + output render).
- Network/parser değişimleri use-case sınırlarını bozmaz.
- Politikalar (örn. query batch concurrency) test edilebilir hale gelir.

### 1 — Ağ katmanı domain'den ayrı
`tefas::api` yalnızca **ne** isteneceğini tanımlar (endpoint, payload şeması).
**Nasıl** gönderileceği `tefas::http` modülünün sorumluluğundadır.  
Bu sayede network stack'i değiştirmek domain kodunu etkilemez.

### 2 — Tek Backend Parser (fund_page)
`tefas::parser::fund_page::parse_document` tek parse yolunu (`parse_html_text`) kullanır.

Bu sadeleştirme ile:

- Backend seçim/dispatch maliyeti kaldırılır.
- Feature-flag kaynaklı davranış ayrışmaları azaltılır.
- Profil çıktılarında hotspot analizi daha deterministik hale gelir.

`parse_document` her zaman normalize edilmiş `(grouped, meta)` çıktısı döndürür.

### 3 — Config tipik olarak CLI'dan oluşturulur
`AppConfig` CLI argümanlarından inşa edilir ve `NetworkClient`'e geçirilir.  
Kütüphane kullanıcıları `AppConfig::default()` ile başlayıp alanları değiştirerek inşa eder (struct `#[non_exhaustive]` olduğu için literal ile değil).

### 4 — Fuzz workspace izolasyonu
Fuzz hedefleri artık ayrı bir Cargo projesi değildir; doğrudan `xtask` paketinin feature-gated binary hedefleri olarak çalışır.  
Çalıştırma örneği: `cargo run -p xtask --features fuzzing --bin fuzz_parse_document -- -runs=1000`.  
Otomatik smoke fuzz için: `cargo xtask tefas fuzz --dry-run`

### 5 — Veri urunu once, ekran sonra
TEFAS verisi once veri urunleri halinde normalize edilmelidir:

- `fund_snapshot`
- `return_panel`
- `cost_and_management`
- `breadth_and_flow`

Bu veri urunleri daha sonra backtest, risk tarama, turetilmis metrik ve trend tespiti gibi analitiklerin girdisi olur.

---

## Feature Flags

### `tefas`
| Flag | Etkinleştirdiği |
|------|----------------|
| `hyper-backend` (default) | hyper + hyper-util + rustls backend desteği |
| `wreq-backend` (default) | wreq backend desteği (BoringSSL) |
| `archive` (default) | yerel SQLite arşivi (`tefas::archive`) |
| `clap` | public enum'larda `clap::ValueEnum` (CLI kullanır) |
| `native-tls` | reqwest + hyper için OpenSSL (vendored) + hyper-tls; `wreq-backend` ile birlikte linklenemez |

---

## Test Yapısı

| Konum | Tür | Kapsam |
|-------|-----|--------|
| `crates/*/src/**` `#[cfg(test)]` | unit | izole fonksiyon mantığı |
| `crates/lib/tests/compare_datasets.rs` | integration | parser parity + FundPage API |
| `crates/lib/benches/parse_document_bench.rs` | criterion bench | parse throughput |
| `xtask/src/bin/fuzz_*.rs` | libFuzzer | parser + network crash bulma |
| `cargo xtask tefas fuzz --dry-run` | smoke fuzz | tüm operasyon × backend matris testi |

```bash
# Tüm testleri çalıştır
CARGO_HTTP_CAINFO=/etc/ssl/certs/ca-certificates.crt cargo test --workspace

# Bench (HTML raporu üretir)
CARGO_HTTP_CAINFO=/etc/ssl/certs/ca-certificates.crt \
  cargo bench -p tefas --bench parse_document_bench

# Smoke fuzz (gerçek ağ gerekmez)
cargo xtask tefas fuzz --dry-run
```

---

## Açık Kalan İşler

Fikir listesi ve durumları için: [IDEAS.md](IDEAS.md)

- **WAF (F5 bot koruması)** — varsayılan `wreq` backend'i tarayıcı TLS/HTTP2 parmak
  izini taklit ederek korumayı geçiyor (canlı kontrol: 2026-12-05). Engellenirse
  sırasıyla: `-n` ile eşzamanlılığı düşürmek, `--persona desktop-windows`,
  `--backend impcurl` (`curl-impersonate` gerekir, `TEFAS_AUTO_WAF=1` ile otomatik).
  Risk, sitenin korumayı sıkılaştırmasıdır; `site-watch` iş akışı (`snapshot verify`)
  her gece bunu fark eder ve issue açar.
- **Parser fixture parity** — `compare_datasets` için gerçek fon sayfası HTML'leri ve
  beklenen `*_parsed.json` çıktıları repoda yok; test şu an fixture bulamayınca atlanıyor.
- **Low-level HTTP** — araştırma tamamlandı, uygulama opsiyonel
  ([operations/low_level_http.md](operations/low_level_http.md)).

## Parser Tasarım Notları

Fund page parser için son iki tasarım girdisi ayrı belgelerde tutuluyor:

- [parser-hotspot-plan.md](parser-hotspot-plan.md) — regex/string hotspot'larının hangi sırayla ve hangi guardrail'lerle ele alınacağı
- [parser-rsc-legacy-refactor.md](parser-rsc-legacy-refactor.md) — `parse_html_text` içindeki RSC/legacy ayrımının önerilen hedef yapısı
