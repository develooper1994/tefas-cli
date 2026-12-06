# Changelog

Bu projedeki tüm önemli değişiklikler bu dosyada tutulur. Biçim
[Keep a Changelog](https://keepachangelog.com/tr-TR/1.1.0/), sürümleme
[Semantic Versioning](https://semver.org/lang/tr/) kurallarına uyar.

Tek sürüm numarası Rust crate'lerini (crates.io), Python paketini (PyPI:
`tefas-cli`) ve tarayıcı eklentisini kapsar. Sürüm süreci:
[docs/RELEASING.md](docs/RELEASING.md).

## [Unreleased]

## [0.2.0] - 2026-12-06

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

## [0.1.0] - 2026-05-09

### Added

- Endpoint parallel usage examples for query and fetch workflows.
- Offline fixture-based fundpage parsing example and validation test.
- SemVer policy document for public API compatibility expectations.

### Changed

- Library docs expanded with endpoint workflow guidance and smoke-friendly usage notes.

[Unreleased]: https://github.com/develooper1994/tefas-cli/compare/v0.2.0...HEAD
[0.2.0]: https://github.com/develooper1994/tefas-cli/releases/tag/v0.2.0
