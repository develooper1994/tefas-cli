# Sürümleme ve Yayın Süreci

## Kurallar

- **Tek sürüm numarası.** Rust crate'leri (crates.io), Python paketi
  (`tefas-cli`, wheel'leri GitHub release'inde) ve tarayıcı eklentisi aynı sürümü taşır. Kaynak, kök
  `Cargo.toml` içindeki `[workspace.package] version` alanıdır. Bir crate
  değişmemiş olsa bile tüm crate'ler birlikte (lockstep) yayımlanır.
- **[Semantic Versioning](https://semver.org/lang/tr/).** `MAJOR.MINOR.PATCH`,
  isteğe bağlı ön sürüm eki: `0.3.0-rc.1`, `1.0.0-alpha.2`. 1.0.0'a kadar
  kırıcı değişiklikler MINOR'u artırır (`0.2.x` → `0.3.0`), geri kalan her
  şey PATCH'i. Kütüphanenin API uyumluluk beklentileri için
  [crates/lib/SEMVER_POLICY.md](../crates/lib/SEMVER_POLICY.md) dosyasına bakın.
- **Etiket = sürüm.** Her sürüm, `main` üzerindeki commit'e atılan
  `vX.Y.Z` etiketiyle (ön sürümde `vX.Y.Z-rc.N`) yayımlanır. Etiket yalnızca
  `main`'e birleştirilmiş commit'e atılır; dallarda sürüm etiketi olmaz.
- **CHANGELOG.** Her PR, kullanıcıyı ilgilendiren değişikliği
  [CHANGELOG.md](../CHANGELOG.md) dosyasının `## [Unreleased]` bölümüne yazar
  (`Added` / `Changed` / `Fixed` / `Removed`). GitHub release notları bu
  dosyanın ilgili bölümünden üretilir.

## Dal modeli

| Dal | Ne içerir | Nasıl değişir |
|-----|-----------|---------------|
| `dev` | Geliştirme hattı; bir sonraki sürüme girecek her şey | Özellik dallarından PR ile |
| `main` | Yalnızca yayımlanmış ya da yayımlanmaya hazır kod | Yayın zamanı `dev` → `main` PR'ı ile |
| `feat/...`, `fix/...` | Tek bir değişiklik | `dev`'den açılır, PR ile `dev`'e döner |

- Yeni iş `dev`'den dal açılarak yapılır ve PR `dev`'e açılır:

  ```bash
  git switch dev && git pull --ff-only
  ```

  ```bash
  git switch -c feat/kisa-aciklama
  ```

- Dependabot PR'ları da `dev`'e gelir.
- `main`'e doğrudan commit atılmaz; `main`'e giden tek yol `dev` → `main`
  yayın PR'ıdır. Acil bir düzeltme `main`'den açılan `fix/...` dalıyla
  yapılabilir; yayından sonra `main`, `dev`'e geri birleştirilir.
- CI (`ci.yml`, `sanitizers.yml`, `security.yml`) hem `dev` hem `main`'e
  push'ta ve her PR'da çalışır. Zamanlanmış işler GitHub'ın varsayılan dalında
  (`main`) çalışır.

Sürümün tekrarlandığı yerler (Python crate'i, tarayıcı manifest'i, iç
bağımlılık sürümleri, üç `Cargo.lock`) elle değiştirilmez:

```bash
cargo xtask version show                 # mevcut sürüm
cargo xtask version check                # hepsi aynı mı? (CI her PR'da çalıştırır)
cargo xtask version set 0.3.0            # hepsini günceller, CHANGELOG'u tarihli bölüme çevirir
cargo xtask version notes 0.3.0          # o sürümün CHANGELOG bölümü
```

Python sürümü PEP 440'a maturin tarafından çevrilir (`0.3.0-rc.1` →
`0.3.0rc1`). Tarayıcı manifest'i ön sürüm eki kabul etmediği için yalnızca
`0.3.0` kısmını taşır.

