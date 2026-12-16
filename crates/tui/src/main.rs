//! SSH-friendly terminal UI for administering the repeater.

mod app;
mod client;
mod model;
mod screenshot;
mod ui;

use anyhow::{Context, Result};
use app::App;
use clap::Parser;
use client::DaemonClient;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use model::{LogRow, SessionRow, StatusSnapshot, UserRow};
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;
use repeater_core::config::{Config, DEFAULT_CONFIG_PATH};
use repeater_core::module::ModuleState;
use repeater_core::protocol::SocketResponse;
use repeater_core::safety::BatteryState;
use std::io::{self, stdout};
use std::panic;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::sync::mpsc;

#[derive(Parser, Debug)]
#[command(name = "repeater-tui", about = "Terminal UI for repeater-control")]
struct Args {
    /// Path to config.toml (used to resolve the control socket)
    #[arg(long, default_value = DEFAULT_CONFIG_PATH)]
    config: PathBuf,

    /// Unix control socket (overrides config)
    #[arg(long)]
    socket: Option<PathBuf>,

    /// Callsign for the control session
    #[arg(long, default_value = "SYSOP")]
    callsign: String,

    /// Status poll interval in milliseconds
    #[arg(long, default_value_t = 1000)]
    interval_ms: u64,

    /// Run with sample data (no daemon required)
    #[arg(long)]
    demo: bool,

    /// Force ASCII borders / glyphs
    #[arg(long)]
    ascii: bool,

    /// Render the main screen with demo data to a PNG and exit
    #[arg(long)]
    screenshot: Option<PathBuf>,
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    let ascii = args.ascii || !locale_is_utf8();

    if let Some(path) = args.screenshot {
        screenshot::write_png(&path, 100, 28)?;
        println!("wrote {}", path.display());
        return Ok(());
    }

    let (tx, mut rx) = mpsc::channel::<StatusSnapshot>(4);
    let demo = args.demo;
    if demo {
        let _ = tx.send(StatusSnapshot::demo()).await;
    } else {
        let sock = args.socket.clone().unwrap_or_else(|| {
            Config::load(&args.config)
                .map(|c| c.socket.path)
                .unwrap_or_else(|_| PathBuf::from("/run/repeater-control/control.sock"))
        });
        let callsign = args.callsign.clone();
        let interval = Duration::from_millis(args.interval_ms);
        tokio::spawn(async move {
            poll_loop(sock, callsign, interval, tx).await;
        });
    }

    let mut app = App::new(demo, ascii);
    let mut cmd_tx: Option<mpsc::Sender<String>> = None;
    if !demo {
        let sock = args.socket.unwrap_or_else(|| {
            Config::load(&args.config)
                .map(|c| c.socket.path)
                .unwrap_or_else(|_| PathBuf::from("/run/repeater-control/control.sock"))
        });
        let callsign = args.callsign.clone();
        let (ctx, mut crx) = mpsc::channel::<String>(8);
        cmd_tx = Some(ctx);
        tokio::spawn(async move {
            command_loop(sock, callsign, &mut crx).await;
        });
    }

    let mut terminal = setup_terminal()?;
    let result = run_ui(&mut terminal, &mut app, &mut rx, cmd_tx.as_ref()).await;
    restore_terminal(&mut terminal)?;
    result
}

async fn run_ui(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    app: &mut App,
    rx: &mut mpsc::Receiver<StatusSnapshot>,
    cmd_tx: Option<&mpsc::Sender<String>>,
) -> Result<()> {
    loop {
        while let Ok(snap) = rx.try_recv() {
            app.apply_snapshot(snap);
        }

        terminal.draw(|f| ui::draw(f, app))?;

        if event::poll(Duration::from_millis(100))? {
            match event::read()? {
                Event::Key(key) if key.kind == KeyEventKind::Press => {
                    if let Some(action) = app.confirm.clone() {
                        match key.code {
                            KeyCode::Char('y') | KeyCode::Char('Y') => {
                                app.confirm = None;
                                if app.demo {
                                    app.status_line =
                                        format!("demo: would run `{}`", action.command);
                                } else if let Some(tx) = cmd_tx {
                                    let _ = tx.try_send(action.command.clone());
                                    app.status_line = format!("sent: {}", action.command);
                                }
                            }
                            KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => {
                                app.confirm = None;
                                app.status_line = "cancelled".into();
                            }
                            _ => {}
                        }
                    } else {
                        match key.code {
                            KeyCode::Char('q') | KeyCode::Char('Q') => {
                                app.quit = true;
                            }
                            KeyCode::Down | KeyCode::Char('j') => app.next_menu(),
                            KeyCode::Up | KeyCode::Char('k') => app.prev_menu(),
                            KeyCode::Tab => app.next_action(),
                            KeyCode::Enter => app.request_confirm_selected_action(),
                            _ => {}
                        }
                    }
                }
                Event::Resize(_, _) => {
                    // Next draw uses the new size automatically.
                }
                _ => {}
            }
        }

        if app.quit {
            break;
        }
    }
    Ok(())
}

