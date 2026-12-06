---
name: tefas
description: Get Turkish investment/pension fund data from tefas.gov.tr with the tefas-cli tool (CLI, local HTTP API or Python client) - fund prices, returns, sizes, portfolio breakdown, founders, TEFAS/BEFAS trading statistics, fund detail pages, and fund status (işleme kapalı, alım kapalı / satım açık, pasif, adı değişti, yeni/kaldırılan fon). Use for any question about TEFAS funds ("TLY fiyatı", "fon getirileri", "hangi fonlar işleme kapalı", "fonun adı değişti mi", "BEFAS işlem hacmi"), or when re-testing the tefas.gov.tr endpoints.
---

# TEFAS data with tefas-cli

The repo is a Rust workspace. The binary is `tefas` when installed
(`cargo install tefas-cli`, `pip install tefas-cli`, or `cargo install --path crates/cli`); in a dev checkout run
`cargo run -q -p tefas-cli -- <args>` or the built `target/debug/tefas(.exe)`.
Below, `tefas` means whichever of these you use.

Pick the interface that fits:

| Need | Use |
|---|---|
| One-off answer in a shell | CLI (`tefas status TLY`, `tefas query ...`) |
| Code / notebook / agent loop | `tefas serve` + HTTP or `bindings/python/tefas_api.py` |
| Rust program | `tefas` lib crate (`crates/lib`: `NetworkClient`, `Operation`, `tefas::status`, `tefas::snapshot`) |

Global flags go **before** the subcommand: `tefas -q --pretty query ...`.
Use `-q` to keep stderr clean when parsing output.

## 1. Fund status (open / closed / renamed)

```sh
tefas status TLY AAL            # human readable
tefas status TLY --format json  # structured
tefas status TLY --no-page      # platform lists only (fast, no buy/sell state)
```

JSON row: `code, name, founder, platform_status (aktif | isleme_kapali | pasif | null),
platform_status_text, since (YYYY-MM-DD), listed_on_tefas, trading{text, on_tefas,
buy_open, sell_open, liquidation, summary}`.

- `platform_status` comes from `getFplFonList` (the "İşleme Kapalı Fonlar" pages);
  `since` is the date of the last status change.
- `trading` is parsed from the fund page text ("Fon Alımına Kapalı, Fon Bozumuna Açık",
  "TEFAS'ta işlem görüyor", "Tasfiye ..."). `buy_open`/`sell_open` are `null` when the
  text doesn't say. `summary` is Turkish, e.g. `alım kapalı, satım açık`.
- A fund missing from all three lists has `platform_status: null`, `listed_on_tefas: false`.

```sh
tefas funds --status kapali     # aktif | kapali | pasif | all  (aliases: isleme_kapali, closed, ...)
tefas changes                   # diff vs datasets/fund-registry.json, then save new capture
tefas changes --no-update       # diff only, keep the saved registry
tefas changes --state my.json --format json
```

