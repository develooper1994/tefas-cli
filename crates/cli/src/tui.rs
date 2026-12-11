//! Terminal dashboard (`tefas tui`, only with `--features tui`).

use std::path::PathBuf;
use std::time::Duration;

use clap::Args;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEventKind};
use ratatui::layout::{Constraint, Direction, Layout};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph, Row, Sparkline, Table, TableState};
use serde_json::Value;
use tefas::NetworkClient;
use tefas::analysis::{Fetcher, PricePoint};

#[derive(Args, Debug, Clone)]
pub struct TuiArgs {
    /// Fund codes to watch
    pub codes: Vec<String>,
    /// Or take the codes from a portfolio file
    #[arg(long)]
    pub portfolio: Option<PathBuf>,
    /// Months of price history
    #[arg(long, default_value_t = 3)]
    pub months: u32,
}

struct FundView {
    code: String,
    name: String,
    status: String,
    trading: String,
    prices: Vec<PricePoint>,
}

impl FundView {
    fn last(&self) -> Option<f64> {
        self.prices.last().map(|p| p.price)
    }
    fn change(&self, back: usize) -> Option<f64> {
        let n = self.prices.len();
        if n <= back {
            return None;
        }
        let a = self.prices[n - 1 - back].price;
        self.last()
            .filter(|_| a > 0.0)
            .map(|b| (b / a - 1.0) * 100.0)
    }
}

async fn load(client: &NetworkClient, base: &str, codes: &[String], months: u32) -> Vec<FundView> {
    let f = Fetcher::new(client, base);
    let statuses = tefas::fundstatus::fund_status(client, base, codes, true, 4)
        .await
        .unwrap_or_default();
    let mut out = Vec::new();
    for code in codes {
        let st = statuses
            .iter()
            .find(|s| s["code"].as_str() == Some(code.as_str()))
            .cloned()
            .unwrap_or(Value::Null);
        out.push(FundView {
            code: code.clone(),
            name: st["name"].as_str().unwrap_or("").to_string(),
            status: st["platform_status_text"]
                .as_str()
                .or(st["platform_status"].as_str())
                .unwrap_or("-")
                .to_string(),
            trading: st["trading"]["summary"].as_str().unwrap_or("").to_string(),
            prices: f.price_history(code, months).await.unwrap_or_default(),
        });
    }
    out
}

fn pct(v: Option<f64>) -> Span<'static> {
    match v {
        Some(x) => Span::styled(
            format!("{x:+.2}%"),
            Style::default().fg(if x >= 0.0 { Color::Green } else { Color::Red }),
        ),
        None => Span::raw("-"),
    }
}

pub async fn run(client: NetworkClient, base: String, a: TuiArgs) -> anyhow::Result<()> {
    let mut codes: Vec<String> = a.codes.iter().map(|c| c.trim().to_uppercase()).collect();
    if let Some(p) = &a.portfolio {
        codes.extend(
            tefas::portfolio::parse_portfolio(&std::fs::read_to_string(p)?)?
                .into_iter()
                .map(|h| h.code),
        );
    }
    codes.dedup();
    if codes.is_empty() {
        anyhow::bail!("give fund codes or --portfolio FILE");
    }
    eprintln!("Loading {} funds...", codes.len());
    let mut funds = load(&client, &base, &codes, a.months).await;
    let mut state = TableState::default().with_selected(Some(0));
    let mut terminal = ratatui::init();
    let result: anyhow::Result<()> = async {
        loop {
            terminal.draw(|frame| {
                let area = frame.area();
                let rows = Layout::default()
                    .direction(Direction::Vertical)
                    .constraints([
                        Constraint::Min(6),
                        Constraint::Length(9),
                        Constraint::Length(1),
                    ])
                    .split(area);
                let table_rows: Vec<Row<'_>> = funds
                    .iter()
                    .map(|f| {
                        Row::new(vec![
                            Line::from(f.code.clone()),
                            Line::from(f.name.chars().take(40).collect::<String>()),
                            Line::from(f.last().map(|p| format!("{p:.4}")).unwrap_or_default()),
                            Line::from(pct(f.change(1))),
                            Line::from(pct(f.change(5))),
                            Line::from(pct(f.change(f.prices.len().saturating_sub(1)))),
                            Line::from(f.status.clone()),
                        ])
                    })
                    .collect();
                let table = Table::new(
                    table_rows,
                    [
                        Constraint::Length(6),
                        Constraint::Min(20),
                        Constraint::Length(12),
                        Constraint::Length(9),
                        Constraint::Length(9),
                        Constraint::Length(9),
                        Constraint::Length(14),
                    ],
                )
                .header(
                    Row::new(["KOD", "FON", "FİYAT", "1G", "1H", "DÖNEM", "DURUM"])
                        .style(Style::default().add_modifier(Modifier::BOLD)),
                )
                .row_highlight_style(Style::default().add_modifier(Modifier::REVERSED))
                .block(Block::default().borders(Borders::ALL).title(" TEFAS "));
                frame.render_stateful_widget(table, rows[0], &mut state);

                if let Some(f) = state.selected().and_then(|i| funds.get(i)) {
                    let detail = Layout::default()
                        .direction(Direction::Horizontal)
                        .constraints([Constraint::Percentage(70), Constraint::Percentage(30)])
                        .split(rows[1]);
                    let min = f
                        .prices
                        .iter()
                        .map(|p| p.price)
                        .fold(f64::INFINITY, f64::min);
                    let data: Vec<u64> = f
                        .prices
                        .iter()
                        .map(|p| {
                            // Relative height for the sparkline; >= 0 since `min` is
                            // the minimum, and float-to-int `as` saturates.
                            #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                            let h = ((p.price - min) * 1_000_000.0 / min.max(1e-9)) as u64;
                            h.saturating_add(1)
                        })
                        .collect();
                    frame.render_widget(
                        Sparkline::default()
                            .block(
                                Block::default()
                                    .borders(Borders::ALL)
                                    .title(format!(" {} — {} ay ", f.code, a.months)),
                            )
                            .data(&data)
                            .style(Style::default().fg(Color::Cyan)),
                        detail[0],
                    );
                    let info = vec![
                        Line::from(f.name.clone()),
                        Line::from(format!("Durum: {}", f.status)),
                        Line::from(format!(
                            "İşlem: {}",
                            if f.trading.is_empty() {
                                "-"
                            } else {
                                &f.trading
                            }
                        )),
                        Line::from(format!(
                            "Son: {} ({})",
                            f.last().map(|p| format!("{p:.6}")).unwrap_or_default(),
                            f.prices.last().map(|p| p.date.as_str()).unwrap_or("-")
                        )),
                    ];
                    frame.render_widget(
                        Paragraph::new(info)
                            .block(Block::default().borders(Borders::ALL).title(" Bilgi ")),
                        detail[1],
                    );
                }
                frame.render_widget(Paragraph::new("↑/↓ seç · r yenile · q çık"), rows[2]);
            })?;
            if event::poll(Duration::from_millis(250))?
                && let Event::Key(k) = event::read()?
            {
                if k.kind != KeyEventKind::Press {
                    continue;
                }
                match k.code {
                    KeyCode::Char('q') | KeyCode::Esc => break,
                    KeyCode::Down | KeyCode::Char('j') => state.select_next(),
                    KeyCode::Up | KeyCode::Char('k') => state.select_previous(),
                    KeyCode::Char('r') => funds = load(&client, &base, &codes, a.months).await,
                    _ => {}
                }
            }
        }
        Ok(())
    }
    .await;
    ratatui::restore();
    result
}
