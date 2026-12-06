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

The `--format json` flag is optional. The catalog describes the v1 automation
surface, not the unversioned HTTP API or the contents of your SQLite archive. An empty `datasets` list means this
surface currently offers discovery only. The parser reads a captured
example, not current market data.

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

## Discover and call the local HTTP API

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