`changes` captures ~2.5k funds (YAT/EMK/BYF returns lists + 3 platform lists, 6
requests). First run only creates the baseline. Change kinds: `added`, `removed`,
`renamed` (title differs beyond case/whitespace), `status_changed`
(aktif/isleme_kapali/pasif), `tefas_changed` (TEFAS'ta işlem görüyor or not),
`founder_changed`. To detect renames over time, run it periodically and keep the
registry file.

## 2. Raw API operations

```sh
tefas query --list                         # all operations + descriptions
tefas query --info fonFiyatBilgiGetir      # endpoint, default payload
tefas query fonFiyatBilgiGetir -s fonKodu=TLY -s periyod=12
tefas query fonGetiriBazliBilgiGetir -s fonTipi=EMK
tefas query getFplFonList --payload '{"durum":"2","dil":"TR"}'
```

`-s KEY=VALUE` overrides one field of the default payload; the value is parsed as
JSON when possible, so `-s periyod=12` sends a number and a string needs JSON quotes:
`-s 'yil="2026"' -s 'hafta="48"'`. `--payload` replaces the whole payload. (The HTTP
API's `GET /query` keeps a value as a string when the default field is a string.)
Output is the raw TEFAS JSON (`{"data": ...}` usually).

Most useful operations (payload keys in brackets):

- Funds: `fonUnvanAra` search by name [aramaMetni, fonTip], `fonBilgiGetir` [fonKodu],
  `fonFiyatBilgiGetir` price series [fonKodu, periyod months], `fonProfilDtyGetir`
  profile + portfolio [fonKodu, periyod], `fonGetiriBazliBilgiGetir` returns table
  [fonTipi YAT|EMK|BYF, islem 1=TEFAS/0=non-TEFAS/null=all, donemGetiri*],
  `fonBuyuklukBazliBilgiGetir` sizes, `fonYonetimBazliBilgiGetir` fees,
  `fonGnlBlgSiraliGetir(Dosya)` / `dagilimSiraliGetirT(Dosya)` general info and
  allocation (Dosya = no paging), `fonAlSatEkranValorHesapla` settlement dates
  [islemTip A|S, fonKodu].
- Reference lists: `fonKurucuGetir`, `fonTipiGetir`, `fonTurGetir`, `fonGrupGetir`,
  `fonUnvanGetir`, `fonDetayGetir`, `fonTurDnmGetiriGetir`.
- Platform statistics (FPL = TEFAS, BEFAS = pension platform): `getFplFonList`
  [durum 1 aktif / 2 işleme kapalı / 0 pasif], `getFpl*IslemHacmi`,
  `getBefas*IslemHacmi` [yil, hafta], `getFplFonTuruBazindaFonSayisi`,
  `getFplIslemYapanKurumAdet`, `getFplMkkStokBakiye` [yil, ay], `getFplHaftaList`
  [yil, ay], `getFplToplamIslemHacmi` [basYil..bitHafta].
- Other: `fonTefasDuyuruGetir` announcements, `getLogo` [memberCodes], `getBanners`.

Fund detail page (everything shown on `/tr/fon-detayli-analiz/<CODE>`, parsed):

```sh
tefas fundpage TLY AAL --output out/     # one JSON per fund
tefas fundpage TLY --fields              # list the JSON paths available
```

## 3. HTTP API for code (code-act)

```sh
tefas serve                      # http://127.0.0.1:8787 (or --addr / TEFAS_SERVE_ADDR)
```

| Route | Purpose |
|---|---|
| `GET /` | route list + examples |
| `GET /operations`, `/operations/{name}` | operations with default payloads |
| `GET /query/{name}?k=v` | query params override payload fields |
| `POST /query/{name}` | JSON body overrides fields; `?replace=true` = whole payload |
| `GET /fund/{code}` | parsed fund page |
| `GET /status/{codes}` | comma separated, `?page=false` to skip detail page |
| `GET /funds?status=kapali` | platform list |
| `GET /changes` | diff vs `datasets/fund-registry.json` (`?update=false`) |

`/query` responses: `{operation, payload, status: ok|empty|error, message, data}`.

Python (stdlib only, `TEFAS_API_URL` env overrides the address):

```python
import sys; sys.path.insert(0, "bindings/python")
from tefas_api import TefasAPI
api = TefasAPI()
api.query("fonFiyatBilgiGetir", fonKodu="TLY", periyod=12)
api.status("TLY", "AAL")        # [{platform_status, since, trading{buy_open, sell_open}}]
api.funds("kapali")
api.changes(update=False)
api.fund("TLY")
```

Start the server in the background before using the client and stop it when done
(it holds the binary open, so a rebuild fails while it runs).

## 4. Re-testing the endpoints (snapshot)

```sh
tefas snapshot record                       # all operations -> datasets/snapshots/<op>/
tefas snapshot verify                       # re-run recorded requests, compare JSON shape
tefas snapshot verify fonBilgiGetir --fresh-payload
tefas snapshot verify --update --allow-empty
```

Each operation dir holds `request.json`, `response.json`, `paths.json`. `verify`
reports `ok | changed | empty | error` per endpoint and exits 1 on changed/error (and
on empty unless `--allow-empty`). Use it first when something stops working: a
`changed` entry shows which response fields appeared/disappeared.

## Related: kap-cli (KAP disclosures)

tefas-cli is the source for fund **prices and data** (price series, returns, size,
portfolio, platform status). For the KAP side of a fund use
[kap-cli](https://github.com/develooper1994/kap-cli) (Python, stdlib only):
disclosures (özel durum, izahname/içtüzük, unvan değişikliği), liquidated funds
(`tasfiye`), financial reports and expected filings:

```sh
python kap.py search "TERA PORTFÖY"           # find the fund / founder on KAP
python -m kapetl find TLY                    # code or name -> KAP fund record
python -m kapetl news TLY --days 365         # its disclosures
```

KAP publishes no market prices, so kap-cli points back here for prices. Combine
them: when `tefas changes` reports `renamed` / `status_changed`, look up the reason
in the fund's KAP disclosures with kap-cli; when kap-cli shows a disclosure, use
`tefas query fonFiyatBilgiGetir` / `tefas status` for the price and trading effect.

## Pitfalls

- **Statistics periods must be real**: `yil`, `hafta` are strings (`"2026"`, `"48"`);
  empty values return `data: null`. Defaults already pick the last completed ISO week /
  month; set them explicitly for other periods. `getFplMkkStokBakiye` lags ~2 months.
- **Empty is not broken**: `fonTefasDuyuruGetir` and `getBanners` are often empty.
- **WAF**: tefas.gov.tr is behind F5 bot defense. The default `wreq` backend with
  browser impersonation passes it. On a challenge page/403, lower
  `-n/--network-concurrency`, try `--persona desktop-windows` or `--backend impcurl`,
  and retry later. Do not hammer the site; batch codes in one command instead of
  many processes.
- Legacy ASMX calls (`query --old ...`, `/api/DB/*`) are retired by the site; use the
  new operations.
- Fund codes are 2-8 uppercase letters/digits (TLY, AAL, AC5).
- Dates in TEFAS responses are `dd/mm/yyyy` or `dd.mm.yyyy`; `tefas::status` converts
  to ISO.

## Developing

- Operations live in `crates/api/src/lib.rs` (`Operation` enum: spec, default
  payload, description). Add a variant there, then `snapshot record <op>`.
- Status/registry logic: `crates/lib/src/status.rs`; CLI wiring
  `crates/cli/src/fundstatus.rs`; HTTP routes `crates/cli/src/serve.rs`.
- Tests: `cargo test -p tefas-parser -p tefas-http-client -p tefas-api -p tefas -p tefas-cli`.