## Yayın adımları

1. `dev` üzerinde (bir dal ve PR ile) sürümü artırın ve CHANGELOG'u gözden geçirin:

   ```bash
   cargo xtask version set 0.3.0
   ```

2. `dev` → `main` PR'ı açın; CI'daki **Version consistency** işi ve
   `release.yml`'nin derleme kontrolü yeşil olmalı. PR'ı `main`'e birleştirin
   (squash değil, merge commit: `dev` ile `main`'in geçmişi ayrışmasın).
3. `main`'in son hâline etiket atıp gönderin:

   ```bash
   git switch main && git pull --ff-only
   git tag -a v0.3.0 -m "tefas 0.3.0"
   git push origin v0.3.0
   ```

4. `release.yml` etiketle başlar:
   - etiketin sürümle ve CHANGELOG'la uyumunu denetler,
   - 5 platform için `tefas` binary'si, Python wheel'leri (abi3) ve sdist üretir,
   - GitHub release'i (binary'ler, wheel'ler, sdist, CHANGELOG notları ve
     `SHA256SUMS.txt`) oluşturur; ön sürüm etiketleri "pre-release" olarak
     işaretlenir,
   - crates'leri bağımlılık sırasıyla crates.io'ya yükler.

   PyPI bu sürecin parçası değildir. Python kullanıcıları wheel'i GitHub
   release'inden kurar (bkz. [README](../README.md#kurulum)). PyPI'a yüklemek
   gerekirse ayrı ve elle çalışan `pypi.yml` workflow'u, etiketi verilen
   release'in wheel'lerini ve sdist'ini yükler (aşağıdaki kurulum gerekir).

Bir yayın işi (örneğin eksik secret yüzünden) başarısız olursa, sorunu
giderdikten sonra aynı çalıştırmada **Re-run failed jobs** yeterlidir; etiketi
silip yeniden atmayın. crates.io'ya yüklenen bir sürüm geri alınamaz
(yalnızca yank edilebilir), düzeltme için yeni bir PATCH sürümü çıkarın.

## İndirilen sürümü doğrulama

GitHub sürüm sayfasındaki bütün paketler ve `SHA256SUMS.txt` için yayın
işi bir GitHub artifact attestation üretir. Dosyaları aynı dizine indirdikten
sonra önce sağlama toplamlarını, ardından paketinizin imzalı kökenini doğrulayın
(örnekteki sürümü indirdiğiniz etiketle değiştirin):

```bash
sha256sum --check SHA256SUMS.txt
gh attestation verify tefas-v1.0.0-rc.1-x86_64-unknown-linux-gnu.tar.gz \
  --repo develooper1994/tefas-cli \
  --signer-workflow develooper1994/tefas-cli/.github/workflows/release.yml \
  --source-ref refs/tags/v1.0.0-rc.1
```

Bu doğrulama adımı [NIST SSDF PS.2.1](https://csrc.nist.gov/pubs/sp/800/218/final)
uygulamasını destekler. [GitHub artifact attestation belgeleri](https://docs.github.com/en/actions/concepts/security/artifact-attestations).

## İlk yayından önce bir kez

- **crates.io:** API token'ı (`publish-new` + `publish-update`) üretin, repo
  ayarlarında `crates-io` environment'ı oluşturun ve token'ı
  `CARGO_REGISTRY_TOKEN` secret'ı olarak ekleyin.
- **PyPI (isteğe bağlı, yalnızca `pypi.yml` için):** pypi.org → *Publishing* →
  *Add a new pending publisher*: proje `tefas-cli`, sahip `develooper1994`,
  repo `tefas-cli`, workflow `pypi.yml`, environment `pypi`. Bu yapılmadan
  `pypi.yml` çalıştırılmaz; etiketli yayın bundan etkilenmez.
- İsteğe bağlı: environment'lar için "required reviewers" ekleyerek her
  yayını elle onaylayabilirsiniz.
