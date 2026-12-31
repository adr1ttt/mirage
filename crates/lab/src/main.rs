//! Measures what each kind of netcode does to a match on good and bad networks.

mod cost;
mod matches;
mod report;

use std::process::ExitCode;

use lab::{lockstep_delay, Mode, Net};
use matches::{play_all, Job, Totals};
use mirage::Predictor;
use report::{Table, Value};

const NETWORKS: [(&str, Net); 6] = [
    ("LAN", net(2.0, 0.0, 0.0, 0.0)),
    ("Fibre", net(20.0, 2.0, 0.0, 0.0)),
    ("Home Wi-Fi", net(45.0, 8.0, 0.01, 0.0)),
    ("Mobile 4G", net(90.0, 20.0, 0.03, 0.6)),
    ("Across the world", net(200.0, 15.0, 0.01, 0.0)),
    ("Terrible", net(250.0, 50.0, 0.12, 0.6)),
];

const fn net(ping_ms: f64, jitter_ms: f64, loss: f64, burst: f64) -> Net {
    Net {
        ping_ms,
        jitter_ms,
        loss,
        burst,
    }
}

const USAGE: &str = "usage: mirage-lab [--seeds N] [--seconds N] [--json PATH] [--quick]";

struct Options {
    seeds: u64,
    seconds: u64,
    json: Option<String>,
    quick: bool,
}

fn parse(args: &[String]) -> Result<Options, String> {
    let quick = args.iter().any(|arg| arg == "--quick");
    let (seeds, seconds) = if quick { (4, 20) } else { (40, 120) };
    let mut options = Options {
        seeds,
        seconds,
        json: None,
        quick,
    };
    let mut args = args.iter();
    while let Some(flag) = args.next() {
        if flag == "--quick" {
            continue;
        }
        if !["--seeds", "--seconds", "--json"].contains(&flag.as_str()) {
            return Err(format!("unknown option {flag}"));
        }
        let value = args.next().ok_or(format!("{flag} needs a value"))?;
        if flag == "--json" {
            options.json = Some(value.clone());
            continue;
        }
        let number = value.parse().ok().filter(|n| *n > 0);
        let number = number.ok_or(format!("{flag} needs a whole number above zero"))?;
        if flag == "--seeds" {
            options.seeds = number;
        } else {
            options.seconds = number;
        }
    }
    Ok(options)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let options = match parse(&args) {
        Ok(options) => options,
        Err(problem) => {
            eprintln!("{problem}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let Options { seeds, seconds, .. } = options;

    // Timed first, before the match threads warm up the processor.
    let cost = cost::measure(options.quick);

    let mut jobs = Vec::new();
    for (_, net) in NETWORKS {
        for (mode, predictor) in [
            (Mode::Lockstep, Predictor::RepeatLast),
            (Mode::Rollback, Predictor::RepeatLast),
            (Mode::Rollback, Predictor::Habit),
        ] {
            jobs.push(Job {
                mode,
                predictor,
                net,
            });
        }
    }
    let totals = play_all(&jobs, seeds, seconds);
    let tables = [
        network_table(&totals),
        predictor_table(&totals),
        cost_table(&cost),
    ];

    println!(
        "Each row is {seeds} matches of {seconds} virtual seconds. Both players are bots, so the\n\
         predictor numbers say how well it guesses these bots, not people. Everything is\n\
         measured on player 0's side.\n"
    );
    println!("## Networks\n\nRollback here uses the default RepeatLast predictor.\n");
    println!("{}", tables[0].markdown());
    println!(
        "## Predictors\n\nJumps are how far a rollback moved things on screen, in field units (the rink is\n\
         {} x {}), averaged over all rollbacks.\n",
        puck::W,
        puck::H
    );
    println!("{}", tables[1].markdown());
    println!("## Cost\n\nMedians on one core. A frame lasts 16,667 µs.\n");
    println!("{}", tables[2].markdown());

    if let Some(path) = &options.json {
        let settings = [("seeds", seeds), ("seconds_per_match", seconds)];
        if let Err(error) = std::fs::write(path, report::json(&settings, &tables)) {
            eprintln!("could not write {path}: {error}");
            return ExitCode::FAILURE;
        }
        println!("Saved to {path}");
    }

    // A desync is a bug in the engine or the game, so let scripts notice.
    if totals.iter().any(|t| t.desyncs > 0) {
        eprintln!("Some matches desynced");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn text(s: &str) -> Value {
    Value::Text(s.into())
}

fn network_table(totals: &[Totals]) -> Table {
    let mut rows = Vec::new();
    for ((name, net), group) in NETWORKS.iter().zip(totals.chunks(3)) {
        for (mode, t) in [("lockstep", &group[0]), ("rollback", &group[1])] {
            let delay = match mode {
                "lockstep" => lockstep_delay(*net),
                _ => mirage::Config::rollback().input_delay,
            };
            rows.push(vec![
                text(name),
                text(mode),
                Value::Number(delay.into(), 0),
                Value::Number(t.lag_ms(), 1),
                Value::Number(t.fps(), 1),
                Value::Number(t.stall_percent(), 2),
                Value::Number(t.rollbacks_per_second(), 2),
                Value::Number(t.mean_depth(), 1),
                Value::Number(t.max_depth(), 0),
                Value::Number(t.bytes_per_second(), 0),
                Value::Number(t.desyncs.into(), 0),
            ]);
        }
    }
    Table {
        key: "networks",
        columns: vec![
            ("Network", "network"),
            ("Netcode", "netcode"),
            ("Delay (frames)", "input_delay_frames"),
            ("Input lag (ms)", "input_lag_ms"),
            ("FPS", "fps"),
            ("Stalled (%)", "stall_percent"),
            ("Rollbacks/s", "rollbacks_per_second"),
            ("Mean depth", "mean_rollback_depth"),
            ("Max depth", "max_rollback_depth"),
            ("Bytes/s", "bytes_per_second"),
            ("Desyncs", "desyncs"),
        ],
        rows,
    }
}

fn predictor_table(totals: &[Totals]) -> Table {
    let mut rows = Vec::new();
    for ((name, _), group) in NETWORKS.iter().zip(totals.chunks(3)) {
        for (predictor, t) in [("RepeatLast", &group[1]), ("Habit", &group[2])] {
            rows.push(vec![
                text(name),
                text(predictor),
                Value::Number(t.mispredicted_percent(), 2),
                Value::Number(t.rollbacks_per_second(), 2),
                Value::Number(t.opponent_jump(), 2),
                Value::Number(t.puck_jump(), 2),
                Value::Number(t.jump_per_second(), 1),
            ]);
        }
    }
    Table {
        key: "predictors",
        columns: vec![
            ("Network", "network"),
            ("Predictor", "predictor"),
            ("Wrong guesses (%)", "mispredicted_percent"),
            ("Rollbacks/s", "rollbacks_per_second"),
            ("Opponent jump", "mean_opponent_jump"),
            ("Puck jump", "mean_puck_jump"),
            ("Total jump/s", "total_jump_per_second"),
        ],
        rows,
    }
}

fn cost_table(cost: &cost::Cost) -> Table {
    let rewind = format!("Rewind and replay {} frames", cost.rewind_depth);
    let row = |what: &str, us| vec![text(what), Value::Number(us, 3)];
    Table {
        key: "cost",
        columns: vec![("What", "what"), ("Time (µs)", "microseconds")],
        rows: vec![
            row("Puck::advance, one frame", cost.advance_ns / 1000.0),
            row("Session step, nothing to fix", cost.plain_tick_us),
            row(&rewind, cost.rewind_us),
        ],
    }
}
