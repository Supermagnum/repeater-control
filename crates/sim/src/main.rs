//! Run the simulation harness interactively (in-process, no daemon).

use anyhow::Result;
use repeater_sim::{default_flowgraph_dir, SimHarness};
use std::io::{self, BufRead, Write};
use tracing_subscriber::EnvFilter;

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env().add_directive("info".parse()?))
        .init();

    let dir = default_flowgraph_dir();
    println!("flowgraph dir: {}", dir.display());
    let mut harness = SimHarness::new(dir)?;
    println!("Simulation ready. Commands as SYSOP. Type 'quit' to exit.");

    let stdin = io::stdin();
    let mut stdout = io::stdout();
    loop {
        print!("sim> ");
        stdout.flush()?;
        let mut line = String::new();
        if stdin.lock().read_line(&mut line)? == 0 {
            break;
        }
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if line == "quit" || line == "exit" {
            break;
        }
        if line == "tick" {
            harness.engine.tick();
            println!("ok");
            continue;
        }
        match harness.admin_line(line) {
            Ok(msg) => println!("{msg}"),
            Err(e) => eprintln!("error: {e}"),
        }
    }
    Ok(())
}
