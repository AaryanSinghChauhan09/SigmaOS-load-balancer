#![forbid(unsafe_code)]

//! sigmaos-load-balancer — backend pool CLI.
//!
//!   add ID ADDR [--weight N]          add backend (ADDR = ip:port)
//!   remove ID                         remove backend
//!   list [--json]                     show pool + health
//!   pick --algo rr|wrr|lc [--n N]     simulate picks
//!   health [--timeout-ms N]           TCP-probe all backends
//!   conn ID open|close                adjust active-connection counters
//!
//! State persists to --state PATH (default XDG state dir).

use sigmaos_load_balancer_lib::lb::{Algorithm, Balancer};
use sigmaos_load_balancer_lib::pool::{Backend, HealthPolicy, Pool};
use sigmaos_load_balancer_lib::store::{default_state_path, load, save};
use std::env;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

const USAGE: &str = "\
sigmaos-load-balancer — backend pool with health checks

USAGE:
    sigmaos-load-balancer <command> [--state PATH] [--json]

COMMANDS:
    add ID ADDR [--weight N]
    remove ID
    list
    pick --algo rr|wrr|lc [--n N]
    health [--timeout-ms N]
    conn ID open|close

ADDR is ip:port (e.g. 10.0.0.1:8080). Default state:
$XDG_STATE_HOME/sigmaos-load-balancer/pool.json";

fn main() -> ExitCode {
    let argv: Vec<String> = env::args().skip(1).collect();
    let cmd = argv.first().map(String::as_str).unwrap_or("");
    let args = &argv[1.min(argv.len())..];
    match cmd {
        "add" => cmd_add(args),
        "remove" => cmd_remove(args),
        "list" => cmd_list(args),
        "pick" => cmd_pick(args),
        "health" => cmd_health(args),
        "conn" => cmd_conn(args),
        "-h" | "--help" | "help" | "" => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        other => {
            eprintln!("unknown command: {other}\n\n{USAGE}");
            ExitCode::from(2)
        }
    }
}

// ---------- arg helpers ----------

fn opt(args: &[String], key: &str) -> Option<String> {
    args.windows(2).find(|w| w[0] == key).map(|w| w[1].clone())
}

fn has(args: &[String], key: &str) -> bool {
    args.iter().any(|a| a == key)
}

const VALUE_FLAGS: &[&str] = &["--state", "--weight", "--algo", "--n", "--timeout-ms"];

