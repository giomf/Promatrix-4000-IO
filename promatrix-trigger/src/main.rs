//! `promatrix-trigger` — switches the AM03127 display pages on input changes
//! of a Promatrix-4000-IO board. See "Display pages" in the top-level README.

use std::path::PathBuf;
use std::time::Duration;

use am03127_client::PanelClient;
use am03127_client::config::Config;
use am03127_commands::schedule::{Schedule, ScheduleDateTime};
use anyhow::{Context, Result};
use clap::Parser;
use promatrix_io::{Client, Event, FIRST_INPUT};
use tokio::sync::watch;

/// Inputs, wired 1:1 to the SAA outputs (OUT n = In n).
const IN_ARMED: u8 = 2;
const IN_ALARM: u8 = 3;
const IN_ACCEPTED: u8 = 4;
const IN_DOORBELL: u8 = 5;
const IN_GATE: u8 = 6;
const IN_CHIEF: u8 = 7;

/// Pages, see the README's pages table. A (blank) is the panels' default
/// page, shown when no schedule is set. Several letters play in sequence.
const PAGE_BLANK: &str = "A";
const PAGE_STANDARD: &str = "B";
const PAGE_ALARM: &str = "CD";
const PAGE_ACCEPTED: &str = "E";
const PAGE_DOORBELL: &str = "G";
const PAGE_GATE: &str = "Y";
const PAGE_CHIEF: &str = "X";

/// Panels in the vehicle hall, the only ones that show page Y (gate moving).
const HALL_PANELS: [&str; 2] = ["Remise Links", "Remise Rechts"];

/// Panel schedule slot that shows every page but the blank one.
const SCHEDULE_ID: char = 'A';

/// Per-request timeout, so an offline panel can't hang its task.
const PANEL_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Parser)]
#[command(about = "Switch AM03127 display pages on Promatrix-4000-IO input changes")]
struct Cli {
    /// Serial port the board's data interface is on, e.g. /dev/ttyACM0.
    #[arg(short, long, env = "PROMATRIX_PORT")]
    port: String,

    /// AM03127 panel config (same TOML the `am03127-cli` uses).
    #[arg(long, env = "PROMATRIX_PANEL_CONFIG")]
    panel_config: PathBuf,
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    // Same selection as `am03127-cli` without `--panels`: all non-hidden ones.
    let config = Config::from_file(&cli.panel_config)?;
    let panels = config.select_panels(&[])?;
    println!("{} panels configured", panels.len());
    for hall in HALL_PANELS {
        if !panels.iter().any(|p| p.name.eq_ignore_ascii_case(hall)) {
            eprintln!("hall panel {hall:?} not configured, page Y won't show on it");
        }
    }

    let mut client = Client::open(&cli.port).with_context(|| format!("opening {}", cli.port))?;
    let (_outputs, mut inputs) = client.status()?;

    // Each panel follows the latest input levels in its own task: an offline
    // panel delays neither the others nor this loop, and changes that arrive
    // while a request is running collapse into the latest state.
    let rt = tokio::runtime::Runtime::new()?;
    let (tx, rx) = watch::channel(inputs);
    for p in panels {
        let hall = HALL_PANELS.iter().any(|h| p.name.eq_ignore_ascii_case(h));
        let client = PanelClient::new(&p.address);
        rt.spawn(drive(p.name.clone(), client, hall, rx.clone()));
    }

    loop {
        if let Event::InputChanged { input, value } = client.recv_event()? {
            println!("In{input} {}", on_off(value));
            let bit = 1 << (input - FIRST_INPUT);
            inputs = if value { inputs | bit } else { inputs & !bit };
            tx.send_replace(inputs);
        }
    }
}

/// Sends one panel the page for the current inputs on every change; a failed
/// request is not retried, the next input change sends again.
async fn drive(name: String, client: PanelClient, hall: bool, mut inputs: watch::Receiver<u8>) {
    loop {
        let page = page(*inputs.borrow_and_update(), hall);
        println!("{name}: page {page}");
        let request = async {
            if page == PAGE_BLANK {
                client.delete_schedule(SCHEDULE_ID).await
            } else {
                client.set_schedule(&always(page)).await
            }
        };
        match tokio::time::timeout(PANEL_TIMEOUT, request).await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => eprintln!("{name}: {e:#}"),
            Err(_) => eprintln!("{name}: timed out"),
        }
        if inputs.changed().await.is_err() {
            return;
        }
    }
}

/// The page for the current input levels: the matching row of the README's
/// pages table with the highest priority.
fn page(inputs: u8, hall: bool) -> &'static str {
    let on = |input: u8| (inputs >> (input - FIRST_INPUT)) & 1 == 1;
    let armed = on(IN_ARMED);
    if on(IN_ALARM) {
        PAGE_ALARM
    } else if on(IN_ACCEPTED) {
        PAGE_ACCEPTED
    } else if on(IN_GATE) && !armed && hall {
        PAGE_GATE
    } else if on(IN_DOORBELL) && !armed {
        PAGE_DOORBELL
    } else if on(IN_CHIEF) && !armed {
        PAGE_CHIEF
    } else if armed {
        PAGE_BLANK
    } else {
        PAGE_STANDARD
    }
}

/// A schedule showing `pages` from now on until 2099.
fn always(pages: &str) -> Schedule {
    Schedule::new(
        SCHEDULE_ID,
        ScheduleDateTime {
            year: 0,
            month: 1,
            day: 1,
            hour: 0,
            minute: 0,
        },
        ScheduleDateTime {
            year: 99,
            month: 12,
            day: 31,
            hour: 23,
            minute: 59,
        },
        pages.to_string(),
    )
}

fn on_off(value: bool) -> &'static str {
    if value { "on" } else { "off" }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inputs(on: &[u8]) -> u8 {
        on.iter().fold(0, |acc, &i| acc | 1 << (i - FIRST_INPUT))
    }

    #[test]
    fn pages() {
        let cases: &[(&[u8], bool, &str)] = &[
            (&[], false, "B"),
            (&[IN_ARMED], false, "A"),
            (&[IN_ALARM], false, "CD"),
            (&[IN_ARMED, IN_ALARM], false, "CD"),
            (&[IN_ALARM, IN_ACCEPTED], false, "CD"),
            (&[IN_ACCEPTED], false, "E"),
            (&[IN_ARMED, IN_ACCEPTED], false, "E"),
            (&[IN_DOORBELL], false, "G"),
            (&[IN_ARMED, IN_DOORBELL], false, "A"),
            (&[IN_GATE], true, "Y"),
            (&[IN_GATE], false, "B"),
            (&[IN_GATE, IN_DOORBELL], true, "Y"),
            (&[IN_GATE, IN_DOORBELL], false, "G"),
            (&[IN_ARMED, IN_GATE], true, "A"),
            (&[IN_ALARM, IN_GATE, IN_DOORBELL], true, "CD"),
            (&[IN_CHIEF], false, "X"),
            (&[IN_ARMED, IN_CHIEF], false, "A"),
            (&[IN_CHIEF, IN_DOORBELL], false, "G"),
            (&[IN_CHIEF, IN_GATE], true, "Y"),
            (&[IN_CHIEF, IN_GATE], false, "X"),
            (&[IN_CHIEF, IN_ALARM], false, "CD"),
            (&[IN_CHIEF, IN_ACCEPTED], false, "E"),
        ];
        for &(on, hall, want) in cases {
            assert_eq!(page(inputs(on), hall), want, "inputs {on:?}, hall {hall}");
        }
    }
}
