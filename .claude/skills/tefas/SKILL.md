---
name: tefas
description: Get Turkish investment/pension fund data from tefas.gov.tr with the tefas-cli tool (CLI, local HTTP API, MCP server or the `tefas-cli` Python package) - fund prices, returns, sizes, portfolio breakdown, founders, TEFAS/BEFAS trading statistics, fund detail pages, fund status (işleme kapalı, alım kapalı / satım açık, pasif, adı değişti, yeni/kaldırılan fon), screening from a Turkish sentence, look-alike/cheaper funds, real (inflation-adjusted) returns, weekly money flows, closed-fund reports, a local SQLite archive, portfolio alerts and weekly bulletins. Use for any question about TEFAS funds ("TLY fiyatı", "fon getirileri", "hangi fonlar işleme kapalı", "fonun adı değişti mi", "BEFAS işlem hacmi", "ücreti %2 altı hisse fonları", "bu fonun daha ucuz eşi var mı", "enflasyona göre getiri"), or when re-testing the tefas.gov.tr endpoints.
---

# TEFAS data with tefas-cli

The repo is a Rust workspace. The binary is `tefas` when installed
(`cargo install tefas-cli`, the Python wheel from GitHub Releases, or `cargo install --path crates/cli`); in a dev checkout run
`cargo run -q -p tefas-cli -- <args>` or the built `target/debug/tefas(.exe)`.
Below, `tefas` means whichever of these you use.

Pick the interface that fits:

| Need | Use |
|---|---|
| One-off answer in a shell | CLI (`tefas status TLY`, `tefas query ...`) |
| Code / notebook / agent loop | Python package `tefas_cli` (wheel from GitHub Releases), or `tefas serve` + HTTP |
| MCP client (Claude Desktop, Claude Code) | `tefas mcp` (stdio, 15 tools) |
| Rust program | `tefas` lib crate (`crates/lib`: `NetworkClient`, `Operation`, `tefas::status`, `tefas::analysis`, `tefas::archive`, `tefas::portfolio`, `tefas::report`, `tefas::snapshot`) |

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
| `GET /screen?q=...` | Turkish sentence or filters (`type`, `category`, `max_fee`, `tefas`, `min_return=1y:50` ...) |
| `GET /similar/{code}` | most similar portfolios; `?cheaper=true&top=5` |
| `GET /real-return?cpi=32.9` | inflation-adjusted ranking (`period`, `type`, `top`) |
| `GET /flows` | weekly money flow by fund type (`platform=befas`, `year`, `week`) |
| `GET /graveyard` | closed/passive funds by founder and year |
| `GET /history/{code}` | price history (`months`) |
| `GET /mcp-tools` | the MCP tool definitions |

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

## 5. Analysis, archive, portfolio, reports

```sh
tefas screen "son 1 yılda %50+ getiri, ücret %2 altı, TEFAS'ta işlem gören hisse fonları"
tefas screen --type YAT --category altın --min-return 1y:40 --max-fee 2 --tefas
tefas similar AAL --cheaper --top 5          # same portfolio, lower fee ("fon röntgeni")
tefas real-return --cpi 32.9 --period 1y     # (1+r)/(1+cpi)-1 after fees
tefas flows --platform befas                 # weekly volume by fund type vs previous week
tefas graveyard [--db tefas.sqlite]          # closed/passive funds; closure risk with --db
tefas archive update|backfill --from D|export --out DIR|query "SQL"|stats|renames   # SQLite, --db / TEFAS_DB
tefas portfolio holdings.txt --drop 5        # lines `CODE QTY [COST]` or JSON
tefas watch --portfolio holdings.txt --telegram|--webhook URL|--github-issue [--dry-run]
tefas timeline TLY --kap kap.json --out tly.html   # price chart + KAP events (kap-cli JSON)
tefas bulletin --out bulten.md               # weekly Markdown bulletin
tefas tui TLY AAL                            # only when built with --features tui
```

`screen` understands periods (`son 1 ay/3 ay/6 ay/yıl/3 yıl/5 yıl`, `yılbaşından beri`),
`%N+` / `yüzde N üstü/altı`, fee words (`ücret`, `gider`, `masraf`), categories (hisse,
altın, para piyasası, borçlanma, katılım ...), `TEFAS'ta`, `düşük/yüksek risk`, `ilk N`.
Check the parsed filter in the JSON output (`query` field) before trusting results.
Archive tables: `funds`, `fund_names`, `prices(code,date,price,shares,investors,aum)`,
`allocations`, `status_history`; views `v_latest_prices`, `v_latest_status`.

## 6. MCP server

`tefas mcp` speaks MCP over stdio. Tools: `list_operations`, `query_operation`,
`fund_page`, `fund_status`, `list_funds`, `fund_changes`, `screen_funds`,
`similar_funds`, `real_returns`, `money_flows`, `graveyard`, `price_history`,
`portfolio_check`, `weekly_bulletin`, `archive_query` (read-only SQL, `TEFAS_DB`).

```json
{"mcpServers": {"tefas": {"command": "tefas", "args": ["mcp"]}}}
```

Claude Code: `claude mcp add tefas -- tefas mcp`.

## 7. Python package (`tefas_cli`, wheels on GitHub Releases)

```python
from tefas_cli import Tefas, to_frame, tools
t = Tefas()                      # Rust core in-process; flags=["--timeout", "40"] optional
t.status("TLY"); t.funds("kapali"); t.changes(update=False); t.fund("TLY")
t.screen("ücret %2 altı hisse fonları"); t.screen(fund_type="YAT", max_fee=2)
t.similar("AAL", cheaper=True); t.real_returns(cpi=32.9); t.flows("befas"); t.graveyard()
df = to_frame(t.history("TLY", months=12))      # needs pandas
t.portfolio([{"code": "TLY", "quantity": 100}]); t.bulletin(); t.archive_query("SELECT ...")
t.query("fonFiyatBilgiGetir", fonKodu="TLY", periyod=12)
t.call("money_flows", platform="befas")          # any MCP tool by name
from tefas_cli import TefasAPI                   # stdlib client for a running `tefas serve`
```

Errors raise `tefas_cli.TefasError` (network) / `ValueError` (bad arguments). The
package also installs the `tefas` command.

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

- Operations live in `crates/lib/src/api/mod.rs` (`Operation` enum: spec, default
  payload, description). Add a variant there, then `snapshot record <op>`.
- Status/registry logic: `crates/lib/src/status.rs`, `crates/lib/src/fundstatus.rs`;
  analysis `crates/lib/src/analysis.rs`, archive `archive.rs`, portfolio `portfolio.rs`,
  reports `report.rs`. CLI commands `crates/cli/src/commands.rs`, HTTP routes
  `crates/cli/src/serve.rs`, MCP `crates/cli/src/mcp.rs`, TUI `crates/cli/src/tui.rs`.
- Python bindings: `crates/python` (own Cargo workspace; `maturin develop`, `pytest tests`).
- Tests: `cargo test --workspace`; lint `cargo clippy --workspace --all-targets --all-features -- -D warnings`.
