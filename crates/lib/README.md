# tefas library

This crate exposes TEFAS workflows as a reusable Rust library.

External projects can consume it with crate name `tefas`.

## Add dependency from another Rust project

From crates.io:

```toml
[dependencies]
tefas = "1"
```

If you use git dependency:

```toml
[dependencies]
tefas = { git = "https://github.com/develooper1994/tefas-cli.git" }
```

If you use path dependency:

```toml
[dependencies]
tefas = { path = "../tefas-cli/crates/lib" }
```

## Quick start

```rust,no_run
use tefas::{FundpageRunOptions, TefasClient};

#[tokio::main]
async fn main() -> tefas::Result<()> {
    let client = TefasClient::from_defaults()?;

    // Option structs are `#[non_exhaustive]`: start from `Default`.
    let mut options = FundpageRunOptions::default();
    options.network_concurrency = Some(8);
    options.parse_concurrency = Some(8);
    options.quiet = true;

    let results = client
        .collect_fundpages(vec!["AC5".to_string(), "TLY".to_string()], options)
        .await;

    for (code, parsed) in results {
        println!("{} -> {}", code, parsed.is_ok());
    }

    Ok(())
}
```

## Errors

Every fallible function returns `tefas::Result<T>`, whose error type is
`tefas::Error`. It is `#[non_exhaustive]`: match the variants you care about
and keep a wildcard arm. `Error::status()` gives the HTTP status when there is
one, and `Error::is_transient()` says whether a retry may help.

## Cargo features

| Feature | Default | What it enables |
|---------|---------|-----------------|
| `hyper-backend` | yes | hyper + rustls HTTP backend |
| `wreq-backend` | yes | wreq HTTP backend (BoringSSL) |
| `archive` | yes | local SQLite archive (`tefas::archive`) |
| `clap` | no | `clap::ValueEnum` on public enums |
| `native-tls` | no | OpenSSL (vendored) for reqwest/hyper; cannot be combined with `wreq-backend` |

## Useful high-level methods

- `TefasClient::from_defaults`
- `TefasClient::from_base_url`
- `TefasClient::collect_fundpages`
- `TefasClient::query_names`
- `TefasClient::query_one`
- `TefasClient::query_legacy_one`

## Example matrix

- Fundpage (offline fixture parse): `cargo run -q -p tefas --example offline_parse_fixture`
- Query (bounded async parallel): `cargo run -q -p tefas --example query_parallel_usage`
- Fetch (bounded async parallel): `cargo run -q -p tefas --example fetch_parallel_usage`
- Combined endpoint workflow: `cargo run -q -p tefas --example endpoint_parallel_usage`

## Versioning and releases

- SemVer policy: [SEMVER_POLICY.md](SEMVER_POLICY.md)
- Changelog: [CHANGELOG.md](https://github.com/develooper1994/tefas-cli/blob/main/CHANGELOG.md)

## Endpoint workflows (bounded async parallel)

`query` and `fetch` workflows run with bounded async concurrency.

```rust,no_run
use tefas::TefasClient;

#[tokio::main]
async fn main() -> tefas::Result<()> {
    let client = TefasClient::from_defaults()?;

    // Multiple endpoints in one batch (bounded async parallel)
    let merged = client
        .query_names(
            vec![
                "fonBilgiGetir".to_string(),
                "fonGetiriBazliBilgiGetir".to_string(),
            ],
            Some(8),
            vec![],
            None,
        )
        .await?;
    println!("{}", merged);

    // Raw endpoint fetch in bounded async parallel
    let fetched = client
        .fetch_urls(
            tefas::FetchBatchRequest::new(
                vec![
                    "https://www.tefas.gov.tr".to_string(),
                    "https://www.takasbank.com.tr".to_string(),
                ],
                Some(8),
                8,
            ),
            true,
        )
        .await;
    println!("fetched urls: {}", fetched.len());

    Ok(())
}
```

## Tested offline example (no network)

This repository includes an offline library example that parses a local fixture.

```bash
cargo run -q -p tefas --example offline_parse_fixture
```

Expected output contains `code=AC5` when fixture parsing succeeds.

The same flow is covered by test:

```bash
cargo test -p tefas library_example_parses_local_fixture -- --nocapture
```
