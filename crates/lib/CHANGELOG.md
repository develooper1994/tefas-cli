# Changelog

All notable changes to the `tefas` library crate are documented in this file.

## [Unreleased]

### Added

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

### Earlier

- Endpoint parallel usage examples for query and fetch workflows.
- Offline fixture-based fundpage parsing example and validation test.
- SemVer policy document for public API compatibility expectations.

### Changed

- Library docs expanded with endpoint workflow guidance and smoke-friendly usage notes.
