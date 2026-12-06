//! Endpoint snapshots: record every TEFAS operation once, re-test later.
//!
//! `record` sends each operation's request, then writes what it sent and what
//! came back to a directory:
//!
//! ```text
//! <dir>/manifest.json            summary of the run (one entry per operation)
//! <dir>/<op>/request.json        endpoint, referer and the exact payload sent
//! <dir>/<op>/response.json       response body (arrays trimmed unless `full`)
//! <dir>/<op>/paths.json          structural signature of the response
//! ```
//!
//! `verify` replays every recorded request and compares the new response's
//! structural signature against the recorded one, so an endpoint that was
//! renamed, removed, changed its fields or started answering `null` shows up
//! as a non-`ok` status.
//!
//! The signature is the set of JSON paths in the response, e.g.
//! `resultList[].fonKodu`, which ignores the actual values (prices change
//! every day) but catches renamed or dropped fields.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::Context;
use serde_json::{Value, json};

use crate::{NetworkClient, Operation};

/// How many elements of each array are inspected when building a signature.
const SIGNATURE_ARRAY_SAMPLE: usize = 200;
/// How many elements of each array are kept in `response.json` unless `full`.
const STORED_ARRAY_SAMPLE: usize = 5;

/// Outcome of a single endpoint call during record/verify.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum EndpointStatus {
    /// Answered with data and (for verify) the same structure as recorded.
    Ok,
    /// Answered, but the structure differs from the recorded one.
    Changed,
    /// Answered with `null` / an empty list: usually a stale payload.
    Empty,
    /// Answered with an `errorMessage`, or the HTTP call failed.
    Error,
}

impl EndpointStatus {
    /// Lowercase status name: `ok`, `changed`, `empty` or `error`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Changed => "changed",
            Self::Empty => "empty",
            Self::Error => "error",
        }
    }
}

/// One line of a record/verify report.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct EndpointReport {
    /// Report name of the endpoint.
    pub name: String,
    /// Endpoint path or identifier that was called.
    pub endpoint: String,
    /// Outcome of the check.
    pub status: EndpointStatus,
    /// Error or explanatory message, if any.
    pub message: Option<String>,
    /// Response paths that are new compared to the recording.
    pub added_paths: Vec<String>,
    /// Recorded response paths that are missing now.
    pub removed_paths: Vec<String>,
    /// Number of response paths in the structure.
    pub path_count: usize,
}

impl EndpointReport {
    /// Serialize the report to a JSON object.
    pub fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "endpoint": self.endpoint,
            "status": self.status.as_str(),
            "message": self.message,
            "path_count": self.path_count,
            "added_paths": self.added_paths,
            "removed_paths": self.removed_paths,
        })
    }
}

/// Options for [`record`].
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct RecordOptions {
    /// Keep complete arrays in `response.json` instead of the first few items.
    pub full: bool,
}

/// Options for [`verify`].
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct VerifyOptions {
    /// Send today's default payload instead of the recorded one.
    pub fresh_payload: bool,
    /// Rewrite the snapshot with the new responses after comparing.
    pub update: bool,
}

/// Collect the structural signature (set of JSON paths) of a value.
pub fn signature(value: &Value) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    collect_paths(value, "", &mut out);
    out
}

fn collect_paths(value: &Value, prefix: &str, out: &mut BTreeSet<String>) {
    match value {
        Value::Object(map) => {
            for (k, v) in map {
                let p = if prefix.is_empty() {
                    k.clone()
                } else {
                    format!("{prefix}.{k}")
                };
                out.insert(p.clone());
                collect_paths(v, &p, out);
            }
        }
        Value::Array(items) => {
            let p = format!("{prefix}[]");
            if !items.is_empty() {
                out.insert(p.clone());
            }
            for item in items.iter().take(SIGNATURE_ARRAY_SAMPLE) {
                collect_paths(item, &p, out);
            }
        }
        _ => {}
    }
}

