# TEFAS for scripts and AI agents

Run these examples with the `tefas` binary on your PATH. The fixture example
also requires a repository checkout. The examples use `jq` to check JSON.

## Discover capabilities and run an offline smoke test

From the repository root:

```sh
tefas capabilities --format json | jq -e '.api_version == "v1" and .product == "tefas" and .read_source == "local"'
tefas parse datasets/fundpage/html/TLY.html |
  jq -e 'has("datasets/fundpage/html/TLY.html")'
tefas query --list | jq -e '.operations | length > 0'
```

The `--format json` flag is optional. With the default archive feature,
the catalog advertises prices for `tefas serve --local`, not the legacy
live server. The parser reads a captured example, not current market data.

## Query an existing SQLite archive offline

```sh
tefas archive stats --db ./tefas.sqlite
tefas archive query --db ./tefas.sqlite --limit 10 \
  "SELECT date, price FROM prices WHERE code='TLY' ORDER BY date DESC LIMIT 10"
```

The query emits a JSON array of rows; an empty array means no matching rows in
this archive, not necessarily no matching upstream data. The archive must
already exist. The default path is `tefas.sqlite` in the working directory
(or `TEFAS_DB` when set). Archive commands require the default `archive`
build feature.

### Read prices without writing SQL

```sh
tefas query prices --symbol TLY --from 2026-07-01 --to 2026-07-31 --format json --db ./tefas.sqlite
```

