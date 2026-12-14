//! repeater-control CLI and daemon entrypoint.

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use repeater_battery::BatteryPlugin;
use repeater_core::clock::InstantClock;
use repeater_core::config::{Config, DEFAULT_CONFIG_PATH};
use repeater_core::engine::Engine;
use repeater_core::protocol::{SocketRequest, SocketResponse};
use repeater_core::time_source::{TimeSource, TimeSourceKind, ToggleTimeSource};
use repeater_gnss::{GnssPlugin, GnssTimeSource};
use repeater_gnuradio::{AudioRelay, GnuRadioPlugin, GnuRadioRunner};
use repeater_timeserver::{TimeserverPlugin, TimeserverTimeSource};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tracing_subscriber::EnvFilter;
use uuid::Uuid;

#[derive(Parser, Debug)]
#[command(name = "repeater-control", about = "Repeater control system")]
struct Args {
    /// Path to config.toml
    #[arg(long, default_value = DEFAULT_CONFIG_PATH)]
    config: PathBuf,

    /// Run with simulation plugins (no gpsd/chrony/hardware)
    #[arg(long)]
    sim: bool,

    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Start the control daemon (Unix socket server)
    Daemon,
    /// Send a single command via the control socket
    Cmd {
        #[arg(long)]
        callsign: String,
        line: String,
        #[arg(long)]
        socket: Option<PathBuf>,
    },
    /// Interactive shell against a running daemon
    Shell {
        #[arg(long, default_value = "SYSOP")]
        callsign: String,
        #[arg(long)]
        socket: Option<PathBuf>,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env().add_directive("info".parse()?))
        .init();

    let args = Args::parse();
    match args.command.unwrap_or(Commands::Daemon) {
        Commands::Daemon => run_daemon(args.config, args.sim).await,
        Commands::Cmd {
            callsign,
            line,
            socket,
        } => {
            let sock = socket.unwrap_or_else(|| default_socket(&args.config));
            client_cmd(&sock, &callsign, &line).await
        }
        Commands::Shell { callsign, socket } => {
            let sock = socket.unwrap_or_else(|| default_socket(&args.config));
            client_shell(&sock, &callsign).await
        }
    }
}

fn default_socket(config_path: &Path) -> PathBuf {
    Config::load(config_path)
        .map(|c| c.socket.path)
        .unwrap_or_else(|_| PathBuf::from("/run/repeater-control/control.sock"))
}

fn build_engine(config_path: PathBuf, sim: bool) -> Result<Engine> {
    let config = if config_path.exists() {
        Config::load(&config_path)?
    } else {
        tracing::warn!("config {} not found; using defaults", config_path.display());
        Config::default()
    };
    config.validate()?;

    let mut engine = Engine::new(config, config_path, Arc::new(InstantClock));

    let gnss = GnssPlugin::new(sim);
    let gnss_src = gnss.time_source();
    engine
        .time_sources
        .register(Box::new(GnssTimeSource(gnss_src)));
    engine.register_plugin(Box::new(gnss))?;

    let remote = Arc::new(ToggleTimeSource::new(
        TimeSourceKind::RemoteGnss,
        false,
        "linked remote repeater GNSS",
    ));
    struct ArcRemote(Arc<ToggleTimeSource>);
    impl TimeSource for ArcRemote {
        fn kind(&self) -> TimeSourceKind {
            self.0.kind()
        }
        fn is_available(&self) -> bool {
            self.0.is_available()
        }
        fn description(&self) -> &str {
            self.0.description()
        }
    }
    engine.time_sources.register(Box::new(ArcRemote(remote)));

    let ts = TimeserverPlugin::new(sim);
    let ts_src = ts.time_source();
    engine
        .time_sources
        .register(Box::new(TimeserverTimeSource(ts_src)));
    engine.register_plugin(Box::new(ts))?;

    let runner = Arc::new(GnuRadioRunner::dry_run_default());
    let relay = Arc::new(AudioRelay::new());
    let gr = GnuRadioPlugin::new(runner.clone(), relay);
    engine.flowgraph_runner = Some(runner);
    engine.register_plugin(Box::new(gr))?;

    let battery = BatteryPlugin::new(engine.config.battery.clone(), sim);
    engine.register_plugin(Box::new(battery))?;

    engine.tick();
    Ok(engine)
}

