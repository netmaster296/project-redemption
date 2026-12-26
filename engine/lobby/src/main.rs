//! `redemption-lobby`: standalone public master lobby directory server for Project Redemption co-op.
//!
//! Usage:
//!   redemption-lobby [--bind 0.0.0.0:5123] [--ttl 45] [--max-lobbies 500] [--max-per-ip 4]

use std::time::Duration;
use tsl_lobby::{Config, LobbyServer};

fn main() {
    let mut bind = String::from("0.0.0.0:5123");
    let mut cfg = Config::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                println!("redemption-lobby: Project Redemption co-op public master lobby directory");
                println!("  --bind ADDR          listen address (default: 0.0.0.0:5123)");
                println!("  --ttl SECS           lobby expiry without heartbeat (default: 45)");
                println!("  --max-lobbies N      maximum active lobbies (default: 500)");
                println!("  --max-per-ip N          maximum lobbies per host IP (default: 4)");
                println!("  --trust-proxy-headers   trust X-Forwarded-For / CF-Connecting-IP (off by default)");
                println!("  --no-proxy-headers      ignore X-Forwarded-For / CF-Connecting-IP (default)");
                return;
            }
            "--bind" => {
                if let Some(v) = args.next() {
                    bind = v;
                }
            }
            "--ttl" => {
                if let Some(v) = args.next().and_then(|s| s.parse::<u64>().ok()) {
                    cfg.ttl = Duration::from_secs(v.max(5));
                }
            }
            "--max-lobbies" => {
                if let Some(v) = args.next().and_then(|s| s.parse::<usize>().ok()) {
                    cfg.max_lobbies = v.max(1);
                }
            }
            "--max-per-ip" => {
                if let Some(v) = args.next().and_then(|s| s.parse::<usize>().ok()) {
                    cfg.max_per_ip = v.max(1);
                }
            }
            "--trust-proxy-headers" => cfg.trust_proxy_headers = true,
            "--no-proxy-headers" => cfg.trust_proxy_headers = false,
            other => eprintln!("redemption-lobby: ignoring unknown flag {other}"),
        }
    }

    let server = match LobbyServer::bind(&bind, cfg.clone()) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("redemption-lobby: failed to bind {bind}: {e}");
            std::process::exit(1);
        }
    };
    let actual = server.local_addr().map(|a| a.to_string()).unwrap_or(bind);
    println!("redemption-lobby: listening on http://{actual} (ttl {}s, max {} lobbies, {} per IP)", cfg.ttl.as_secs(), cfg.max_lobbies, cfg.max_per_ip);
    if let Err(e) = server.serve_forever() {
        eprintln!("redemption-lobby: server error: {e}");
        std::process::exit(1);
    }
}
