# SemVer Policy

All packages of this repository share one version number
([docs/RELEASING.md](../../docs/RELEASING.md)) and follow
[Semantic Versioning](https://semver.org/). From 1.0.0 on, a breaking change
in any of the interfaces below needs a new MAJOR version.

## What is covered

| Package | Stable interface |
|---------|------------------|
| `tefas` (Rust library) | Every public item reachable from the crate root: types, fields, functions, methods, traits, features. |
| `tefas-cli` (Rust binary) | The `tefas` command: subcommands, flags, exit codes and the shape of its JSON output. The crate's library target exists for the Python bindings only and is **not** covered. |
| `tefas-cli` (Python) | The names in `tefas_cli.__all__`: `Tefas`, `TefasError`, `TefasAPI`, `TefasAPIError`, `to_frame`, `run_cli`, `tools`, `__version__`. The private `tefas_cli._native` module is not covered. |
| HTTP API (`tefas serve`) and MCP server (`tefas mcp`) | Route / tool names, parameters and response shapes. |

Not covered: `tefas-ffi`, `tefas-tools`, `xtask`, items marked `#[doc(hidden)]`,
log and error message wording, performance characteristics.

## MAJOR (breaking)

- Removing or renaming a public item, field, enum variant, feature, CLI flag,
  route or Python name.
- Changing a function signature or the type of a field.
- Changing the meaning or shape of returned data (e.g. a JSON key's type).
- Raising the minimum supported Python version.

## MINOR (compatible additions)

- New functions, methods, types, modules, features, CLI subcommands/flags,
  routes, MCP tools, Python names.
- New enum variants and struct fields: public enums and structs with public
  fields are `#[non_exhaustive]`, so matching needs a wildcard arm and
  structs are built from `Default` / constructors, never with a literal.
  New `Operation` variants appear whenever tefas.gov.tr adds an endpoint.
- New `Error` variants (`tefas::Error` is `#[non_exhaustive]`).
- Raising the MSRV (minimum supported Rust version, currently 1.98). It is
  never raised in a PATCH release.

## PATCH

- Bug fixes, documentation, internal refactoring, dependency updates that do
  not change the public API.

## External data

The data comes from tefas.gov.tr, which changes without notice. When the site
changes a response, the library adapts in a MINOR or PATCH release and keeps
its own types and JSON shapes stable where it can. `tefas snapshot verify`
detects such changes.

## Enforcement

CI runs `cargo semver-checks` against the latest release tag and fails when a
change needs a bigger version bump than the one in `Cargo.toml`.