async fn run_daemon(config_path: PathBuf, sim: bool) -> Result<()> {
    if effective_uid() == 0 {
        anyhow::bail!("refusing to run as root; use the 'repeater' system user");
    }

    let engine = build_engine(config_path, sim)?;
    let sock_path = engine.config.socket.path.clone();
    if let Some(parent) = sock_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let _ = std::fs::remove_file(&sock_path);
    let listener =
        UnixListener::bind(&sock_path).with_context(|| format!("bind {}", sock_path.display()))?;
    tracing::info!("listening on {}", sock_path.display());

    let engine = Arc::new(tokio::sync::Mutex::new(engine));

    loop {
        let (stream, _) = listener.accept().await?;
        let engine = engine.clone();
        tokio::spawn(async move {
            if let Err(e) = handle_client(stream, engine).await {
                tracing::warn!("client error: {e:#}");
            }
        });
    }
}

async fn handle_client(stream: UnixStream, engine: Arc<tokio::sync::Mutex<Engine>>) -> Result<()> {
    let (reader, mut writer) = stream.into_split();
    let mut lines = BufReader::new(reader).lines();
    while let Some(line) = lines.next_line().await? {
        let req: SocketRequest = match serde_json::from_str(&line) {
            Ok(r) => r,
            Err(e) => {
                let resp = SocketResponse::Error {
                    message: format!("invalid JSON: {e}"),
                };
                writer
                    .write_all(format!("{}\n", serde_json::to_string(&resp)?).as_bytes())
                    .await?;
                continue;
            }
        };
        let resp = {
            let mut eng = engine.lock().await;
            eng.tick();
            eng.handle_socket(req)
        };
        writer
            .write_all(format!("{}\n", serde_json::to_string(&resp)?).as_bytes())
            .await?;
    }
    Ok(())
}

async fn client_cmd(socket: &Path, callsign: &str, line: &str) -> Result<()> {
    let mut stream = UnixStream::connect(socket)
        .await
        .with_context(|| format!("connect {}", socket.display()))?;
    let session_id = login(&mut stream, callsign).await?;
    let req = SocketRequest::Command {
        session_id,
        line: line.to_string(),
    };
    let resp = roundtrip(&mut stream, &req).await?;
    print_response(&resp);
    Ok(())
}

async fn client_shell(socket: &Path, callsign: &str) -> Result<()> {
    let mut stream = UnixStream::connect(socket)
        .await
        .with_context(|| format!("connect {}", socket.display()))?;
    let session_id = login(&mut stream, callsign).await?;
    println!("session {session_id} as {callsign}. Type commands, or 'quit'.");
    let stdin = tokio::io::BufReader::new(tokio::io::stdin());
    let mut lines = stdin.lines();
    while let Some(line) = lines.next_line().await? {
        if line == "quit" || line == "exit" {
            break;
        }
        let req = SocketRequest::Command { session_id, line };
        let resp = roundtrip(&mut stream, &req).await?;
        print_response(&resp);
    }
    Ok(())
}

async fn login(stream: &mut UnixStream, callsign: &str) -> Result<Uuid> {
    let resp = roundtrip(
        stream,
        &SocketRequest::Login {
            callsign: callsign.to_string(),
        },
    )
    .await?;
    match resp {
        SocketResponse::Ok {
            session_id: Some(id),
            ..
        } => Ok(id),
        SocketResponse::Error { message } => anyhow::bail!(message),
        other => anyhow::bail!("unexpected login response: {other:?}"),
    }
}

async fn roundtrip(stream: &mut UnixStream, req: &SocketRequest) -> Result<SocketResponse> {
    let payload = serde_json::to_string(req)? + "\n";
    stream.write_all(payload.as_bytes()).await?;
    let mut reader = BufReader::new(&mut *stream);
    let mut line = String::new();
    reader.read_line(&mut line).await?;
    Ok(serde_json::from_str(line.trim())?)
}

fn print_response(resp: &SocketResponse) {
    match resp {
        SocketResponse::Ok { message, .. } => println!("{message}"),
        SocketResponse::Error { message } => eprintln!("error: {message}"),
        SocketResponse::Pong => println!("pong"),
    }
}

fn effective_uid() -> u32 {
    #[cfg(unix)]
    {
        extern "C" {
            fn geteuid() -> u32;
        }
        // SAFETY: geteuid is a simple POSIX libc call with no side effects.
        unsafe { geteuid() }
    }
    #[cfg(not(unix))]
    {
        1000
    }
}