/// Classify a response body without comparing it to anything.
///
/// TEFAS answers HTTP 200 for most failures, putting the problem in
/// `errorMessage`, and answers `resultList: null` / `data: null` when the
/// payload does not match anything (wrong field names, future dates...).
pub fn classify(value: &Value) -> (EndpointStatus, Option<String>) {
    if let Some(msg) = value.get("errorMessage").and_then(Value::as_str)
        && !msg.trim().is_empty()
    {
        return (EndpointStatus::Error, Some(msg.trim().to_string()));
    }
    if value.get("error").and_then(Value::as_bool) == Some(true) {
        return (EndpointStatus::Error, Some("error flag set".to_string()));
    }
    let is_empty = |v: &Value| match v {
        Value::Null => true,
        Value::Array(a) => a.is_empty(),
        Value::String(s) => s.is_empty(),
        _ => false,
    };
    match value {
        Value::Null => return (EndpointStatus::Empty, Some("empty body".to_string())),
        Value::Array(a) if a.is_empty() => {
            return (EndpointStatus::Empty, Some("empty list".to_string()));
        }
        Value::Object(map) => {
            for key in ["resultList", "data", "result"] {
                if let Some(v) = map.get(key)
                    && is_empty(v)
                {
                    return (EndpointStatus::Empty, Some(format!("`{key}` is empty")));
                }
            }
        }
        _ => {}
    }
    (EndpointStatus::Ok, None)
}

/// Copy of `value` with every array cut to its first `limit` items.
pub fn trim_arrays(value: &Value, limit: usize) -> Value {
    match value {
        Value::Array(items) => Value::Array(
            items
                .iter()
                .take(limit)
                .map(|v| trim_arrays(v, limit))
                .collect(),
        ),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, v)| (k.clone(), trim_arrays(v, limit)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// Canonical (CLI) name of an operation, e.g. `fonBilgiGetir`.
pub fn operation_name(op: Operation) -> String {
    op.name().to_string()
}

/// Look up a current (non-legacy) operation by name, case-insensitively.
pub fn find_operation(name: &str) -> Option<Operation> {
    Operation::from_name(name)
}

/// Every operation that targets tefas.gov.tr itself (the third-party
/// accessibility widget `validate` is skipped).
pub fn default_operations() -> Vec<Operation> {
    Operation::ALL
        .iter()
        .copied()
        .filter(|op| *op != Operation::Validate)
        .collect()
}

fn resolve_url(base_url: &str, endpoint: &str) -> String {
    if endpoint.starts_with("http") {
        endpoint.to_string()
    } else {
        format!("{}{}", base_url.trim_end_matches('/'), endpoint)
    }
}

fn write_json(path: &Path, value: &Value) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string_pretty(value)?;
    fs::write(path, text).with_context(|| format!("failed to write {}", path.display()))
}

fn read_json(path: &Path) -> anyhow::Result<Value> {
    let text =
        fs::read_to_string(path).with_context(|| format!("failed to read {}", path.display()))?;
    serde_json::from_str(&text).with_context(|| format!("invalid JSON in {}", path.display()))
}

struct Call {
    name: String,
    endpoint: String,
    referer: String,
    url: String,
    payload: Value,
}

impl Call {
    fn from_operation(op: Operation, base_url: &str) -> Self {
        let spec = op.spec();
        Self {
            name: operation_name(op),
            endpoint: spec.endpoint.to_string(),
            referer: spec.referer.to_string(),
            url: resolve_url(base_url, spec.endpoint),
            payload: op.default_payload(),
        }
    }

    fn request_json(&self) -> Value {
        json!({
            "name": self.name,
            "method": "POST",
            "endpoint": self.endpoint,
            "referer": self.referer,
            "payload": self.payload,
        })
    }
}

async fn send(client: &NetworkClient, call: &Call) -> Result<Value, String> {
    client
        .post_json_with_referer(&call.url, &call.referer, &call.payload)
        .await
        .map_err(|e| format!("{e:#}"))
}

fn store(dir: &Path, call: &Call, response: &Value, full: bool) -> anyhow::Result<usize> {
    let op_dir = dir.join(&call.name);
    let sig = signature(response);
    write_json(&op_dir.join("request.json"), &call.request_json())?;
    let stored = if full {
        response.clone()
    } else {
        trim_arrays(response, STORED_ARRAY_SAMPLE)
    };
    write_json(&op_dir.join("response.json"), &stored)?;
    write_json(
        &op_dir.join("paths.json"),
        &Value::Array(sig.iter().cloned().map(Value::String).collect()),
    )?;
    Ok(sig.len())
}

fn write_manifest(dir: &Path, base_url: &str, reports: &[EndpointReport]) -> anyhow::Result<()> {
    let manifest = json!({
        "format": "tefas-snapshot/1",
        "recorded_at": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        "base_url": base_url,
        "endpoints": reports.iter().map(EndpointReport::to_json).collect::<Vec<_>>(),
    });
    write_json(&dir.join("manifest.json"), &manifest)
}

/// Call every operation in `ops` and store request/response/signature files.
///
/// Calls run one at a time on purpose: the site's WAF is sensitive to bursts.
pub async fn record(
    client: &NetworkClient,
    base_url: &str,
    ops: &[Operation],
    dir: &Path,
    opts: &RecordOptions,
) -> crate::Result<Vec<EndpointReport>> {
    fs::create_dir_all(dir).with_context(|| format!("failed to create {}", dir.display()))?;
    let mut reports = Vec::with_capacity(ops.len());
    for &op in ops {
        let call = Call::from_operation(op, base_url);
        let report = match send(client, &call).await {
            Ok(response) => {
                let (status, message) = classify(&response);
                let path_count = store(dir, &call, &response, opts.full)?;
                EndpointReport {
                    name: call.name,
                    endpoint: call.endpoint,
                    status,
                    message,
                    added_paths: vec![],
                    removed_paths: vec![],
                    path_count,
                }
            }
            Err(e) => {
                write_json(
                    &dir.join(&call.name).join("request.json"),
                    &call.request_json(),
                )?;
                EndpointReport {
                    name: call.name,
                    endpoint: call.endpoint,
                    status: EndpointStatus::Error,
                    message: Some(e),
                    added_paths: vec![],
                    removed_paths: vec![],
                    path_count: 0,
                }
            }
        };
        reports.push(report);
    }
    write_manifest(dir, base_url, &reports)?;
    Ok(reports)
}

/// List the operations recorded in `dir` (one sub-directory with a
/// `request.json` per operation), sorted by name.
pub fn recorded_operations(dir: &Path) -> crate::Result<Vec<String>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(dir).with_context(|| format!("failed to read {}", dir.display()))? {
        let entry = entry?;
        if entry.path().join("request.json").is_file() {
            names.push(entry.file_name().to_string_lossy().into_owned());
        }
    }
    names.sort();
    Ok(names)
}

