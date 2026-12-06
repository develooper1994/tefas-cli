//! Notification channels for `tefas watch`.

use serde_json::json;
use std::time::Duration;

fn http() -> anyhow::Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .user_agent(concat!("tefas-cli/", env!("CARGO_PKG_VERSION")))
        .build()?)
}

fn env(name: &str) -> anyhow::Result<String> {
    std::env::var(name)
        .ok()
        .filter(|v| !v.trim().is_empty())
        .ok_or_else(|| anyhow::anyhow!("environment variable {name} is not set"))
}

async fn check(resp: reqwest::Response) -> anyhow::Result<()> {
    let status = resp.status();
    if status.is_success() {
        Ok(())
    } else {
        let body = resp.text().await.unwrap_or_default();
        anyhow::bail!(
            "HTTP {status}: {}",
            body.chars().take(300).collect::<String>()
        )
    }
}

/// Telegram bot message (TELEGRAM_BOT_TOKEN, TELEGRAM_CHAT_ID).
pub async fn telegram(text: &str) -> anyhow::Result<()> {
    let token = env("TELEGRAM_BOT_TOKEN")?;
    let chat = env("TELEGRAM_CHAT_ID")?;
    let url = format!("https://api.telegram.org/bot{token}/sendMessage");
    // Telegram limits messages to 4096 characters.
    let text: String = text.chars().take(4000).collect();
    let resp = http()?
        .post(url)
        .json(&json!({"chat_id": chat, "text": text, "disable_web_page_preview": true}))
        .send()
        .await?;
    check(resp).await
}

/// Generic webhook: POST {"text": ..., "content": ...} (Slack uses `text`,
/// Discord uses `content`).
pub async fn webhook(url: &str, text: &str) -> anyhow::Result<()> {
    let short: String = text.chars().take(1900).collect();
    let resp = http()?
        .post(url)
        .json(&json!({"text": text, "content": short}))
        .send()
        .await?;
    check(resp).await
}

/// Open a GitHub issue (GITHUB_TOKEN, GITHUB_REPOSITORY=owner/repo).
pub async fn github_issue(title: &str, body: &str) -> anyhow::Result<()> {
    let token = env("GITHUB_TOKEN")?;
    let repo = env("GITHUB_REPOSITORY")?;
    let api = std::env::var("GITHUB_API_URL").unwrap_or_else(|_| "https://api.github.com".into());
    let resp = http()?
        .post(format!("{api}/repos/{repo}/issues"))
        .bearer_auth(token)
        .header("Accept", "application/vnd.github+json")
        .json(&json!({"title": title, "body": body, "labels": ["tefas-watch"]}))
        .send()
        .await?;
    check(resp).await
}