fn positional(args: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a.starts_with("--") {
            if VALUE_FLAGS.contains(&a.as_str()) {
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        out.push(a.clone());
        i += 1;
    }
    out
}

fn state_path(args: &[String]) -> PathBuf {
    opt(args, "--state")
        .map(PathBuf::from)
        .unwrap_or_else(default_state_path)
}

fn load_pool(args: &[String]) -> Result<Pool, String> {
    load(&state_path(args)).map_err(|e| e.to_string())
}

fn save_pool(args: &[String], p: &Pool) -> Result<(), String> {
    save(&state_path(args), p).map_err(|e| e.to_string())
}

fn fail(msg: &str) -> ExitCode {
    eprintln!("error: {msg}");
    ExitCode::from(2)
}

fn policy() -> HealthPolicy {
    HealthPolicy::default()
}

// ---------- commands ----------

fn cmd_add(args: &[String]) -> ExitCode {
    let pos = positional(args);
    if pos.len() != 2 {
        return fail("usage: add ID ADDR [--weight N]");
    }
    let addr: SocketAddr = match pos[1].parse() {
        Ok(a) => a,
        Err(_) => return fail(&format!("bad ADDR: {}", pos[1])),
    };
    let weight = opt(args, "--weight")
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or(1);
    let mut pool = match load_pool(args) {
        Ok(p) => p,
        Err(e) => return fail(&e),
    };
    let b = Backend::new(&pos[0], addr, weight);
    if let Err(e) = pool.add(b) {
        return fail(&e.to_string());
    }
    if let Err(e) = save_pool(args, &pool) {
        return fail(&e);
    }
    println!("added {} → {} (weight {})", pos[0], addr, weight);
    ExitCode::SUCCESS
}

fn cmd_remove(args: &[String]) -> ExitCode {
    let pos = positional(args);
    if pos.len() != 1 {
        return fail("usage: remove ID");
    }
    let mut pool = match load_pool(args) {
        Ok(p) => p,
        Err(e) => return fail(&e),
    };
    match pool.remove(&pos[0]) {
        Ok(b) => {
            let _ = save_pool(args, &pool);
            println!("removed {} ({})", b.id, b.addr);
            ExitCode::SUCCESS
        }
        Err(e) => fail(&e.to_string()),
    }
}

fn cmd_list(args: &[String]) -> ExitCode {
    let pool = match load_pool(args) {
        Ok(p) => p,
        Err(e) => return fail(&e),
    };
    if has(args, "--json") {
        match serde_json::to_string_pretty(&pool) {
            Ok(j) => println!("{j}"),
            Err(e) => return fail(&e.to_string()),
        }
        return ExitCode::SUCCESS;
    }
    if pool.backends.is_empty() {
        println!("pool is empty (add backends with 'add ID ADDR')");
        return ExitCode::SUCCESS;
    }
    println!(
        "{:<16} {:<22} {:<8} {:<10} {:>6} {:>6}",
        "ID", "ADDR", "WEIGHT", "HEALTH", "ACTIVE", "FAILS"
    );
    for b in &pool.backends {
        println!(
            "{:<16} {:<22} {:<8} {:<10?} {:>6} {:>6}",
            b.id, b.addr, b.weight, b.health, b.active, b.failures
        );
    }
    ExitCode::SUCCESS
}

fn cmd_pick(args: &[String]) -> ExitCode {
    let s = opt(args, "--algo").unwrap_or_else(|| "rr".to_string());
    let algo = match Algorithm::parse(&s) {
        Some(a) => a,
        None => return fail(&format!("unknown --algo: {s}")),
    };
    let n: usize = opt(args, "--n").and_then(|v| v.parse().ok()).unwrap_or(10);
    let pool = match load_pool(args) {
        Ok(p) => p,
        Err(e) => return fail(&e),
    };
    let mut bal = Balancer::new(algo);
    if has(args, "--json") {
        let mut ids = Vec::new();
        for _ in 0..n {
            match bal.pick_id(&pool) {
                Ok(id) => ids.push(id),
                Err(e) => return fail(&e.to_string()),
            }
        }
        println!("{}", serde_json::json!({"algo": algo.name(), "picks": ids}));
        return ExitCode::SUCCESS;
    }
    for _ in 0..n {
        match bal.pick_id(&pool) {
            Ok(id) => println!("{id}"),
            Err(e) => return fail(&e.to_string()),
        }
    }
    ExitCode::SUCCESS
}

fn cmd_health(args: &[String]) -> ExitCode {
    let timeout_ms: u64 = opt(args, "--timeout-ms")
        .and_then(|v| v.parse().ok())
        .unwrap_or(500);
    let timeout = Duration::from_millis(timeout_ms);
    let mut pool = match load_pool(args) {
        Ok(p) => p,
        Err(e) => return fail(&e),
    };
    if pool.backends.is_empty() {
        println!("pool is empty — nothing to probe");
        return ExitCode::SUCCESS;
    }
    let results = sigmaos_load_balancer_lib::health::probe_all_tcp(&mut pool, timeout, policy());
    let _ = save_pool(args, &pool);
    if has(args, "--json") {
        let arr: Vec<_> = results
            .iter()
            .map(|r| {
                serde_json::json!({
                    "id": r.id, "ok": r.ok,
                    "rtt_ms": r.rtt.as_secs_f64() * 1000.0,
                })
            })
            .collect();
        println!("{}", serde_json::json!({"results": arr}));
        return ExitCode::SUCCESS;
    }
    for r in &results {
        println!(
            "{:<16} {:<6} rtt={:.1}ms",
            r.id,
            if r.ok { "UP" } else { "DOWN" },
            r.rtt.as_secs_f64() * 1000.0
        );
    }
    ExitCode::SUCCESS
}

fn cmd_conn(args: &[String]) -> ExitCode {
    let pos = positional(args);
    if pos.len() != 2 || (pos[1] != "open" && pos[1] != "close") {
        return fail("usage: conn ID open|close");
    }
    let mut pool = match load_pool(args) {
        Ok(p) => p,
        Err(e) => return fail(&e),
    };
    if pool.get_mut(&pos[0]).is_none() {
        return fail(&format!("unknown backend: {}", pos[0]));
    }
    if pos[1] == "open" {
        pool.conn_open(&pos[0]);
    } else {
        pool.conn_close(&pos[0]);
    }
    if let Err(e) = save_pool(args, &pool) {
        return fail(&e);
    }
    println!(
        "{} {} → active={}",
        pos[0],
        pos[1],
        pool.backends
            .iter()
            .find(|b| b.id == pos[0])
            .map(|b| b.active)
            .unwrap_or(0)
    );
    ExitCode::SUCCESS
}
