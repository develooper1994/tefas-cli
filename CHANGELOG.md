# Changelog

Bu projedeki tüm önemli değişiklikler bu dosyada tutulur. Biçim
[Keep a Changelog](https://keepachangelog.com/tr-TR/1.1.0/), sürümleme
[Semantic Versioning](https://semver.org/lang/tr/) kurallarına uyar.

Tek sürüm numarası Rust crate'lerini (crates.io), Python paketini (PyPI:
`tefas-cli`) ve tarayıcı eklentisini kapsar. Sürüm süreci:
[docs/RELEASING.md](docs/RELEASING.md).

## [Unreleased]

## [1.0.0] - 2026-12-11

### Added

- `tefas capabilities` and `GET /v1/capabilities` (`tefas serve`): static,
  versioned automation discovery that needs no network access
  ([docs/operations/automation.md](docs/operations/automation.md)).
- Local, read-only price queries over the SQLite archive:
  `tefas query prices` and `GET /v1/datasets/prices`
  (`tefas serve --local --port PORT`). The CLI and HTTP share one service.
- Local archive status: `tefas status --local --format json` and
  `GET /v1/status`, which report only what the archive can prove.
- Price ingestion with receipts: `tefas update prices` (previous Istanbul
  weekday) and `tefas backfill prices --from YYYY-MM-DD --to YYYY-MM-DD`.
  A fully processed run records its completion together with the last batch;
  partial and failed runs keep the previous evidence.
- OpenAPI 3.0.3 description of the local v1 API
  ([docs/openapi.yml](docs/openapi.yml)) and a Python standard-library
  example comparing CLI and HTTP results.

### Changed

- Release: the tag release (`release.yml`) publishes only to crates.io and
  attaches the Python wheels and sdist to the GitHub release; it no longer
  uploads to PyPI. Install the Python package from the release wheels
  (`pip install --no-index --find-links <release assets URL> tefas-cli`).
  PyPI upload is a separate, manual workflow (`pypi.yml`).
- Dependabot opens one grouped PR for all three Cargo lock files.
- CI installs Rust with `rustup` directly instead of the
  `dtolnay/rust-toolchain` action.
- Development moves to the `dev` branch; `main` receives releases only.
  Dependabot PRs target `dev` (docs/RELEASING.md, "Dal modeli").
- Archive: `archive update` records the fund registry (platform status,
  category, founder) on its UTC observation day instead of the market-data
  date; the run report gains `registry_observed_date`.
- Fund page parser: chart allocation and price-history parsing are isolated
  (no change in output).
- `tefas-ffi`: the exported functions are `unsafe extern "C"` with
  documented safety contracts. The C ABI and header do not change; Rust code
  that calls them directly needs an `unsafe` block.
- A shared lint policy (`[workspace.lints]`) and new CI checks: each feature
  on its own (cargo-hack), coverage (cargo-llvm-cov), mutation testing
  (cargo-mutants) and minimal dependency versions. See `docs/quality.md`.

### Fixed

- Security: serde_json 1.0.157 (RUSTSEC-2026-0649, RUSTSEC-2026-0650,
  RUSTSEC-2026-0659); serde 1.0.229 was yanked, now 1.0.230.
- Dependency requirements now name the versions CI tests with. Before,
  `chrono = "0.4"` allowed 0.4.0, which has no `clock` feature, so a fresh
  resolution with old versions did not build.
- MCP tools no longer wrap out-of-range integers (`min_risk: 300` became 44);
  they return an error.
- `snapshot verify` returns an error instead of calling `process::exit`, which
  ended the Python interpreter when run through `tefas_cli.run_cli`.
- FFI: a NUL byte in the output returns an error instead of panicking inside
  `extern "C"` (which aborted the process).
- `url_to_filename` kept an uppercase `.HTML` extension instead of adding
  `.html` again.

## [1.0.0-rc.2] - 2026-12-06

### Changed

- TLS now always verifies server certificates. Legacy insecure settings are rejected; remove them or choose a verified TLS backend.

## [1.0.0-rc.1] - 2026-12-06

First release candidate of the 1.0 API. From 1.0.0 on, breaking changes need
a new major version: [crates/lib/SEMVER_POLICY.md](crates/lib/SEMVER_POLICY.md).

### Changed (breaking)

- The library crates `tefas-api`, `tefas-config`, `tefas-domain`,
  `tefas-usecase`, `tefas-network`, `tefas-http-client`, `tefas-http-config`,
  `tefas-parser`, `tefas-media` and `tefas-image-util` are now modules of
  `tefas`: `tefas::api`, `tefas::config`, `tefas::domain`, `tefas::usecase`,
  `tefas::http`, `tefas::parser`, `tefas::media` (`tefas::media::image`).
  Replace `tefas_parser::` with `tefas::parser::` and so on.
- Every fallible public function returns `tefas::Result<T>` with the new
  `tefas::Error` enum (`Http`, `Blocked`, `Network`, `Parse`, `InvalidInput`,
  `NotFound`, `Io`, `Json`, `Archive`, `Other`) instead of `anyhow::Error`.
  `Error::status()` and `Error::is_transient()` replace downcasting to the
  removed `StatusError`.
- Public enums and structs with public fields are `#[non_exhaustive]`. Build
  them with `Default` plus field assignment or with their constructors
  (`FundpageJob::new`, `QueryJob::new`, `Holding::new`, ...).
- `clap::ValueEnum` derives moved behind the optional `clap` feature; the
  library no longer depends on clap by default.
- Removed features: `tefas-compat` (the compatibility layer is gone) and the
  parser's `return_single_pass` (the single-pass parser is the only path).
- Removed the unused placeholder types `FundIdentity`, `FundProfile`,
  `FundReturns` and `DomainError`.
- `Operation::from_name` / `OperationOld::from_name` look up an operation by
  endpoint name or alias.

### Added

- Every public item is documented (`#![warn(missing_docs)]`); library code
  has no `unwrap`, `panic!` or `todo!` outside tests (enforced by clippy).
- README examples are compiled as doctests.
- `Default` for the input types `ImageRecord`, `PricePoint`, `FundRow` and
  `KapEvent`, plus `ImageRecord::new`; an integration test builds them from
  outside the crate.
- CI: `cargo semver-checks` against the latest release tag; docs check fails on
  references to the removed crates.
- SemVer policy covering the Rust library, the `tefas` command, the Python
  package (`tefas_cli.__all__`) and the HTTP / MCP APIs.
- Python: type stubs for `tefas_cli._native`; classifier
  `Development Status :: 5 - Production/Stable`.

## 0.2.0 - 2026-12-06

Etiketlenmedi ve yayımlanmadı; değişiklikleri 1.0.0-rc.1 ile yayımlanır.

### Added

- Single-source versioning: `cargo xtask version check|set|notes|show`; CI
  fails when a version mirror (Python crate, browser manifest, internal
  dependency pins, lock files) drifts from the workspace version.
- Project-wide `CHANGELOG.md` (replaces `crates/lib/CHANGELOG.md`) and
  `docs/RELEASING.md`. GitHub release notes come from this file.
- Crates renamed to `tefas-*` for crates.io: the library is published as `tefas`,
  the CLI as `tefas-cli` (binary `tefas`); dual licensed MIT OR Apache-2.0.
- `analysis` module: `Fetcher`, fund screening (`ScreenQuery`) with a Turkish
  sentence parser (`parse_natural`), portfolio similarity (`similar`), real
  returns after inflation (`real_return_table`), weekly money flows (`flows`),
  closed/passive fund report (`graveyard`) and a closure-risk score.
- `archive` module (feature `archive`, default on): local SQLite archive of
  daily prices, sizes, allocations, names and statuses; backfill, CSV export,
  read-only SQL, rename history.
- `portfolio` module: value holdings and flag closed, sell-closed and falling
  funds.
- `report` module: KAP disclosure parsing (`parse_kap_events`), HTML price
  timeline with KAP events, weekly Markdown bulletin.
- `fundstatus` moved into the library (`fund_status`, `fund_list`, `fund_changes`).
- CLI: `screen`, `similar`, `real-return`, `flows`, `graveyard`, `archive`,
  `portfolio`, `watch` (Telegram / webhook / GitHub issue), `timeline`,
  `bulletin`, `mcp` (stdio MCP server, 15 tools) and `tui` (feature `tui`,
  off by default); HTTP routes `/screen`, `/similar/{code}`, `/real-return`,
  `/flows`, `/graveyard`, `/history/{code}`, `/mcp-tools`.
- Python package `tefas-cli` (PyO3 + maturin, abi3 wheels): `tefas_cli.Tefas`
  and the `tefas` command.
- `tefas_http_client::looks_like_waf_challenge` is public.
- Seven operations the tefas.gov.tr frontend now calls: `fonTurGetir`,
  `fonGrupGetir`, `fonAlSatEkranValorHesapla`, `fonGnlBlgSiraliGetirDosya`,
  `dagilimSiraliGetirDosya`, `getFplFonTurBazliIslemHacmi`,
  `getFplUyeTipiBazliIslemHacmi` (checked against the live site 2026-12-05).
- `snapshot` module: record every endpoint (request, response, structural
  signature) and verify later that responses keep the same structure.
- CLI: `snapshot record|verify` and `serve` (local HTTP JSON API for scripts
  and AI agents); `bindings/python/tefas_api.py` client for it.
- `status` module: platform status (aktif / işleme kapalı / pasif, with date)
  from `getFplFonList`, buy/sell state parsed from the fund page text
  (`Fon Alımına Kapalı, Fon Bozumuna Açık`, tasfiye, ...), and a fund registry
  diff that reports added, removed, renamed, status-, TEFAS- and
  founder-changed funds.
- CLI: `status`, `funds`, `changes`; HTTP API: `/status/{codes}`, `/funds`,
  `/changes`.
- `.claude/skills/tefas/SKILL.md`: agent skill describing every capability.

### Changed

- HTTP client: wreq 0.16 (5.3.0 was yanked); MSRV is now Rust 1.98.
- rusqlite 0.43 (bundled SQLite with the RUSTSEC-2026-0459 fix).
- `tefas` always enables `tefas-network/tefas-compat`; building any crate with
  `--no-default-features` works again.
- `fonGetiriBazliBilgiGetir` uses the site's current field names
  (`donemGetiri1a`... , `islem: 1`, `calismaTipi: 2`); the old `donem1a`...
  keys made the server return `resultList: null`.
- Default payloads use rolling dates: last business day, previous ISO week
  and previous month. Statistics endpoints returned `data: null` for the old
  empty-string periods, and `fonBuyuklukBazliBilgiGetir` had a hard-coded
  April 2026 range.
- `fonGnlBlgSiraliGetir` defaults to `fonTipi: "YAT"` (null caused a server
  NullPointerException); `fonFiyatBilgiGetir`, `fonProfilDtyGetir`,
  `fonTipiGetir` default to a real fund code (`TLY`).
- HTTP `204 No Content` responses (e.g. `getBanners` with no banners) are
  returned as JSON `null` instead of failing with "invalid JSON".

### Fixed

- `tefas-parser`: the 8000-byte "Fon Bilgisi" window could end inside a
  multi-byte character and panic (found by the new fuzzer).

## 0.1.0 - 2026-05-09

Etiketlenmedi ve yayımlanmadı.

### Added

- Endpoint parallel usage examples for query and fetch workflows.
- Offline fixture-based fundpage parsing example and validation test.
- SemVer policy document for public API compatibility expectations.

### Changed

- Library docs expanded with endpoint workflow guidance and smoke-friendly usage notes.

[Unreleased]: https://github.com/develooper1994/tefas-cli/compare/v1.0.0...HEAD
[1.0.0]: https://github.com/develooper1994/tefas-cli/compare/v1.0.0-rc.2...v1.0.0
[1.0.0-rc.2]: https://github.com/develooper1994/tefas-cli/releases/tag/v1.0.0-rc.2
[1.0.0-rc.1]: https://github.com/develooper1994/tefas-cli/releases/tag/v1.0.0-rc.1
