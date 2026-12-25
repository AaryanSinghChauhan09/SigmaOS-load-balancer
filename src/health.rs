//! Active health probing of pool backends.

use crate::pool::{tcp_probe, HealthPolicy, Pool, ProbeResult};
use std::net::SocketAddr;
use std::time::Instant;

/// Probe every backend once and record results under `policy`.
/// `probe` maps an address to reachability (the closure owns its own
/// timeout). Returns per-backend results in pool order.
pub fn probe_all(
    pool: &mut Pool,
    probe: &dyn Fn(SocketAddr) -> bool,
    policy: HealthPolicy,
) -> Vec<ProbeResult> {
    let mut out = Vec::with_capacity(pool.backends.len());
    for i in 0..pool.backends.len() {
        let addr = pool.backends[i].addr;
        let id = pool.backends[i].id.clone();
        let at = Instant::now();
        let ok = probe(addr);
        let rtt = at.elapsed();
        pool.record_probe(&id, ok, policy);
        out.push(ProbeResult { id, ok, rtt, at });
    }
    out
}

/// Convenience: probe all backends with real TCP connects.
pub fn probe_all_tcp(
    pool: &mut Pool,
    connect_timeout: std::time::Duration,
    policy: HealthPolicy,
) -> Vec<ProbeResult> {
    probe_all(pool, &|a| tcp_probe(a, connect_timeout), policy)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pool::Backend;

    #[test]
    fn probe_marks_health() {
        let mut p = Pool::default();
        p.add(Backend::new("up", "127.0.0.1:1".parse().unwrap(), 1))
            .unwrap();
        p.add(Backend::new("down", "127.0.0.1:2".parse().unwrap(), 1))
            .unwrap();
        let pol = HealthPolicy {
            fail_threshold: 1,
            recover_threshold: 1,
        };
        let results = probe_all(&mut p, &|a| a.port() == 1, pol);
        assert_eq!(results.len(), 2);
        assert!(results[0].ok);
        assert!(!results[1].ok);
        assert_eq!(p.backends[0].health, crate::pool::Health::Healthy);
        assert_eq!(p.backends[1].health, crate::pool::Health::Unhealthy);
    }
}
