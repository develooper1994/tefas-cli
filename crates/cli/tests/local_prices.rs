#![cfg(feature = "archive")]

use std::{
    io::{BufRead, BufReader},
    path::PathBuf,
    process::{Child, Command, Stdio},
};

use serde_json::{Value, json};
use tefas::archive::Archive;

struct Server(Child);
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[tokio::test]
async fn cli_and_offline_http_share_the_price_contract() -> anyhow::Result<()> {
    let scratch =
        Scratch(std::env::temp_dir().join(format!("tefas-local-contract-{}", std::process::id())));
    std::fs::create_dir_all(&scratch.0)?;
    let db = scratch.0.join("archive.sqlite");
    let binary = env!("CARGO_BIN_EXE_tefas");
    let start = || {
        let mut cmd = Command::new(binary);
        // This invalid proxy would prevent legacy reqwest client construction.
        cmd.args(["--backend", "reqwest", "--proxy", "not a URL"]);
        cmd
    };
    let mut server = Server(
        start()
            .args(["serve", "--local", "--port", "0", "--db"])
            .arg(&db)
            .stderr(Stdio::piped())
            .spawn()?,
    );
    let mut startup = String::new();
    BufReader::new(server.0.stderr.take().unwrap()).read_line(&mut startup)?;
    let base = startup
        .trim()
        .strip_prefix("tefas local API listening on ")
        .unwrap();
    assert!(!db.exists(), "starting the server initialized its database");
    let http = reqwest::Client::builder()
        .no_proxy()
        .timeout(std::time::Duration::from_secs(3))
        .build()?;
    let url = |path: &str| format!("{base}{path}");
    let endpoint = "/v1/datasets/prices?symbol=tly&from=2026-02-01&to=2026-02-02";
    let response = http.get(url(endpoint)).send().await?;
    assert_eq!(response.status(), 503);
    assert_eq!(
        response.headers()["content-type"],
        "application/problem+json"
    );
    assert_eq!(
        serde_json::from_str::<Value>(&response.text().await?)?["code"],
        "archive_missing"
    );
    assert!(!db.exists());

    let response = http
        .get(url(
            "/v1/datasets/prices?symbol=tly&symbol=abc&from=2026-02-01&to=2026-02-02",
        ))
        .send()
        .await?;
    assert_eq!(response.status(), 400);
    assert_eq!(
        serde_json::from_str::<Value>(&response.text().await?)?["code"],
        "invalid_query"
    );
    assert!(!db.exists());

    let status_endpoint = url("/v1/status");
    let missing = http.get(&status_endpoint).send().await?;
    assert_eq!(missing.status(), 503);
    assert_eq!(
        missing.headers()["content-type"],
        "application/problem+json"
    );
    assert_eq!(
        serde_json::from_str::<Value>(&missing.text().await?)?["code"],
        "archive_missing"
    );
    assert!(!db.exists());

    let mut archive = Archive::open(&db)?;
    let expected_status = json!({
        "api_version":"v1", "dataset":"prices", "source":"local",
        "coverage_days":null, "last_run":null,
    });
    let empty_status = http
        .get(&status_endpoint)
        .send()
        .await?
        .error_for_status()?;
    assert_eq!(
        serde_json::from_str::<Value>(&empty_status.text().await?)?,
        expected_status
    );

    archive.record_daily(
        &[
            json!({"fonKodu":"TLY","tarih":"2026-02-02","fiyat":2.0}),
            json!({"fonKodu":"TLY","tarih":"2026-02-01","fiyat":1.0}),
            json!({"fonKodu":"TLY","tarih":"2026-02-03","fiyat":3.0}),
        ],
        "YAT",
    )?;
    let first = chrono::NaiveDate::from_ymd_opt(2020, 1, 1).unwrap();
    archive.record_daily(
        &(0..1001)
            .map(|i| json!({"fonKodu":"BIG","tarih":(first + chrono::Duration::days(i)).to_string(),"fiyat":i+1}))
            .collect::<Vec<_>>(),
        "YAT",
    )?;
    drop(archive);

    let response = http.get(url(endpoint)).send().await?.error_for_status()?;
    let remote: Value = serde_json::from_str(&response.text().await?)?;
    let output = start()
        .args([
            "query",
            "prices",
            "--symbol",
            "tly",
            "--from",
            "2026-02-01",
            "--to",
            "2026-02-02",
            "--format",
            "json",
            "--db",
        ])
        .arg(&db)
        .output()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(remote, serde_json::from_slice::<Value>(&output.stdout)?);
    assert_eq!(
        remote,
        json!({
            "api_version":"v1", "dataset":"prices", "source":"local",
            "query":{"symbol":"TLY","from":"2026-02-01","to":"2026-02-02"},
            "coverage":{"state":"unknown"},
            "rows":[{"date":"2026-02-01","price":1.0},{"date":"2026-02-02","price":2.0}],
        })
    );

    let base_url = "/v1/datasets/prices";
    let long_symbol = "abc-def_01234567";
    let last = first + chrono::Duration::days(3659);
    let empty = http
        .get(url(&format!(
            "{base_url}?symbol={long_symbol}&from={first}&to={last}"
        )))
        .send()
        .await?
        .error_for_status()?;
    let empty: Value = serde_json::from_str(&empty.text().await?)?;
    assert_eq!(empty["query"]["symbol"], long_symbol.to_ascii_uppercase());
    assert_eq!(empty["rows"], json!([]));
    assert_eq!(empty["coverage"]["state"], "unknown");

    let too_long = last + chrono::Duration::days(1);
    let invalid = http
        .get(url(&format!(
            "{base_url}?symbol=TLY&from={first}&to={too_long}"
        )))
        .send()
        .await?;
    assert_eq!(invalid.status(), 400);
    let capped = http
        .get(url(&format!(
            "{base_url}?symbol=BIG&from={first}&to={last}"
        )))
        .send()
        .await?;
    assert_eq!(capped.status(), 422);
    assert_eq!(
        serde_json::from_str::<Value>(&capped.text().await?)?["code"],
        "row_limit"
    );

    let archived_status = http
        .get(&status_endpoint)
        .send()
        .await?
        .error_for_status()?;
    assert_eq!(
        serde_json::from_str::<Value>(&archived_status.text().await?)?,
        expected_status
    );
    let cli_status = start()
        .args(["status", "--local", "--format", "json", "--db"])
        .arg(&db)
        .output()?;
    assert!(
        cli_status.status.success(),
        "{}",
        String::from_utf8_lossy(&cli_status.stderr)
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&cli_status.stdout)?,
        expected_status
    );
    let mut archive = Archive::open(&db)?;
    assert_eq!(archive.complete_price_ingest(&[])?, 0);
    let proof = archive.price_ingest_last_run()?.unwrap();
    drop(archive);
    assert_eq!(proof["outcome"], "updated");
    let at_utc = proof["at_utc"].as_str().unwrap();
    assert!(at_utc.ends_with('Z') && chrono::DateTime::parse_from_rfc3339(at_utc).is_ok());
    let mut completed_status = expected_status;
    completed_status["last_run"] = proof;
    let before = std::fs::read(&db)?;
    let http_status = http
        .get(&status_endpoint)
        .send()
        .await?
        .error_for_status()?;
    assert_eq!(
        serde_json::from_str::<Value>(&http_status.text().await?)?,
        completed_status
    );
    let cli_status = start()
        .args(["status", "--local", "--format", "json", "--db"])
        .arg(&db)
        .output()?;
    assert!(cli_status.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&cli_status.stdout)?,
        completed_status
    );
    assert_eq!(std::fs::read(&db)?, before);

    let corrupt = scratch.0.join("bad.sqlite");
    std::fs::write(&corrupt, b"not sqlite data")?;
    let corrupt_status = start()
        .args(["status", "--local", "--db"])
        .arg(&corrupt)
        .output()?;
    assert!(!corrupt_status.status.success());
    assert!(String::from_utf8_lossy(&corrupt_status.stderr).contains("archive_error"));

    for route in ["/v1/capabilities", "/v1/status", endpoint] {
        let head = http.head(url(route)).send().await?;
        assert_eq!(head.status(), 405);
        assert_eq!(head.headers()["allow"], "GET");
        let post = http.post(url(route)).send().await?;
        assert_eq!(post.status(), 405);
        assert_eq!(post.headers()["allow"], "GET");
        assert_eq!(
            serde_json::from_str::<Value>(&post.text().await?)?["code"],
            "method_not_allowed"
        );
    }
    assert_eq!(http.get(url("/history/TLY")).send().await?.status(), 404);
    let capabilities = http
        .get(url("/v1/capabilities"))
        .send()
        .await?
        .error_for_status()?;
    assert_eq!(
        serde_json::from_str::<Value>(&capabilities.text().await?)?["datasets"],
        json!(["prices"])
    );
    Ok(())
}
