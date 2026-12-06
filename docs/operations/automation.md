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

The `--format json` flag is optional. The catalog describes the v1 automation surface, not the unversioned HTTP API
or the contents of your SQLite archive. An empty `datasets` list means this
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

The next example is **live**. It returns an object with `code` and a `prices`
array of `{date, price}` rows. It does not read from your local archive.

```sh
curl -fsS 'http://127.0.0.1:8787/history/TLY?months=12' |
  jq -e '.code == "TLY" and (.prices | type == "array")'
```

For raw operations, `GET /query/{name}` applies query-string overrides to the
operation's default request. `POST /query/{name}` accepts a JSON object of
overrides. Inspect the returned `status` and `message` before using `data`:
an HTTP 200 alone does not guarantee a successful application result.
The route catalog is JSON discovery, not an OpenAPI document.

## MCP

Run `tefas mcp` as a stdio server and use `tools/list` to discover tool input
schemas. `GET /mcp-tools` lists the same tool definitions for clients that
already use the HTTP server; it is not an MCP transport.
