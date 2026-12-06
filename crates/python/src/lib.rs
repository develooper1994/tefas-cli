//! `tefas_cli._native`: the Rust core of the `tefas-cli` Python package.
//!
//! Thin layer: [`Client::call`] runs one of the MCP tools (the same
//! implementations the CLI, HTTP API and MCP server use) and returns JSON
//! text; `run_cli` runs the full command line tool. The Python wrapper in
//! `python/tefas_cli/__init__.py` turns this into a friendly API.

use pyo3::exceptions::{PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use serde_json::Value;
use tefas_cli::mcp::{Server, tools};
use tokio::runtime::Runtime;

fn err(e: anyhow::Error) -> PyErr {
    PyRuntimeError::new_err(format!("{e:#}"))
}

/// Connection to tefas.gov.tr. `flags` are the CLI's global flags, e.g.
/// `["--timeout", "40"]`.
#[pyclass(module = "tefas_cli._native")]
struct Client {
    runtime: Runtime,
    server: Server,
}

#[pymethods]
impl Client {
    #[new]
    #[pyo3(signature = (flags = Vec::new()))]
    fn new(py: Python<'_>, flags: Vec<String>) -> PyResult<Self> {
        let cfg = tefas_cli::config_from_flags(&flags).map_err(|e| PyValueError::new_err(format!("{e:#}")))?;
        let runtime = Runtime::new().map_err(|e| err(e.into()))?;
        let client = py
            .allow_threads(|| runtime.block_on(tefas_cli::connect(&cfg)))
            .map_err(err)?;
        let server = Server::new(client, cfg.normalized_base_url());
        Ok(Self { runtime, server })
    }

    /// Run tool `name` with JSON-encoded arguments; returns JSON text.
    #[pyo3(signature = (name, args_json = "{}"))]
    fn call(&self, py: Python<'_>, name: &str, args_json: &str) -> PyResult<String> {
        let args: Value = serde_json::from_str(args_json)
            .map_err(|e| PyValueError::new_err(format!("arguments are not JSON: {e}")))?;
        let v = py
            .allow_threads(|| self.runtime.block_on(self.server.call_tool(name, &args)))
            .map_err(err)?;
        serde_json::to_string(&v).map_err(|e| err(e.into()))
    }
}

/// Tool definitions (name, description, JSON schema) as JSON text.
#[pyfunction]
fn tool_definitions() -> String {
    Value::Array(tools()).to_string()
}

/// Run the `tefas` command line tool with `argv` (argv[0] is the program).
#[pyfunction]
fn run_cli(py: Python<'_>, argv: Vec<String>) -> PyResult<()> {
    py.allow_threads(|| tefas_cli::run_from_args(argv)).map_err(err)
}

#[pyfunction]
fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[pymodule]
fn _native(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<Client>()?;
    m.add_function(wrap_pyfunction!(tool_definitions, m)?)?;
    m.add_function(wrap_pyfunction!(run_cli, m)?)?;
    m.add_function(wrap_pyfunction!(version, m)?)?;
    Ok(())
}