This read-only command does not contact TEFAS or initialize a missing archive.
Dates are inclusive (at most 3,660 days), and the result contains a
`query`, `source: "local"`, and ascending `rows` of `{date, price}`.
Symbols contain 1–16 ASCII letters, digits, hyphens or underscores and are
normalized to uppercase.
`coverage.state: "unknown"` means the archive cannot certify the requested
range, even when rows exist. An empty `rows` array only means the local
archive has no matching prices. For more than 1,000 rows, shorten the date
range and rerun rather than relying on truncation. See the
[common data and version contract](https://github.com/develooper1994/tefas-cli/issues/22).

## Serve the local archive API without upstream access

In a separate terminal, start the explicit local mode on loopback:

```sh
tefas serve --local --port 8787 --db ./tefas.sqlite
```

```sh
curl -fsS http://127.0.0.1:8787/v1/capabilities
curl --fail-with-body -sS 'http://127.0.0.1:8787/v1/datasets/prices?symbol=TLY&from=2026-07-01&to=2026-07-31'
```

The prices response is the same JSON as the CLI query. Invalid queries return
HTTP 400; an absent archive returns 503; a result exceeding 1,000 rows returns
422. Errors use `application/problem+json`. No data or schema is written and
no upstream client is initialized. SQLite may create or use WAL coordination
files alongside an existing archive. This mode does not expose the live routes. See the [local v1 OpenAPI
document](../openapi.yml) for the request and response schemas.

## Explicitly collect prices into the archive

These commands contact TEFAS and write validated price rows to the archive.
Ordinary queries and the local HTTP API never use these commands implicitly.

```sh
tefas update prices --db ./tefas.sqlite
tefas backfill prices --from 2026-07-01 --to 2026-07-31 --db ./tefas.sqlite
```

Update targets the previous weekday in Istanbul (UTC+03:00), which is not
necessarily a trading day.
Backfill uses inclusive dates (at most 3,660 calendar days), requesting each
fund family in windows of at most 14 days. Only price cells are written; use
legacy `archive update` for its original allocations and fund registry capture.
A completed run reports `updated` even on an unchanged replay, when
`changed_rows` is zero. The receipt never claims verified coverage:
`newly_covered_days` is `null`. Partial or failed runs still emit a JSON
receipt but exit with status 1. Already committed valid batches are retained.

## Inspect the local archive status

```sh
tefas status --local --format json --db ./tefas.sqlite
curl --fail-with-body -sS http://127.0.0.1:8787/v1/status
```

Both commands report the same status for the `prices` archive.
`last_run` is the last completed canonical scoped price ingestion, with
`outcome` and an `at_utc` UTC timestamp. It remains null until completion
is recorded in the archive. Legacy, failed, partial, and interrupted runs
do not replace it. This is not evidence of dataset freshness or calendar
coverage; `coverage_days` stays null, not zero. A missing archive remains
an actionable error (HTTP 503); it is never created by this read. Without
`--local`, `tefas status TLY` still fetches live fund status.

## Compare local CLI and HTTP results in Python 3

Start `tefas serve --local --port 8787 --db ./tefas.sqlite` in another
terminal. Run the example from the same directory, or use the same absolute
archive path in both commands. Keep the archive unchanged between reads so
the two calls see the same data.

This standard-library example compares parsed JSON for both prices and
archive status. It invokes the CLI with an argument list, without a shell,
and connects directly to loopback without a proxy or redirect handling.

```python
import http.client
import json
import subprocess
from contextlib import closing
from urllib.parse import urlencode

db = "./tefas.sqlite"
port = 8787


def cli_json(*args):
    result = subprocess.run(
        ["tefas", *args, "--db", db, "--format", "json"],
        capture_output=True, text=True, encoding="utf-8", timeout=10,
    )
    if result.returncode:
        raise RuntimeError(result.stderr.strip() or f"CLI exit {result.returncode}")
    return json.loads(result.stdout)


def http_json(path):
    with closing(http.client.HTTPConnection("127.0.0.1", port, timeout=5)) as client:
        client.request("GET", path, headers={"Accept": "application/json"})
        response = client.getresponse()
        if response.status != 200:
            if response.headers.get_content_type() == "application/problem+json":
                problem = json.load(response)
                raise RuntimeError(f"HTTP {response.status}: {problem['code']}")
            raise RuntimeError(f"HTTP {response.status}")
        return json.load(response)


symbol, start, end = "TLY", "2026-07-01", "2026-07-31"
query = urlencode({"symbol": symbol, "from": start, "to": end})
via_cli = cli_json(
    "query", "prices", "--symbol", symbol, "--from", start, "--to", end,
)
via_http = http_json(f"/v1/datasets/prices?{query}")
status = cli_json("status", "--local")
if via_cli != via_http or status != http_json("/v1/status"):
    raise RuntimeError("The CLI and server did not return the same archive data")
print(json.dumps({"query": via_cli, "status": status}, indent=2))
```

No data or schema is written, and neither read falls back to the live source.
An empty result only describes the local archive. A missing archive or a
failed request stops the example; it does not trigger collection. This example
compares the CLI and HTTP interfaces, not the native Python package bindings.

## Call the legacy live HTTP API

In a separate terminal, run `tefas serve --addr 127.0.0.1:8787` (the default
address). Keep it on loopback. Startup may contact TEFAS. Once running, the
following discovery requests do not themselves fetch upstream data:

```sh
curl -fsS http://127.0.0.1:8787/health
curl -fsS http://127.0.0.1:8787/v1/capabilities
curl -fsS http://127.0.0.1:8787/ | jq '.routes'
curl -fsS http://127.0.0.1:8787/operations/fonFiyatBilgiGetir
```

### Read normalized daily prices

The examples below fetch live TEFAS data through the local server. They do
not read your SQLite archive. A history response contains a fund `code` and
a `prices` array of `{date, price}` rows. Dates are `YYYY-MM-DD`.

```sh
curl -fsS 'http://127.0.0.1:8787/history/TLY?months=12' |
  jq -e '.code == "TLY" and (.prices | type == "array")'
```

To use the prices in Python without installing an HTTP package:

```python
import json
from urllib.error import HTTPError, URLError
from urllib.parse import quote, urlencode
from urllib.request import urlopen

code = "TLY"
query = urlencode({"months": 3})
url = f"http://127.0.0.1:8787/history/{quote(code, safe='')}?{query}"

try:
    with urlopen(url, timeout=30) as response:
        result = json.load(response)
except HTTPError as exc:  # HTTPError is a subclass of URLError.
    detail = exc.read().decode("utf-8", errors="replace")
    raise SystemExit(f"HTTP {exc.code}: {detail}") from None
except URLError as exc:
    raise SystemExit(f"Could not connect to the local API: {exc.reason}") from None

if not result["prices"]:
    print(f"No prices returned for {result['code']}")
else:
    latest = max(result["prices"], key=lambda row: row["date"])
    print(result["code"], latest["date"], latest["price"])
```

### Call a raw operation

First inspect `default_payload` via `GET /operations/{name}`. A GET call
uses query-string overrides; a POST call merges a JSON object into those
defaults. The two requests below use the same overrides.

```sh
curl --fail-with-body -sS -G 'http://127.0.0.1:8787/query/fonFiyatBilgiGetir' \
  --data-urlencode 'fonKodu=TLY' --data-urlencode 'periyod=12'

curl --fail-with-body -sS 'http://127.0.0.1:8787/query/fonFiyatBilgiGetir' \
  -H 'Content-Type: application/json' \
  --data '{"fonKodu":"TLY","periyod":12}'
```

The response contains `operation`, the sent `payload`, `status`,
`message`, and the raw upstream body in `data`. An HTTP 200 may contain
`status: "ok"`, `"empty"`, or `"error"`. Treat `"empty"` as no
data, and check `message` for an application error before using `data`.
Non-2xx responses from these handlers use `{"error":"..."}`: for example,
an unknown operation returns 404, a non-object POST body returns 400, and
an upstream request failure returns 502.

The route catalog is JSON discovery, not an OpenAPI document.

## MCP

Run `tefas mcp` as a stdio server and use `tools/list` to discover tool input
schemas. `GET /mcp-tools` lists the same tool definitions for clients that
already use the HTTP server; it is not an MCP transport.
