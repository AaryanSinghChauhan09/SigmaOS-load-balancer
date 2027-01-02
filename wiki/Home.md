# SigmaOS-load-balancer

Backend pool with health checks and selection algorithms (round-robin, smooth weighted round-robin, least-connections)

**Status:** Beta · stability `beta` · rust · GPL-3.0-or-later

## Component Contract

- **Provides:** `backend-pool`, `health-checks`, `load-balancing`
- **Depends on:** none declared
- **Test evidence:** `12 tests green incl. exact 5:1:1 smooth-WRR distribution, health fail/recover hysteresis, atomic JSON persistence roundtrip; CLI e2e verified (add/pick/health/conn/list --json)`
- **Next milestone:** HTTP/command health checks, consistent-hash algorithm, session stickiness, metrics export

## Modules

- `health`
- `lb`
- `pool`
- `store`

## Overview

Backend pool with health checks and multiple selection algorithms —
the SigmaOS control-plane half of load balancing (HAProxy/NGINX-style
upstream management, without terminating TLS or proxying bytes itself).

- **Category:** System Services
- **Engine:** load-balancer
- **Tier:** 2
- **Language:** Rust
- **Provides:** backend pool, health checking, traffic scheduling

## What it does

- **Pool model** — `Backend` entries (id, `SocketAddr`, weight, health
  state, failure/success counters, active-connection count).
- **Health checks** — active TCP-connect probing with pluggable probe
  functions; hysteresis via `fail_threshold`/`recover_threshold` so a
  flapping backend isn't bounced on a single failed probe.
- **Algorithms** — round-robin, smooth weighted round-robin (nginx
  `smooth_weight` style — no burst clumping), least-connections.
  Unhealthy backends are skipped; `PoolError::Empty` when nothing is
  available.
- **Persistence** — atomic JSON state under the XDG state dir;
  connection counters survive restarts.

## CLI

```sh
sigmaos-load-balancer add web1 10.0.0.1:8080 --weight 3
sigmaos-load-balancer add web2 10.0.0.2:8080
sigmaos-load-balancer health --timeout-ms 500   # probe all backends
sigmaos-load-balancer pick --algo wrr --n 10    # simulate picks
sigmaos-load-balancer conn web1 open            # data-path hook
sigmaos-load-balancer list --json
```

All commands accept `--state PATH` and mutating/reporting commands
accept `--json`.

## Library

```rust
use sigmaos_load_balancer_lib::{Backend, Balancer, Algorithm, Pool};

let mut pool = Pool::default();
pool.add(Backend::new("web1", addr, 2))?;
let mut bal = Balancer::new(Algorithm::WeightedRoundRobin);
let idx = bal.pick(&pool)?;   // index into pool.backends
pool.conn_open(&pool.backends[idx].id);
```

## Honest limits

- No TLS termination, no HTTP/TCP proxying, no L4/L7 listeners — this
  component owns pool state + selection; the data path calls
  `pick`/`conn_open`/`conn_close`.
- Health checks are TCP-connect liveness only (no HTTP `GET /health`,
  no custom check commands yet).
- Algorithms are in-memory per `Balancer` instance — for multi-process
  deployments run one balancer owner or persist picks.

## Build & Test

```sh
cargo build
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

Part of the [SigmaOS](https://github.com/AaryanSinghChauhan09/SigmaOS)
multi-repository component ecosystem.

## License

GPL-3.0-or-later — see [LICENSE](../LICENSE).

## See Also

- [SigmaOS](https://github.com/AaryanSinghChauhan09/SigmaOS) — fleet connector & registry
- [SigmaOS-meta](https://github.com/AaryanSinghChauhan09/SigmaOS-meta) — fleet status & agent guide
- [SigmaOS-ISO](https://github.com/AaryanSinghChauhan09/SigmaOS-ISO) — bootable images + installers

## Links

- [Repository](https://github.com/AaryanSinghChauhan09/SigmaOS-load-balancer)
- [README](../README.md) · [AGENTS](../AGENTS.md) · [COMPONENT.toml](../COMPONENT.toml)
- [SigmaOS Fleet Registry](https://github.com/AaryanSinghChauhan09/SigmaOS)
- [SigmaOS Documentation](https://github.com/AaryanSinghChauhan09/SigmaOS/wiki)
