# Kod kalitesi ve hata bulma araçları

Bu belge projede kullanılan statik analiz, test ve hata bulma araçlarını,
CI'da nerede çalıştıklarını ve yerelde nasıl çalıştırılacaklarını anlatır.

## Özet

| Araç | Ne bulur | CI | Yerel komut |
|------|----------|----|-------------|
| `rustfmt` | Biçim farkı | `ci.yml` → fmt | `cargo fmt --all` |
| `clippy` + workspace lint'leri | Şüpheli kod, sessiz sayı hataları | `ci.yml` → clippy | `cargo clippy --workspace --all-targets --all-features -- -D warnings` |
| `cargo test` | Davranış hataları | `ci.yml` → test (Linux/macOS/Windows) | `cargo test --workspace` |
| `cargo-hack` | Tek başına derlenmeyen feature'lar | `ci.yml` → features | `cargo hack check --each-feature --no-dev-deps -p tefas -p tefas-cli` |
| `cargo-llvm-cov` | Test edilmeyen kod (kapsam) | `ci.yml` → coverage | `cargo llvm-cov --workspace --html` |
| `cargo-mutants` | Hiçbir testin yakalamadığı değişiklikler | `quality.yml` (PR'da sadece değişen satırlar, haftalık tam) | `cargo mutants -p tefas --file crates/lib/src/http/retry.rs` |
| `-Z direct-minimal-versions` | `Cargo.toml`'daki fazla gevşek alt sürüm sınırları | `quality.yml` → minimal-versions (haftalık) | aşağıya bakın |
| `cargo-semver-checks` | Sürüm numarasıyla uyuşmayan API kırılması | `ci.yml` → semver | `cargo semver-checks -p tefas` |
| Miri | Tanımsız davranış (UB) | `sanitizers.yml` | `MIRIFLAGS=-Zmiri-disable-isolation cargo +nightly miri test -p tefas --no-default-features --lib -- parser:: api::` |
| AddressSanitizer | Bellek hataları (FFI dahil) | `sanitizers.yml` | `RUSTFLAGS=-Zsanitizer=address cargo +nightly test --target x86_64-unknown-linux-gnu -p tefas --no-default-features --lib` |
| `cargo-fuzz` | Parser'ı çökerten girdiler | `fuzz.yml`, `ci.yml` → fuzz-smoke | `cargo xtask tefas fuzz` |
| `cargo-audit`, `cargo-deny` | Güvenlik açığı, lisans, yinelenen bağımlılık | `security.yml` | `cargo deny check` |
| `cargo-machete` | Kullanılmayan bağımlılık | `security.yml` | `cargo machete` |
| `typos`, `shellcheck`, `actionlint`, `zizmor`, CodeQL | Yazım, shell ve workflow hataları | `ci.yml`, ayrı workflow'lar | `typos` |

Araçların kurulumu:

```bash
cargo install --locked cargo-hack cargo-llvm-cov cargo-mutants
```

```bash
rustup component add llvm-tools-preview
```

## Workspace lint politikası

Kök `Cargo.toml` içindeki `[workspace.lints]` bölümü tüm crate'ler için
geçerlidir (her crate `[lints] workspace = true` ile katılır). CI clippy'yi
`-D warnings` ile çalıştırdığı için bu uyarıların her biri derlemeyi kırar.
Lint'in yanlış alarm verdiği, bilinçli bir yerde
`#[expect(clippy::..., reason = "...")]` kullanılır. `allow` yerine `expect`
tercih edilir: neden ortadan kalkarsa derleyici bunu bildirir.

| Lint | Neden |
|------|-------|
| `rust_2018_idioms`, `unused_qualifications` | Güncel sözdizimi, gereksiz yol önekleri |
| `unsafe_op_in_unsafe_fn` | `unsafe fn` içindeki her güvensiz işlem ayrıca `unsafe {}` ile işaretlenir |
| `undocumented_unsafe_blocks` | Her `unsafe` bloğunun üstünde neden doğru olduğunu söyleyen `// SAFETY:` yorumu |
| `cast_possible_truncation`, `cast_possible_wrap`, `cast_sign_loss` | `as` dönüşümleri sessizce keser veya işaret değiştirir. `TryFrom` ya da bilinçli `expect` kullanılır |
| `float_cmp`, `lossy_float_literal` | `f64` eşitliği çoğu zaman hatadır. Bit eşitliği gerekiyorsa `to_bits()` kullanılır |
| `case_sensitive_file_extension_comparisons` | `ends_with(".html")` büyük harfli `.HTML` uzantısını kaçırır |
| `exit` | Kütüphane kodu `process::exit` çağırmaz. Python ve FFI kullanıcısının sürecini öldürür |
| `dbg_macro`, `todo`, `unimplemented` | Unutulmuş hata ayıklama veya yarım kod |
| `mem_forget` | Sızıntılar `ManuallyDrop` ile açıkça yazılır |
| `redundant_clone`, `implicit_clone` | Gereksiz kopyalar |
| `uninlined_format_args` | Okunabilirlik (`cargo clippy --fix` otomatik düzeltir) |

Bilinçli olarak **açılmayanlar**:

- `indexing_slicing`, `string_slice`: Parser binlerce sınırı önceden denetlenmiş
  indeks kullanır. Fuzz testleri bu sınıftaki panikleri zaten arar.
- `let_underscore_must_use`: Bazı ön kontrol çağrılarının sonucu bilerek yok sayılır.
- `missing_errors_doc` (pedantic): 80'den fazla fonksiyon etkilenir. Hata türleri
  `tefas::Error` üzerinde belgelenmiştir.
- `missing_debug_implementations`: İstemci ve executor tipleri için anlamlı değil.

Lint'lerin bulduğu gerçek hatalar (1.0.0-rc.1 sonrası):

- MCP aracında `min_risk: 300` değeri `as u8` ile 44'e dönüşüyordu. Aralık
  dışı tamsayılar artık hata döndürür.
- `snapshot verify`, Python'dan `tefas_cli.run_cli` ile çağrıldığında
  `process::exit` yüzünden yorumlayıcıyı kapatıyordu.
- FFI: çıktıda NUL baytı olunca `extern "C"` içinde panik oluşuyordu, bu da
  süreci sonlandırıyordu. Artık hata kodu döner.
- `PAGE.HTML` adresi `PAGE.HTML.html` dosyasına kaydediliyordu.

## Kapsam (coverage)

```bash
cargo llvm-cov --workspace --html
```

Rapor `target/llvm-cov/html/index.html` altındadır. CI eşik uygulamaz. Özet
tablo job sayfasına yazılır, `lcov.info` artifact olarak yüklenir (VS Code
"Coverage Gutters" gibi eklentiler bu dosyayı okur).

## Mutasyon testi

`cargo-mutants` kodda küçük değişiklikler yapar (`+` yerine `-`, fonksiyonun
`Default::default()` döndürmesi vb.) ve testleri çalıştırır. Testler hâlâ
geçiyorsa ("missed" mutant), o davranışı hiçbir test doğrulamıyor demektir.

```bash
cargo mutants -p tefas --file crates/lib/src/http/retry.rs
```

Sonuçlar `mutants.out/` altındadır (`missed.txt`, `caught.txt`). Tam çalıştırma
uzun sürer. CI haftalık olarak dört parçaya bölerek çalıştırır, PR'larda ise
yalnızca değişen satırları dener. Şimdilik yalnızca rapor verir: kaçan mutantlar
job özetine yazılır ama job'u kırmaz, çünkü mevcut testler mutasyon testine
göre yazılmadı. Kullanım hatası veya değişmemiş kodda testlerin kırılması job'u
kırar (`.github/scripts/mutants-summary.sh`). PR'daki kontrolün yerel karşılığı:

```bash
git diff origin/main...HEAD -- '*.rs' > pr.diff
```

```bash
cargo mutants --in-diff pr.diff --workspace
```

## Minimum bağımlılık sürümleri

Kullanıcılar bizim `Cargo.lock` dosyamızı değil, `Cargo.toml`'daki
gereksinimlerin izin verdiği sürümleri alır. `foo = "1.2"` yazıp 1.5'te
gelen bir API'yi kullanmak, kullanıcıda derleme hatasına yol açar. Bu kontrol ilk
çalıştırıldığında tam olarak bunu buldu: `chrono = "0.4"` 0.4.0'a izin veriyordu,
ama o sürümde `clock` feature'ı yok. Bu yüzden `[workspace.dependencies]`
altındaki alt sınırlar, CI'da test edilen (`Cargo.lock`'taki) sürümlere
yükseltildi. Yeni bir bağımlılık eklerken de test edilen sürüm yazılır
(`"1"` değil `"1.0.105"` gibi). Kontrol için
(nightly gerekir, `Cargo.lock` değişir; sonra geri alın):

```bash
cargo +nightly update -Z direct-minimal-versions
```

```bash
cargo check --workspace --all-targets
```

```bash
git checkout Cargo.lock
```
