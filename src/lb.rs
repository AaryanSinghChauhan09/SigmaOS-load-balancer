//! Backend selection algorithms.

use crate::pool::{Pool, PoolError};

/// Load-balancing algorithm.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Algorithm {
    /// Round-robin over available backends.
    #[default]
    RoundRobin,
    /// Weighted round-robin (smooth WRR, nginx-style).
    WeightedRoundRobin,
    /// Least active connections.
    LeastConnections,
}

impl Algorithm {
    /// Parse an algorithm name.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "rr" | "roundrobin" | "round-robin" => Some(Self::RoundRobin),
            "wrr" | "weighted" | "weighted-round-robin" => Some(Self::WeightedRoundRobin),
            "lc" | "leastconn" | "least-connections" => Some(Self::LeastConnections),
            _ => None,
        }
    }

    /// Canonical name.
    pub fn name(self) -> &'static str {
        match self {
            Self::RoundRobin => "round-robin",
            Self::WeightedRoundRobin => "weighted-round-robin",
            Self::LeastConnections => "least-connections",
        }
    }
}

/// Stateful balancer — holds algorithm state (cursors, smooth-WRR
/// current weights) across picks.
#[derive(Debug, Default)]
pub struct Balancer {
    /// Selected algorithm.
    pub algo: Algorithm,
    /// RR cursor.
    rr_cursor: usize,
    /// Smooth WRR current weights, parallel to pool order.
    wrr_current: Vec<i64>,
}

impl Balancer {
    /// Create a balancer for `algo`.
    pub fn new(algo: Algorithm) -> Self {
        Self {
            algo,
            ..Default::default()
        }
    }

    /// Pick a backend index from `pool`. Returns `PoolError::Empty`
    /// when nothing is available.
    pub fn pick(&mut self, pool: &Pool) -> Result<usize, PoolError> {
        let avail = pool.available_indices();
        if avail.is_empty() {
            return Err(PoolError::Empty);
        }
        match self.algo {
            Algorithm::RoundRobin => {
                let i = avail[self.rr_cursor % avail.len()];
                self.rr_cursor = self.rr_cursor.wrapping_add(1);
                Ok(i)
            }
            Algorithm::WeightedRoundRobin => {
                self.wrr_sync(pool);
                // Smooth WRR: add weights, pick max current, subtract total.
                let total_w: i64 = avail.iter().map(|&i| pool.backends[i].weight as i64).sum();
                let mut best: Option<usize> = None;
                let mut best_cur = i64::MIN;
                for &i in &avail {
                    self.wrr_current[i] += pool.backends[i].weight as i64;
                    if self.wrr_current[i] > best_cur {
                        best_cur = self.wrr_current[i];
                        best = Some(i);
                    }
                }
                let i = best.unwrap();
                self.wrr_current[i] -= total_w;
                Ok(i)
            }
            Algorithm::LeastConnections => {
                // Lowest active connections; ties keep the earliest
                // (lowest-index) backend since `avail` is sorted.
                let mut best = avail[0];
                for &i in &avail[1..] {
                    if pool.backends[i].active < pool.backends[best].active {
                        best = i;
                    }
                }
                Ok(best)
            }
        }
    }

    /// Convenience: pick and return the backend id.
    pub fn pick_id(&mut self, pool: &Pool) -> Result<String, PoolError> {
        Ok(pool.backends[self.pick(pool)?].id.clone())
    }

    fn wrr_sync(&mut self, pool: &Pool) {
        if self.wrr_current.len() < pool.backends.len() {
            self.wrr_current.resize(pool.backends.len(), 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pool::Backend;
    use std::net::SocketAddr;

    fn pool_with(ids: &[&str]) -> Pool {
        let mut p = Pool::default();
        for (i, id) in ids.iter().enumerate() {
            p.add(Backend::new(
                *id,
                format!("10.0.0.{}:{}", i + 1, 80)
                    .parse::<SocketAddr>()
                    .unwrap(),
                1,
            ))
            .unwrap();
            p.record_probe(id, true, crate::pool::HealthPolicy::default());
        }
        p
    }

    #[test]
    fn round_robin_cycles() {
        let p = pool_with(&["a", "b", "c"]);
        let mut b = Balancer::new(Algorithm::RoundRobin);
        let seq: Vec<_> = (0..6).map(|_| b.pick_id(&p).unwrap()).collect();
        assert_eq!(seq, vec!["a", "b", "c", "a", "b", "c"]);
    }

    #[test]
    fn rr_skips_unhealthy() {
        let mut p = pool_with(&["a", "b", "c"]);
        p.record_probe(
            "b",
            false,
            crate::pool::HealthPolicy {
                fail_threshold: 1,
                recover_threshold: 1,
            },
        );
        p.record_probe(
            "b",
            false,
            crate::pool::HealthPolicy {
                fail_threshold: 1,
                recover_threshold: 1,
            },
        );
        let mut b = Balancer::new(Algorithm::RoundRobin);
        let seq: Vec<_> = (0..4).map(|_| b.pick_id(&p).unwrap()).collect();
        assert_eq!(seq, vec!["a", "c", "a", "c"]);
    }

    #[test]
    fn wrr_distribution() {
        let mut p = Pool::default();
        for (id, w) in [("a", 5u32), ("b", 1), ("c", 1)] {
            let mut be = Backend::new(id, "127.0.0.1:80".parse().unwrap(), w);
            be.health = crate::pool::Health::Healthy;
            p.add(be).unwrap();
        }
        let mut b = Balancer::new(Algorithm::WeightedRoundRobin);
        let mut counts = std::collections::HashMap::new();
        for _ in 0..70 {
            *counts.entry(b.pick_id(&p).unwrap()).or_insert(0) += 1;
        }
        assert_eq!(counts["a"], 50);
        assert_eq!(counts["b"], 10);
        assert_eq!(counts["c"], 10);
    }

    #[test]
    fn least_connections() {
        let mut p = pool_with(&["a", "b", "c"]);
        p.conn_open("a");
        p.conn_open("a");
        p.conn_open("b");
        let mut b = Balancer::new(Algorithm::LeastConnections);
        assert_eq!(b.pick_id(&p).unwrap(), "c"); // 0 active
        p.conn_close("a");
        // now a=1,b=1,c=0 → still c
        assert_eq!(b.pick_id(&p).unwrap(), "c");
        p.conn_open("c");
        // all have... c=1,a=1,b=1 → lowest index a
        assert_eq!(b.pick_id(&p).unwrap(), "a");
    }

    #[test]
    fn empty_pool_errors() {
        let p = Pool::default();
        let mut b = Balancer::new(Algorithm::RoundRobin);
        assert!(matches!(b.pick(&p), Err(PoolError::Empty)));
    }

    #[test]
    fn algo_parse() {
        assert_eq!(Algorithm::parse("rr"), Some(Algorithm::RoundRobin));
        assert_eq!(Algorithm::parse("lc"), Some(Algorithm::LeastConnections));
        assert_eq!(Algorithm::parse("nope"), None);
    }
}