async fn poll_loop(
    socket: PathBuf,
    callsign: String,
    interval: Duration,
    tx: mpsc::Sender<StatusSnapshot>,
) {
    loop {
        let snap = match fetch_snapshot(&socket, &callsign).await {
            Ok(s) => s,
            Err(e) => StatusSnapshot {
                connected: false,
                last_error: Some(e.to_string()),
                ..StatusSnapshot::default()
            },
        };
        if tx.send(snap).await.is_err() {
            break;
        }
        tokio::time::sleep(interval).await;
    }
}

async fn command_loop(socket: PathBuf, callsign: String, rx: &mut mpsc::Receiver<String>) {
    while let Some(line) = rx.recv().await {
        match DaemonClient::connect(&socket, &callsign).await {
            Ok(mut client) => {
                let _ = client.command(&line).await;
            }
            Err(_) => {
                // UI will surface connection errors via the poller.
            }
        }
    }
}

async fn fetch_snapshot(socket: &Path, callsign: &str) -> Result<StatusSnapshot> {
    let mut client = DaemonClient::connect(socket, callsign).await?;
    let status = client.command("status").await?;
    let users = client.command("users").await?;
    let logs = client.command("logs").await?;
    let gnss = client.command("gnss status").await.ok();
    let ntp = client.command("timeserver status").await.ok();

    let mut snap = StatusSnapshot {
        connected: true,
        ..StatusSnapshot::default()
    };

    if let SocketResponse::Ok {
        data: Some(data), ..
    } = status
    {
        if let Some(modules) = data.get("modules") {
            snap.modules =
                serde_json::from_value::<Vec<ModuleState>>(modules.clone()).unwrap_or_default();
        }
        if let Some(battery) = data.get("battery") {
            snap.battery =
                serde_json::from_value::<BatteryState>(battery.clone()).unwrap_or_default();
        }
        if let Some(ts) = data.get("time_source").and_then(|v| v.as_str()) {
            snap.time_source = ts.to_string();
        }
        if let Some(sessions) = data.get("sessions") {
            snap.sessions = sessions
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|s| {
                    Some(SessionRow {
                        callsign: s.get("user")?.get("callsign")?.as_str()?.to_string(),
                        role: s.get("user")?.get("role")?.as_str()?.to_string(),
                    })
                })
                .collect();
        }
    }

    if let SocketResponse::Ok {
        data: Some(data), ..
    } = users
    {
        if let Some(list) = data.get("users") {
            snap.users = list
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|u| {
                    Some(UserRow {
                        callsign: u.get("callsign")?.as_str()?.to_string(),
                        role: u.get("role")?.as_str()?.to_string(),
                    })
                })
                .collect();
        }
    }

    if let SocketResponse::Ok {
        data: Some(data), ..
    } = logs
    {
        if let Some(entries) = data.get("entries") {
            snap.logs = serde_json::from_value::<Vec<LogRow>>(entries.clone()).unwrap_or_default();
        }
    }

    if let Some(SocketResponse::Ok {
        data: Some(data), ..
    }) = gnss
    {
        snap.gnss_available = data.get("available").and_then(|v| v.as_bool());
    }
    if let Some(SocketResponse::Ok {
        data: Some(data), ..
    }) = ntp
    {
        snap.timeserver_available = data.get("available").and_then(|v| v.as_bool());
    }

    Ok(snap)
}

fn setup_terminal() -> Result<Terminal<CrosstermBackend<io::Stdout>>> {
    enable_raw_mode().context("enable raw mode")?;
    let mut out = stdout();
    execute!(out, EnterAlternateScreen).context("enter alternate screen")?;
    let backend = CrosstermBackend::new(out);
    let terminal = Terminal::new(backend).context("create terminal")?;

    let original = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        let _ = restore_terminal_best_effort();
        original(info);
    }));
    Ok(terminal)
}

fn restore_terminal(terminal: &mut Terminal<CrosstermBackend<io::Stdout>>) -> Result<()> {
    disable_raw_mode().ok();
    execute!(terminal.backend_mut(), LeaveAlternateScreen).ok();
    terminal.show_cursor().ok();
    Ok(())
}

fn restore_terminal_best_effort() -> Result<()> {
    disable_raw_mode().ok();
    execute!(stdout(), LeaveAlternateScreen).ok();
    Ok(())
}

fn locale_is_utf8() -> bool {
    for key in ["LC_ALL", "LC_CTYPE", "LANG"] {
        if let Ok(v) = std::env::var(key) {
            let lower = v.to_ascii_lowercase();
            if lower.contains("utf-8") || lower.contains("utf8") {
                return true;
            }
            if !v.is_empty() && v != "C" {
                return false;
            }
        }
    }
    true
}
