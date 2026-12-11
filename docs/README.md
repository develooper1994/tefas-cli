# Documentation Index

Tüm teknik belgeler bu dizin altındadır.

---

## 📐 Architecture

| Belge | İçerik |
|-------|--------|
| [architecture.md](architecture.md) | Crate bağımlılık grafiği, sorumluluk sınırları, domain + use-case katman ayrımı |
| [migration-map.md](migration-map.md) | Legacy shell akışları → yeni CLI flag eşlemesi |
| [parser-hotspot-plan.md](parser-hotspot-plan.md) | Parser regex/string hotspot'ları için ölçüm odaklı optimizasyon planı |
| [parser-rsc-legacy-refactor.md](parser-rsc-legacy-refactor.md) | Fund page parser içinde RSC ve legacy akışlarını ayıran refactor taslağı |
| [quality.md](quality.md) | Lint politikası, cargo-hack, kapsam, mutasyon testi, sanitizer ve fuzz araçları |

---

## ⚡ Operations (CLI Kullanımı)

| Belge | İçerik |
|-------|--------|
| [operations/automation.md](operations/automation.md) | English CLI, HTTP and MCP examples for automation |
| [operations/quickstart.md](operations/quickstart.md) | Hızlı başlangıç örnekleri |
| [operations/reference.md](operations/reference.md) | Tüm flag ve davranış referansı |
| [operations/README.md](operations/README.md) | Operations bölümü giriş noktası |
| [operations/low_level_http.md](operations/low_level_http.md) | Low-level HTTP kontrol araştırması (libcurl, raw socket) |
| [operations/profiling.md](operations/profiling.md) | Criterion + samply ile darboğaz analizi ve iteratif optimizasyon döngüsü |
| [usage.md](usage.md) | Tools namespace altındaki script koruma ve yardımcı kullanım notları |
| [ProtectingScripts.md](ProtectingScripts.md) | `cargo xtask tools protect` ile script koruma/obfuscation seçenekleri |

---

## 🗃️ Takasbank API

| Belge | İçerik |
|-------|--------|
| [api/INPUT_OUTPUT_FIELDS.md](api/INPUT_OUTPUT_FIELDS.md) | Alan bazlı girdi/çıktı notları |

---

## Navigasyon

- Projeye yeni başlıyorsanız → [operations/quickstart.md](operations/quickstart.md)
- Mimariyi anlamak istiyorsanız → [architecture.md](architecture.md)
- Belirli bir flag arıyorsanız → [operations/reference.md](operations/reference.md)
- Network backend seçimi → [operations/low_level_http.md](operations/low_level_http.md)
- Sürüm çıkarmak / yayınlamak → [RELEASING.md](RELEASING.md)
- Workspace kökü → [../README.md](../README.md)
- Rust kütüphanesi (`tefas`) → [../crates/lib/README.md](../crates/lib/README.md)
- SemVer politikası → [../crates/lib/SEMVER_POLICY.md](../crates/lib/SEMVER_POLICY.md)
