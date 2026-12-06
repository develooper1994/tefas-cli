# tefas

TEFAS / Takasbank fon veri araçları için Rust workspace'i.

CLI, Takasbank JSON API'sine karşı ham HTTP istekleri gönderir; scraping yoktur.
Sonuçlar JSON veya okunabilir text olarak çıktılanır.

---

## Kurulum

```bash
# Rust (crates.io): `tefas` komutunu kurar
cargo install tefas-cli

# Terminal paneli (TUI) dahil — varsayılan derlemede kapalıdır
cargo install tefas-cli --features tui

# Python (PyPI): Python API + aynı `tefas` komutu (Linux/macOS/Windows wheel'leri)
pip install tefas-cli
pip install "tefas-cli[pandas]"   # DataFrame yardımcısıyla
```

Hazır binary'ler (Linux x86_64/aarch64, macOS arm64/x86_64, Windows x86_64) her `v*`
sürümünde [GitHub Releases](https://github.com/develooper1994/tefas-cli/releases) sayfasına
eklenir. Kaynaktan derlemek için Rust 1.98+ gerekir; varsayılan HTTP istemcisi (wreq,
BoringSSL) `cmake` ve `clang` ister (Windows'ta ayrıca NASM).

| Cargo feature (`tefas-cli`) | Varsayılan | Açıklama |
|---|---|---|
| `wreq-backend` | açık | BoringSSL tabanlı, tarayıcı parmak izli HTTP istemcisi |
| `hyper-backend` | açık | hyper + rustls istemcisi |
| `archive` | açık | SQLite arşivi (`archive`, `graveyard --db`, `timeline --db`) |
| `tui` | **kapalı** | `tefas tui` terminal paneli (ratatui) |
| `native-tls` | kapalı | Sistem TLS kütüphanesi (OpenSSL vendored; `wreq-backend` ile aynı binary'de linklenemez, `--no-default-features` ile kullanın) |

---

## Hızlı Başlangıç

`xtask` geliştirme otomasyonu içindir. Normal kullanımda doğrudan CLI çalıştırın.

```bash
# Günlük kullanım (xtask yok)
cargo run -q -p tefas-cli -- fundpage AC5 TLY AFT --network-concurrency 1 --parse-concurrency 8 --output result.json --save-html ./html-out

# Release binary ile kullanım
cargo build --release -p tefas-cli
./target/release/tefas fundpage AC5 TLY AFT --network-concurrency 1 --parse-concurrency 8 --output result.json --save-html ./html-out

# Çıktı doğrulama: WAF rejection yakala
grep -R "Request Rejected" ./html-out/*.html
```

```bash
# Fon sayfalarını paralel çek ve parse et
cargo run -q -p tefas-cli -- fundpage AC5 TLY AFT

# Ham HTML'leri bir klasöre yedekle
cargo run -q -p tefas-cli -- fundpage AC5 TLY --save-html ./backups

# Takasbank API operasyonlarını listele
cargo run -q -p tefas-cli -- query --list

# Belirli bir operasyonun giriş alanlarını gör
cargo run -q -p tefas-cli -- query --info fonBilgiGetir

# Birden fazla operasyon (sonuçlar tek JSON'da birleşir)
cargo run -q -p tefas-cli -- query fonBilgiGetir getBanners

# Payload alanı override
cargo run -q -p tefas-cli -- query fonBilgiGetir --set fonKodu=AC5

# Endpoint çağrılarında paralellik (bounded async)
cargo run -q -p tefas-cli -- query fonBilgiGetir getBanners fonGetiriBazliBilgiGetir --network-concurrency 8

# Birden fazla URL'yi paralel çek
cargo run -q -p tefas-cli -- fetch https://www.tefas.gov.tr https://www.takasbank.com.tr --output ./html_dump

# Fetch hattında paralellik (bounded async)
cargo run -q -p tefas-cli -- fetch https://www.tefas.gov.tr https://www.takasbank.com.tr https://www.takasbank.com.tr/tr/veri --network-concurrency 8 --output ./html_dump

# Yerel HTML dosyalarını parse et
cargo run -q -p tefas-cli -- parse tefas_fetched.html other_fund.html

# Logo PNG olarak kaydet
cargo run -q -p tefas-cli -- logo AC5 TLY --format png
```

Daha fazla örnek: [docs/operations/quickstart.md](docs/operations/quickstart.md)

### Endpoint Kaydı ve Yeniden Sınama (`snapshot`)

TEFAS sitesi API'sini habersiz değiştirebiliyor (alan adları değişiyor, yeni
endpoint'ler geliyor). `snapshot` komutu tüm endpoint'leri bir kez çağırıp
diske kaydeder; daha sonra aynı istekleri tekrar gönderip yanıt yapısını
karşılaştırır.

```bash
# Tüm tefas.gov.tr operasyonlarını kaydet → datasets/snapshots/<operasyon>/
#   request.json  (gönderilen endpoint + payload)
#   response.json (yanıt; diziler ilk 5 elemana kısaltılır, --full ile tamamı)
#   paths.json    (yanıtın yapısal imzası: resultList[].fonKodu ...)
cargo run -q -p tefas-cli -- snapshot record

# Kaydedilen istekleri tekrar gönder, yapıyı karşılaştır.
# Alan kaybolursa CHANGED, boş/null dönerse EMPTY, hata varsa ERROR → çıkış kodu 1
cargo run -q -p tefas-cli -- snapshot verify

# Bugünün varsayılan payload'larıyla sına ve kaydı güncelle
cargo run -q -p tefas-cli -- snapshot verify --fresh-payload --update

# CI için JSON rapor
cargo run -q -p tefas-cli -- snapshot verify --format json
```

### Yerel HTTP API (`serve`) — script'ler ve yapay zeka ajanları için

CLI dışında kod yazarak (ör. "code act" yapan bir AI ajanı) veri çekmek için
tüm operasyonlar yerel bir JSON API olarak sunulur:

```bash
cargo run -q -p tefas-cli -- serve            # http://127.0.0.1:8787
```

| İstek | Açıklama |
|---|---|
| `GET /` | Rota listesi ve örnekler (makine okunabilir) |
| `GET /operations` | Tüm operasyonlar, endpoint'leri ve varsayılan payload'ları |
| `GET /query/{op}?alan=değer` | Operasyonu çalıştır; query parametreleri payload alanlarını ezer |
| `POST /query/{op}` | JSON gövde payload alanlarını ezer (`?replace=true` ile gövde payload'ın tamamı olur) |
| `GET /fund/{kod}` | Fon detay sayfasını çekip parse eder |
| `GET /status/{kodlar}` | Platform durumu + alım/satım açık mı (virgülle ayrılmış kodlar, `?page=false`) |
| `GET /funds?status=kapali` | Platform fon listesi (`aktif`, `kapali`, `pasif`, `all`) |
| `GET /changes` | Kayıtlı fon listesine göre eklenen/kalkan/adı ya da durumu değişen fonlar |

```bash
curl "http://127.0.0.1:8787/query/fonUnvanAra?aramaMetni=tera"
curl "http://127.0.0.1:8787/query/fonFiyatBilgiGetir?fonKodu=TLY&periyod=12"
curl "http://127.0.0.1:8787/query/getFplUyeBazliIslemHacmi?yil=2026&hafta=48"
```

Yanıt biçimi: `{"operation", "payload" (gönderilen), "status": "ok|empty|error", "message", "data" (ham TEFAS yanıtı)}`.

Python'dan (yalnızca standart kütüphane): [bindings/python/tefas_api.py](bindings/python/tefas_api.py)

```python
from tefas_api import TefasAPI
api = TefasAPI()
api.query("fonBilgiGetir", fonKodu="TLY")
api.fund("TLY")
api.status("TLY")      # platform_status, since, trading.buy_open / sell_open
```

### Fon Durumu ve Değişiklik Takibi (`status`, `funds`, `changes`)

"İşleme kapatıldı", "alıma kapalı, satıma açık", "pasif", "adı değişti" gibi
durumlar yapılandırılmış olarak çıkarılır:

```bash
cargo run -q -p tefas-cli -- status TLY AAL
# TLY  TERA PORTFÖY BİRİNCİ SERBEST FON
#   platform : İŞLEME KAPALI (since 2025-07-04)
#   trading  : alım kapalı, satım kapalı  [Fon Alımına Kapalı, Fon Bozumuna Kapalı]
cargo run -q -p tefas-cli -- funds --status kapali          # işleme kapalı fonlar
cargo run -q -p tefas-cli -- changes                        # ilk çalıştırma: datasets/fund-registry.json oluşturur
cargo run -q -p tefas-cli -- changes --no-update            # sonraki: eklenen/kalkan/adı-durumu-kurucusu değişen fonlar
```

- Platform durumu ve tarihi `getFplFonList` (durum 1 aktif, 2 işleme kapalı, 0 pasif) listelerinden,
  alım/satım durumu fon sayfasındaki metinden (`Fon Alımına Kapalı, Fon Bozumuna Açık` vb.) gelir.
- `changes` ~2.5 bin fonu 6 istekle yakalar; dosyayı saklayıp düzenli çalıştırınca ad ve durum değişiklikleri görünür.

### Analiz Komutları

```bash
# Doğal dille fon tarama (Türkçe cümle → filtre) veya bayraklarla
tefas screen "son 1 yılda %50+ getiri, ücret %2 altı, TEFAS'ta işlem gören hisse fonları"
tefas screen --type YAT --category altın --min-return 1y:40 --max-fee 2 --tefas

# Fon röntgeni: portföyü en çok benzeyen fonlar; --cheaper ile yalnızca daha düşük ücretliler
tefas similar AAL --cheaper --top 5

# Gerçek getiri: TÜFE ve yönetim ücreti sonrası sıralama
tefas real-return --cpi 32.9 --period 1y --type YAT --top 20

# Para akışı: TEFAS/BEFAS haftalık işlem hacmi, fon türüne göre önceki haftayla kıyas
tefas flows --platform befas

# Mezarlık raporu: kurucu ve yıla göre kapanan/pasif fonlar (+ arşivden kapanma riski)
tefas graveyard --db tefas.sqlite --days 180
```

### Arşiv, Portföy ve Nöbetçi

```bash
# Zaman makinesi: günlük fiyat, büyüklük, dağılım, ad ve durumları SQLite'a yaz
tefas archive update --db tefas.sqlite
tefas archive backfill --db tefas.sqlite --from 2025-01-01
tefas archive query --db tefas.sqlite "SELECT * FROM prices WHERE code='TLY' ORDER BY date DESC"
tefas archive renames --db tefas.sqlite   # eski fon adları
tefas archive export --db tefas.sqlite --out dataset   # tablo başına CSV
tefas archive stats --db tefas.sqlite

# Portföyüm: `KOD ADET [MALİYET]` satırları veya JSON; kapanan / satışa kapanan /
# sert düşen fonlar işaretlenir
tefas portfolio portfoy.txt --drop 5

# Fon nöbetçisi: değişiklik + portföy uyarısı → Telegram / webhook / GitHub issue
tefas watch --portfolio portfoy.txt --telegram --dry-run
```

`watch` kanalları ortam değişkenlerinden okunur: `TELEGRAM_BOT_TOKEN` + `TELEGRAM_CHAT_ID`,
`TEFAS_WEBHOOK_URL` (Slack/Discord/Teams uyumlu `{"text": ...}`), `GITHUB_TOKEN` +
`GITHUB_REPOSITORY`.

### Raporlar ve Terminal Paneli

```bash
# KAP ile birleşik zaman çizelgesi: fiyat grafiği + kap-cli bildirimleri (tek HTML)
tefas timeline TLY --months 12 --kap kap.json --out tly.html
# --kap-cmd: stdout'a KAP bildirimlerini JSON olarak basan bir komut (ör. kap-cli) çalıştırır
tefas timeline TLY --kap-cmd "<kap-cli komutu>" --db tefas.sqlite

# Haftalık fon bülteni (Markdown): en çok kazandıran/kaybettiren, kapanan/açılan,
# para akışı, öne çıkan KAP bildirimleri
tefas bulletin --out bulten.md --json bulten.json

# Terminal paneli (yalnızca `--features tui` ile derlendiyse)
tefas tui TLY AAL AFT
```

### MCP Sunucusu (Claude Desktop vb.)

`tefas mcp`, stdio üzerinden bir [Model Context Protocol](https://modelcontextprotocol.io)
sunucusu başlatır ve 15 araç sunar: `list_operations`, `query_operation`, `fund_page`,
`fund_status`, `list_funds`, `fund_changes`, `screen_funds`, `similar_funds`, `real_returns`,
`money_flows`, `graveyard`, `price_history`, `portfolio_check`, `weekly_bulletin`,
`archive_query`.

Claude Desktop yapılandırması (`claude_desktop_config.json`; macOS:
`~/Library/Application Support/Claude/`, Windows: `%APPDATA%\Claude\`):

```json
{
  "mcpServers": {
    "tefas": {
      "command": "tefas",
      "args": ["mcp"],
      "env": { "TEFAS_DB": "/home/kullanici/tefas.sqlite" }
    }
  }
}
```

`tefas` PATH'te değilse `command` alanına tam yolu yazın (`cargo install` →
`~/.cargo/bin/tefas`, pip → sanal ortamın `bin/tefas`'ı). Claude Code için:
`claude mcp add tefas -- tefas mcp`. kap-cli'nin MCP/araçlarıyla birlikte kullanıldığında
"TLY ne durumda, KAP'ta son ne dedi?" gibi sorular iki kaynağı birden çağırır.

### Python Paketi

```python
from tefas_cli import Tefas, to_frame

t = Tefas()                         # Rust çekirdeği, ağ istekleri doğrudan tefas.gov.tr'ye
t.status("TLY")
t.screen("son 1 yılda %50+ getiri, ücret %2 altı, hisse")
t.similar("AAL", cheaper=True)
t.real_returns(cpi=32.9)
df = to_frame(t.history("TLY", months=12))   # pandas DataFrame
t.query("fonFiyatBilgiGetir", fonKodu="TLY", periyod=12)
t.call("money_flows", platform="befas")      # herhangi bir MCP aracı

from tefas_cli import TefasAPI      # çalışan bir `tefas serve` için yalnızca stdlib istemci
TefasAPI("http://127.0.0.1:8787").status("TLY")
```

Ayrıntılar: [crates/python/README.md](crates/python/README.md). Paket adı PyPI'da
`tefas-cli`, içe aktarma adı `tefas_cli`'dir.

### Tarayıcı Eklentisi

[extensions/browser](extensions/browser/README.md): TEFAS fon sayfalarına işlem durumu,
"benzer ama daha ucuz fonlar" ve KAP bağlantıları panelleri ekleyen Manifest V3 eklentisi.
Veriyi yerel `tefas serve`'den alır.

### GitHub Actions Otomasyonları

| Workflow | Zaman | İş |
|---|---|---|
| `site-watch.yml` | her gece | `tefas snapshot verify`; TEFAS API yapısı değişirse issue açar/günceller |
| `watch.yml` | hafta içi her gün | `tefas watch` (repo değişkeni `TEFAS_WATCH_ENABLED=true` ise); kayıt dosyası `actions/cache`'te |
| `bulletin.yml` | pazartesi | `tefas bulletin` → artifact + iş özeti |
| `dataset.yml` | haftalık | `archive update` + `archive export` → CSV artifact; `HF_TOKEN` secret'ı ve `HF_DATASET_REPO` değişkeni varsa Hugging Face'e yükler |
| `release.yml` | `v*` etiketi | binary'ler + GitHub release, `cargo publish --workspace` (`CARGO_REGISTRY_TOKEN`), PyPI (trusted publishing) |

### İlgili Proje: kap-cli

Fon fiyatı, getiri, büyüklük ve platform durumu bu depodan (TEFAS) gelir. Fonun KAP tarafı —
bildirimleri (özel durum, izahname/içtüzük değişikliği, unvan değişikliği), tasfiye edilmiş fonlar,
finansal raporlar ve beklenen bildirimler — için [kap-cli](https://github.com/develooper1994/kap-cli)
kullanılır (`python kap.py search <fon>`, `python -m kapetl find <fon>`, `python -m kapetl news <fon>`).
KAP piyasa fiyatı yayımlamadığından kap-cli fiyat için bu depoyu referans gösterir; iki araç birlikte
fonun hem fiyat/veri hem de bildirim geçmişini verir. Örneğin `tefas changes` bir ad veya durum
değişikliği bulduğunda gerekçesini kap-cli ile fonun KAP bildirimlerinde arayın.

### Yapay Zeka Skill'i

[.claude/skills/tefas/SKILL.md](.claude/skills/tefas/SKILL.md) tüm yetenekleri (CLI, operasyonlar,
HTTP API, Python istemcisi, snapshot, durum takibi, tuzaklar) bir AI ajanının kullanabileceği şekilde anlatır.
Claude Code bu repoda açıldığında skill otomatik olarak yüklenir.

### Başka Rust Projesinden Kütüphane Olarak Kullanma

Kütüphane crate'i crates.io'da `tefas` adıyla yayımlanır:

```toml
[dependencies]
tefas = "0.2"
# veya git / path
# tefas = { git = "https://github.com/develooper1994/tefas-cli" }
# tefas = { path = "../tefas-cli/crates/lib" }
```

Kütüphane kullanım örnekleri: [crates/lib/README.md](crates/lib/README.md)

---

## Crate Yapısı
...
```
tefas-cli  ──►  tefas (crates/lib)
       ├── tefas-usecase ──► tefas-domain
       ├── tefas-config
       ├── tefas-api
       ├── tefas-network (compat adapter) ──► tefas-http-client ──► tefas-http-config
       ├── tefas-parser
       └── tefas-media (TEFAS adapter) ──► tefas-image-util
tefas-cli (python, PyO3)  ──►  tefas-cli
```

| Dizin (`crates/`) | Paket (crates.io) | Sorumluluk |
|---|---|---|
| [lib](crates/lib/README.md) | `tefas` | Kütüphane: executor'lar, durum, analiz, arşiv, portföy, raporlar |
| [cli](crates/cli/README.md) | `tefas-cli` | `tefas` komutu (clap), HTTP API (`serve`), MCP sunucusu, TUI |
| [domain](crates/domain/README.md) | `tefas-domain` | IO bağımsız domain modelleri ve hata sınıfları |
| [usecase](crates/usecase/README.md) | `tefas-usecase` | Batch planlama/policy katmanı (query/fundpage/fetch concurrency) |
| [core](crates/core/README.md) | `tefas-config` | `AppConfig`, `AuthConfig` ve TEFAS default URL/UA/referer |
| [api](crates/api/README.md) | `tefas-api` | `Operation` enum, `OperationSpec` (endpoint + referer), varsayılan payload'lar |
| [network](crates/network/README.md) | `tefas-network` | Geriye dönük uyumluluk adaptörü (`pub use http_client::*`) |
| [http-client](crates/http-client/README.md) | `tefas-http-client` | WAF farkındalıklı HTTP istemcisi (wreq / reqwest / hyper / impcurl) |
| [http-config](crates/http-config/README.md) | `tefas-http-config` | HTTP backend / TLS / retry yapılandırma tipleri |
| [parser](crates/parser/README.md) | `tefas-parser` | Fon sayfası parser'ı (HTML + Next.js RSC) |
| [media](crates/media/README.md) | `tefas-media` | TEFAS `getLogo` alan eşleme |
| [image-util](crates/image-util/README.md) | `tefas-image-util` | Görsel dönüştürme |
| [python](crates/python/README.md) | PyPI: `tefas-cli` | PyO3 + maturin Python paketi (ana workspace dışında) |
| [ffi](crates/ffi/README.md) | `tefas-ffi` (yayımlanmaz) | FFI giriş noktası |
| [tools](crates/tools/README.md) | `tefas-tools` (yayımlanmaz) | `install_with_fallback`: apt/dnf/yum/pacman/apk |

---|---|---|
| [tefas-lib](crates/lib/README.md) | `tefas-lib` (`lib name: tefas`) | CLI facade + executor katmanı (`run_fundpage_batch`, `run_query_batch`, `run_fetch_batch`) |
| [tefas-domain](crates/domain/README.md) | `tefas-domain` | IO bağımsız domain modelleri ve hata sınıfları |
| [tefas-usecase](crates/usecase/README.md) | `tefas-usecase` | Batch planlama/policy katmanı (query/fundpage/fetch concurrency) |
| [tefas-core](crates/core/README.md) | `tefas-config` | `AppConfig`, `AuthConfig` ve TEFAS default URL/UA/referer |
| [tefas-funds](crates/api/README.md) | `tefas-api` | `Operation` enum (32 varyant), `OperationSpec` (endpoint + referer) |
| [tefas-network](crates/network/README.md) | `tefas-network` | Geriye dönük uyumluluk adaptörü (`pub use http_client::*`) |
| [tefas-page](crates/parser/README.md) | `tefas-parser` | HTML parser: lol→html5ever→tl→regex fallback zinciri |
| [tefas-cli](crates/cli/README.md) | `tefas-cli` | CLI binary (clap), tüm crate'leri koordine eder |
| [tefas-ffi](crates/ffi/README.md) | `tefas-ffi` | FFI giriş noktası (CLI default build zincirinde zorunlu değil) |
| [tefas-media](crates/media/README.md) | `tefas-media` | TEFAS `getLogo` alan eşleme (dönüşüm shared `image-util` ile) |
| [tefas-tools](crates/tools/README.md) | `tefas-tools` | `install_with_fallback`: apt/dnf/yum/pacman/apk |

---

## Dokümantasyon

| Belge | İçerik |
|-------|--------|
| [docs/README.md](docs/README.md) | Dokümantasyon dizini |
| [docs/architecture.md](docs/architecture.md) | Crate bağımlılık grafiği, tasarım kararları |
| [docs/IDEAS.md](docs/IDEAS.md) | Fikirler ve yol haritası (uyarılar, analiz, MCP, arşiv, TUI) |
| [docs/operations/quickstart.md](docs/operations/quickstart.md) | Hızlı kullanım örnekleri |
| [docs/operations/reference.md](docs/operations/reference.md) | Tüm flag ve davranış referansı |
| [docs/operations/low_level_http.md](docs/operations/low_level_http.md) | Low-level HTTP araştırması |
| [docs/api/INPUT_OUTPUT_FIELDS.md](docs/api/INPUT_OUTPUT_FIELDS.md) | API alan referansı |
| [crates/http-client/README.md](crates/http-client/README.md), [crates/http-config/README.md](crates/http-config/README.md), [crates/image-util/README.md](crates/image-util/README.md) | Ortak crate'ler (http-config/http-client/image-util) |
| [crates/http-client/README.md](crates/http-client/README.md) | Taşınan ağ/TLS backend katmanı |
| [crates/http-config/README.md](crates/http-config/README.md) | Taşınan HTTP config katmanı |

---

## Geliştirme

### Build & Test

```bash
# Hızlı yol (default-members = tefas-cli): yalnız CLI + transitif bağımlılıkları
CARGO_HTTP_CAINFO=/etc/ssl/certs/ca-certificates.crt cargo check
CARGO_HTTP_CAINFO=/etc/ssl/certs/ca-certificates.crt cargo test

# Tüm workspace (ffi/xtask/diger crate'ler dahil)
CARGO_HTTP_CAINFO=/etc/ssl/certs/ca-certificates.crt cargo check --workspace
CARGO_HTTP_CAINFO=/etc/ssl/certs/ca-certificates.crt cargo test --workspace

# Criterion benchmark (tefas-parser)
CARGO_HTTP_CAINFO=/etc/ssl/certs/ca-certificates.crt cargo bench -p tefas-parser
```

### TLS Profilleri

Runtime varsayılanı `wreq` backend + `rustls` TLS seçeneğidir; default feature seti `hyper` ve `wreq` backendlerini derler:

```bash
cargo check --workspace   # default features
```

Hyper + NativeTLS profili sistem TLS kütüphanelerini gerektirir:

```bash
cargo run -q -p tefas-cli --features native-tls -- \
  --backend hyper --tls nativetls query fonBilgiGetir
```

> `wreq` backend kendi BoringSSL parmak izini kullanır; `--tls` seçimi bu backend için etkisizdir.
> `hyper` backend `--tls insecure` seçeneğini desteklemez; bunun için `--backend reqwest --tls insecure` kullanın.

### İmpersonation (curl-impersonate)

Farklı OS/cihaz tarayıcısı kimliklerini taklit etmek için persona preset'leri:

```bash
cargo run -q -p tefas-cli -- \
  --backend impcurl --persona ios query fonBilgiGetir
```

Manuel hedef:

```bash
cargo run -q -p tefas-cli -- \
  --backend impcurl --impersonate chrome136 query fonBilgiGetir
```

### Fuzz

`fuzz/` dizini [cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz) hedeflerini içerir
(nightly gerekir): `parse_document`, `looks_like_waf_challenge`, `parse_trading_text`,
`parse_natural`, `parse_kap_events`.

```bash
cargo install cargo-fuzz
cargo +nightly fuzz run parse_natural fuzz/corpus/parse_natural fuzz/seeds/parse_natural -- -max_total_time=60
cargo run -p xtask --features fuzzing --bin fuzz_parse_document -- -runs=1000   # eski libFuzzer binary'si
```

Smoke fuzz (ağ gerektirmez):

```bash
cargo xtask tefas fuzz --dry-run

# Yuksek eszamanli fundpage + parse smoke (ag + parse birlikte)
cargo xtask tefas load-smoke --fund-count 30 --network 24 --parse 16 --runs 1 --warmup 0
```

---

### Kalite Kontrol (CI)

Her PR'da: `cargo fmt`, `clippy -D warnings` (tüm feature'lar, varsayılan ve
`--no-default-features`), Linux/macOS/Windows testleri, MSRV (1.98), `RUSTDOCFLAGS=-D warnings`
ile rustdoc, `cargo publish --dry-run`, cargo-deny (advisories, lisanslar, bans, kaynaklar),
cargo-audit, cargo-machete, typos, Miri (`tefas-parser`, `tefas-api`), AddressSanitizer +
LeakSanitizer (parser/api/lib), kısa fuzz koşusu, CodeQL (Rust, Python, JS, Actions), zizmor
(workflow denetimi), Python (ruff, maturin, pytest) ve eklenti denetimi. Fuzz, sanitizer ve
güvenlik işleri ayrıca zamanlanmış olarak daha uzun süre çalışır; Dependabot cargo, pip ve
GitHub Actions bağımlılıklarını izler.

```bash
# Yerelde aynı kontroller
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
cargo deny check
MIRIFLAGS=-Zmiri-disable-isolation cargo +nightly miri test -p tefas-parser -p tefas-api --lib
```

## Lisans

MIT veya Apache-2.0 (tercihinize göre): [LICENSE-MIT](LICENSE-MIT), [LICENSE-APACHE](LICENSE-APACHE).

## Yardım

```bash
cargo run -q -p tefas-cli -- --help
cargo run -q -p tefas-cli -- fundpage --help
cargo run -q -p tefas-cli -- query --help
cargo run -q -p tefas-cli -- fetch --help
cargo run -q -p tefas-cli -- parse --help
cargo run -q -p tefas-cli -- logo --help
```

Profiling ve handoff notlari: [docs/operations/profiling.md](docs/operations/profiling.md)


## TODO

### Simdiki Durum
- Parity ve parser testleri: yesil

### Sonraki Isler (Perf-Only)
- [x] Her degisiklikte zorunlu gate: `cargo test -p tefas-parser` + `compare_datasets`.

### Handoff Komutlari

```bash
# 1) Perf-only otomatik kosu
cargo xtask tefas bench \
	--measure 1 \
	--warmup 1 \
	--filter 'parse_document/AC5'

# 2) Son kosunun perf raporunu ac
latest="$(ls -1 target/perf-artifacts | tail -n 1)"
sed -n '1,200p' "target/perf-artifacts/$latest/perf_report.txt"

# 3) Tum dataset sayfalari benchmark/perf ozeti
cat "target/perf-artifacts/$latest/bench_summary.txt"

# 4) Gerekirse samply ac
cargo xtask tefas bench --samply
```

### Notlar
Operasyonel profiling notlari: [docs/operations/profiling.md](docs/operations/profiling.md)
- Perf raporunda ilk hedef regex backtracking maliyeti ve HTML etiket temizleme/parse gecisleri.