/// Compare a fresh response with a recorded signature.
pub fn compare(
    recorded: &BTreeSet<String>,
    response: &Value,
) -> (
    EndpointStatus,
    Option<String>,
    Vec<String>,
    Vec<String>,
    usize,
) {
    let (status, message) = classify(response);
    let fresh = signature(response);
    let added: Vec<String> = fresh.difference(recorded).cloned().collect();
    let removed: Vec<String> = recorded.difference(&fresh).cloned().collect();
    // A response that has data but lost fields it used to have is a change;
    // new fields alone are reported but do not fail the check.
    let status = if status == EndpointStatus::Ok && !removed.is_empty() {
        EndpointStatus::Changed
    } else {
        status
    };
    (status, message, added, removed, fresh.len())
}

/// Replay every request recorded in `dir` and compare the responses.
///
/// `only` limits the run to the given operation names (empty = all).
pub async fn verify(
    client: &NetworkClient,
    base_url: &str,
    dir: &Path,
    only: &[String],
    opts: &VerifyOptions,
) -> crate::Result<Vec<EndpointReport>> {
    let mut names = recorded_operations(dir)?;
    if !only.is_empty() {
        names.retain(|n| only.iter().any(|o| o.eq_ignore_ascii_case(n)));
    }
    if names.is_empty() {
        return Err(crate::Error::NotFound(format!(
            "no recorded endpoints found in {} (run `snapshot record` first)",
            dir.display()
        )));
    }

    let mut reports = Vec::with_capacity(names.len());
    for name in names {
        let op_dir: PathBuf = dir.join(&name);
        let request = read_json(&op_dir.join("request.json"))?;
        let endpoint = request["endpoint"].as_str().unwrap_or_default().to_string();
        let current = find_operation(&name);

        let call = match (opts.fresh_payload, current) {
            (true, Some(op)) => Call::from_operation(op, base_url),
            _ => Call {
                name: name.clone(),
                url: resolve_url(base_url, &endpoint),
                referer: request["referer"]
                    .as_str()
                    .unwrap_or("https://www.tefas.gov.tr/tr")
                    .to_string(),
                payload: request["payload"].clone(),
                endpoint: endpoint.clone(),
            },
        };

        let recorded: BTreeSet<String> = match read_json(&op_dir.join("paths.json")) {
            Ok(Value::Array(items)) => items
                .into_iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect(),
            _ => BTreeSet::new(),
        };

        let report = match send(client, &call).await {
            Ok(response) => {
                let (status, message, added, removed, path_count) = compare(&recorded, &response);
                if opts.update {
                    store(dir, &call, &response, false)?;
                }
                EndpointReport {
                    name: call.name,
                    endpoint: call.endpoint,
                    status,
                    message,
                    added_paths: added,
                    removed_paths: removed,
                    path_count,
                }
            }
            Err(e) => EndpointReport {
                name: call.name,
                endpoint: call.endpoint,
                status: EndpointStatus::Error,
                message: Some(e),
                added_paths: vec![],
                removed_paths: vec![],
                path_count: 0,
            },
        };
        reports.push(report);
    }
    if opts.update {
        write_manifest(dir, base_url, &reports)?;
    }
    Ok(reports)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signature_collects_nested_paths_and_merges_array_items() {
        let v = json!({"resultList":[{"a":1},{"b":{"c":2}}],"errorMessage":null});
        let sig: Vec<String> = signature(&v).into_iter().collect();
        assert_eq!(
            sig,
            vec![
                "errorMessage",
                "resultList",
                "resultList[]",
                "resultList[].a",
                "resultList[].b",
                "resultList[].b.c"
            ]
        );
    }

    #[test]
    fn classify_detects_empty_and_error_responses() {
        assert_eq!(classify(&Value::Null).0, EndpointStatus::Empty);
        assert_eq!(
            classify(&json!({"errorCode":null,"errorMessage":null,"resultList":null})).0,
            EndpointStatus::Empty
        );
        assert_eq!(
            classify(&json!({"errorCode":null,"errorMessage":null,"data":null,"error":false})).0,
            EndpointStatus::Empty
        );
        let (status, msg) =
            classify(&json!({"errorMessage":"Hata:java.lang.NullPointerException"}));
        assert_eq!(status, EndpointStatus::Error);
        assert!(msg.unwrap().contains("NullPointer"));
        assert_eq!(
            classify(&json!({"errorMessage":null,"resultList":[{"x":1}]})).0,
            EndpointStatus::Ok
        );
        assert_eq!(classify(&json!(true)).0, EndpointStatus::Ok);
    }

    #[test]
    fn compare_flags_removed_fields_but_tolerates_new_ones() {
        let recorded = signature(&json!({"resultList":[{"fonKodu":"A","fiyat":1.0}]}));
        let (s, ..) = compare(
            &recorded,
            &json!({"resultList":[{"fonKodu":"B","fiyat":2.0}]}),
        );
        assert_eq!(s, EndpointStatus::Ok);

        let (s, _, added, removed, _) = compare(
            &recorded,
            &json!({"resultList":[{"fonKodu":"B","fiyat":2.0,"yeni":true}]}),
        );
        assert_eq!(s, EndpointStatus::Ok);
        assert_eq!(added, vec!["resultList[].yeni"]);
        assert!(removed.is_empty());

        let (s, _, _, removed, _) = compare(&recorded, &json!({"resultList":[{"code":"B"}]}));
        assert_eq!(s, EndpointStatus::Changed);
        assert!(removed.contains(&"resultList[].fonKodu".to_string()));
    }

    #[test]
    fn trim_arrays_keeps_first_items_only() {
        let v = json!({"data":[1,2,3,4,5,6,7]});
        assert_eq!(trim_arrays(&v, 2), json!({"data":[1,2]}));
    }

    #[test]
    fn default_operations_skip_third_party_widget() {
        let ops = default_operations();
        assert!(!ops.contains(&Operation::Validate));
        assert!(ops.contains(&Operation::FonTurGetir));
    }
}
