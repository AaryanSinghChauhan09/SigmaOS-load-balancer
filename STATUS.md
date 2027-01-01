# SigmaOS-load-balancer — Status

> **Last Inspected:** 2026-12-25 | **Component ID:** `sigmaos-load-balancer` | **License:** `GPL-3.0-or-later`

## 1. Current Working Status

- **Description:** Backend pool with health checks and selection algorithms (round-robin, smooth WRR, least-connections)
- **Working State**: Working — CLI verified end-to-end
- **Declared Maturity**: Beta
- **Test Evidence**: 12 tests green (pool add/remove/dup, health fail/recover thresholds, conn accounting saturating at 0, RR cycling + unhealthy-skip, smooth-WRR 5:1:1 distribution exact over 70 picks, least-conn tie-break, empty-pool error, algo parse, atomic store roundtrip + missing-file); e2e: `add`×2 → `pick --algo wrr` shows correct 3:1 weighting → `health` TCP-probes real sockets → `conn open` mutates counters → `list --json` round-trips persisted state.
- **Next Milestone**: HTTP/command health checks, consistent-hash algorithm, session-stickiness keys, metrics export
- **CI Workflows**: scaffold workflows present; candidate for `cargo test` matrix
- **Git State**: Local commit; GitHub repo creation pending (rate limit)

## 2. What's implemented

`pool` (Backend/Pool model, Health state machine with fail/recover thresholds, conn accounting, atomic JSON store) · `lb` (RoundRobin, smooth WeightedRoundRobin, LeastConnections behind `Balancer` with pick/pick_id) · `health` (`probe_all`/`probe_all_tcp` with injectable probe fns, real `TcpStream::connect_timeout` liveness) · CLI `add`/`remove`/`list`/`pick`/`health`/`conn` with `--state`/`--json`.

## 3. Architecture

Four modules behind one lib; pool state is plain serde JSON (no unsafe, no I/O in algorithms); health probing takes `&dyn Fn(SocketAddr)->bool` so tests inject fake probes while production uses real TCP connects.

## 4. Honest limits & scope split

Control plane only — no TLS termination, proxying, or listeners; data path must call `pick`/`conn_open`/`conn_close`. Health checks are TCP-connect liveness (no HTTP/command checks yet). WRR state is per-`Balancer`-instance. Distinct from published `SigmaOS-network-config`/netplan (interface config) — this owns upstream server pools.

<!-- sigmaos-whats-next:begin -->

## What's next

- **Declared maturity:** `Beta`
- **Next milestone:** HTTP/command health checks, consistent-hash algorithm, session stickiness, metrics export
- **Test evidence:** 12 tests green incl. exact 5:1:1 smooth-WRR distribution, health fail/recover hysteresis, atomic JSON persistence roundtrip; CLI e2e verified (add/pick/health/conn/list --json)
- Declared next milestone: HTTP/command health checks, consistent-hash algorithm, session stickiness, metrics export
- Harden edge cases, extend differential tests against the reference behavior, and wire the component into the ISO image / dependent suites.
- Agent entry points: `AGENTS.md` (rules), `STATUS.md` (current state + fleet connections), `COMPONENT.toml` (contract), `wiki/` (full docs).

<!-- sigmaos-whats-next:end -->
