//! `promatrix-trigger` — switches the AM03127 display pages on input changes
//! of a Promatrix-4000-IO board. See "Display pages" in the top-level README.

use std::path::PathBuf;
use std::time::Duration;

use am03127_client::PanelClient;
use am03127_client::config::Config;
use am03127_commands::schedule::{Schedule, ScheduleDateTime};
use anyhow::{Context, Result, anyhow};
use clap::Parser;
use promatrix_io::{Client, Event, FIRST_INPUT};
use tokio::task::JoinSet;

/// Inputs, wired 1:1 to the SAA outputs (OUT n = In n).
const IN_ARMED: u8 = 2;
const IN_ALARM: u8 = 3;
const IN_ACCEPTED: u8 = 4;
const IN_DOORBELL: u8 = 5;
const IN_GATE: u8 = 6;

/// Page A (blank) is the panels' default page, shown when no schedule is set.
const PAGE_BLANK: char = 'A';

/// Panels in the vehicle hall, the only ones that show page F (gate moving).
const HALL_PANELS: [&str; 2] = ["Remise Links", "Remise Rechts"];

/// Panel schedule slot that shows every page but the blank one.
const SCHEDULE_ID: char = 'A';

/// Per-panel request timeout, so an offline panel can't stall the event loop.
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

struct Panel {
    name: String,
    client: PanelClient,
    hall: bool,
    /// Page last set successfully; `None` until then, so it gets sent.
    page: Option<char>,
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    // Same selection as `am03127-cli` without `--panels`: all non-hidden ones.
    let config = Config::from_file(&cli.panel_config)?;
    let mut panels: Vec<Panel> = config
        .select_panels(&[])?
        .iter()
        .map(|p| Panel {
            name: p.name.clone(),
            client: PanelClient::new(&p.address),
            hall: HALL_PANELS.contains(&p.name.as_str()),
            page: None,
        })
        .collect();
    println!("{} panels configured", panels.len());

    // The panel client is async; the event loop stays blocking and just
    // waits for each panel update to finish.
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;

    let mut client = Client::open(&cli.port).with_context(|| format!("opening {}", cli.port))?;

    // Bring the panels in line with the current state, e.g. after a restart.
    let (_outputs, mut inputs) = client.status()?;
    rt.block_on(update(&mut panels, inputs));

    loop {
        if let Event::InputChanged { input, value } = client.recv_event()? {
            println!("In{input} {}", on_off(value));
            let bit = 1 << (input - FIRST_INPUT);
            inputs = if value { inputs | bit } else { inputs & !bit };
            rt.block_on(update(&mut panels, inputs));
        }
    }
}

/// The page for the current input levels: the matching row of the README's
/// pages table with the highest priority.
fn page(inputs: u8, hall: bool) -> char {
    let on = |input: u8| (inputs >> (input - FIRST_INPUT)) & 1 == 1;
    let armed = on(IN_ARMED);
    if on(IN_ACCEPTED) {
        'D'
    } else if on(IN_ALARM) {
        'C'
    } else if on(IN_GATE) && !armed && hall {
        'F'
    } else if on(IN_DOORBELL) && !armed {
        'E'
    } else if armed {
        PAGE_BLANK
    } else {
        'B'
    }
}

/// Sends the page to every panel whose page changed or failed last time.
async fn update(panels: &mut [Panel], inputs: u8) {
    let mut set = JoinSet::new();
    for (i, panel) in panels.iter().enumerate() {
        let page = page(inputs, panel.hall);
        if panel.page == Some(page) {
            continue;
        }
        println!("{}: page {page}", panel.name);
        let client = panel.client.clone();
        set.spawn(async move {
            let request = async {
                if page == PAGE_BLANK {
                    client.delete_schedule(SCHEDULE_ID).await
                } else {
                    client.set_schedule(&always(page)).await
                }
            };
            let result = tokio::time::timeout(PANEL_TIMEOUT, request)
                .await
                .unwrap_or_else(|_| Err(anyhow!("timed out")));
            (i, page, result)
        });
    }

    // One unreachable panel must not stop the others or the trigger itself.
    while let Some(joined) = set.join_next().await {
        match joined {
            Ok((i, page, Ok(_))) => panels[i].page = Some(page),
            Ok((i, _, Err(e))) => eprintln!("{}: {e:#}", panels[i].name),
            Err(e) => eprintln!("panel task failed: {e}"),
        }
    }
}

/// A schedule showing `page` from now on until 2099.
fn always(page: char) -> Schedule {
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
        page.to_string(),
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
        let cases: &[(&[u8], bool, char)] = &[
            (&[], false, 'B'),
            (&[IN_ARMED], false, 'A'),
            (&[IN_ALARM], false, 'C'),
            (&[IN_ARMED, IN_ALARM], false, 'C'),
            (&[IN_ALARM, IN_ACCEPTED], false, 'D'),
            (&[IN_ARMED, IN_ACCEPTED], false, 'D'),
            (&[IN_DOORBELL], false, 'E'),
            (&[IN_ARMED, IN_DOORBELL], false, 'A'),
            (&[IN_GATE], true, 'F'),
            (&[IN_GATE], false, 'B'),
            (&[IN_GATE, IN_DOORBELL], true, 'F'),
            (&[IN_GATE, IN_DOORBELL], false, 'E'),
            (&[IN_ARMED, IN_GATE], true, 'A'),
            (&[IN_ALARM, IN_GATE, IN_DOORBELL], true, 'C'),
        ];
        for &(on, hall, want) in cases {
            assert_eq!(page(inputs(on), hall), want, "inputs {on:?}, hall {hall}");
        }
    }
}
