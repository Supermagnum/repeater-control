//! Run the simulation harness interactively (in-process, no daemon).

use anyhow::Result;
use repeater_sim::{default_flowgraph_dir, SimHarness};
use std::env;
use std::io::{self, BufRead, Write};
use tracing_subscriber::EnvFilter;

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env().add_directive("info".parse()?))
        .init();

    let dir = default_flowgraph_dir();
    let mut args = env::args().skip(1);
    if args.next().as_deref() == Some("snapshot") {
        let mut harness = SimHarness::new(dir)?;
        harness.admin_line("load nfm_70cm_rx.grc module 1").ok();
        harness.admin_line("load nfm_2m_tx.grc module 2").ok();
        harness.admin_line("module 1 power 2.5").ok();
        harness.admin_line("module 1 pa-temp 32").ok();
        harness.admin_line("module 2 pa-temp 28").ok();
        harness.admin_line("battery temp 22").ok();
        harness.engine.tick();
        let modules = harness.engine.modules.all_states();
        let battery = harness.engine.safety.battery().clone();
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "modules": modules,
                "battery": battery,
            }))?
        );
        return Ok(());
    }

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
