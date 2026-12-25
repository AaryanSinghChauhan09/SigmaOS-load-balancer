//! Backend pool model.

use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
use std::time::{Duration, Instant};

/// Health state of a backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Health {
    /// Passing health checks.
    Healthy,
    /// Failing health checks.
    Unhealthy,
    /// Not yet probed.
    Unknown,
}

/// A backend server in the pool.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Backend {
    /// Unique id (index or name).
    pub id: String,
    /// Address the balancer connects to.
    pub addr: SocketAddr,
    /// Relative weight for weighted algorithms (>= 1).
    pub weight: u32,
    /// Current health state.
    pub health: Health,
    /// Consecutive probe failures.
    pub failures: u32,
    /// Consecutive probe successes.
    pub successes: u32,
    /// Currently active connections (for least-conn).
    #[serde(default)]
    pub active: u32,
}

impl Backend {
    /// Create a backend; starts `Unknown` until first probe.
    pub fn new(id: impl Into<String>, addr: SocketAddr, weight: u32) -> Self {
        Self {
            id: id.into(),
            addr,
            weight: weight.max(1),
            health: Health::Unknown,
            failures: 0,
            successes: 0,
            active: 0,
        }
    }

    /// Whether the backend can receive traffic.
    pub fn available(&self) -> bool {
        self.health != Health::Unhealthy
    }
}

/// Errors operating on the pool.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PoolError {
    /// No such backend id.
    #[error("unknown backend: {0}")]
    Unknown(String),
    /// Duplicate backend id.
    #[error("duplicate backend id: {0}")]
    Duplicate(String),
    /// Pool is empty or all backends unhealthy.
    #[error("no available backends")]
    Empty,
}

/// A pool of backends.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Pool {
    /// Backends, in insertion order.
    pub backends: Vec<Backend>,
}

/// Health-probe outcome bookkeeping parameters.
#[derive(Debug, Clone, Copy)]
pub struct HealthPolicy {
    /// Failures before marking unhealthy.
    pub fail_threshold: u32,
    /// Successes before recovering to healthy.
    pub recover_threshold: u32,
}

impl Default for HealthPolicy {
    fn default() -> Self {
        Self {
            fail_threshold: 3,
            recover_threshold: 2,
        }
    }
}

impl Pool {
    /// Add a backend.
    pub fn add(&mut self, b: Backend) -> Result<(), PoolError> {
        if self.backends.iter().any(|x| x.id == b.id) {
            return Err(PoolError::Duplicate(b.id));
        }
        self.backends.push(b);
        Ok(())
    }

    /// Remove a backend by id.
    pub fn remove(&mut self, id: &str) -> Result<Backend, PoolError> {
        let i = self
            .backends
            .iter()
            .position(|b| b.id == id)
            .ok_or_else(|| PoolError::Unknown(id.to_string()))?;
        Ok(self.backends.remove(i))
    }

    /// Mutable access by id.
    pub fn get_mut(&mut self, id: &str) -> Option<&mut Backend> {
        self.backends.iter_mut().find(|b| b.id == id)
    }

    /// Record a probe result for `id` under `policy`.
    pub fn record_probe(&mut self, id: &str, ok: bool, policy: HealthPolicy) {
        if let Some(b) = self.get_mut(id) {
            if ok {
                b.failures = 0;
                b.successes += 1;
                if b.successes >= policy.recover_threshold || b.health == Health::Unknown {
                    b.health = Health::Healthy;
                }
            } else {
                b.successes = 0;
                b.failures += 1;
                if b.failures >= policy.fail_threshold {
                    b.health = Health::Unhealthy;
                }
            }
        }
    }

    /// Mark a backend down immediately (e.g. connect error observed by
    /// the data path rather than the prober).
    pub fn mark_failed(&mut self, id: &str, policy: HealthPolicy) {
        self.record_probe(id, false, policy);
    }

    /// Indices of backends eligible for traffic.
    pub fn available_indices(&self) -> Vec<usize> {
        self.backends
            .iter()
            .enumerate()
            .filter(|(_, b)| b.available())
            .map(|(i, _)| i)
            .collect()
    }

    /// Begin tracking a connection on `id`.
    pub fn conn_open(&mut self, id: &str) {
        if let Some(b) = self.get_mut(id) {
            b.active += 1;
        }
    }

    /// End tracking a connection on `id`.
    pub fn conn_close(&mut self, id: &str) {
        if let Some(b) = self.get_mut(id) {
            b.active = b.active.saturating_sub(1);
        }
    }
}

/// Probe a backend address once. Default implementation does a real
/// TCP connect with a timeout — honest liveness for TCP services.
pub fn tcp_probe(addr: SocketAddr, timeout: Duration) -> bool {
    std::net::TcpStream::connect_timeout(&addr, timeout).is_ok()
}

/// Probe result record for reporting.
#[derive(Debug, Clone)]
pub struct ProbeResult {
    /// Backend id.
    pub id: String,
    /// Whether the probe succeeded.
    pub ok: bool,
    /// Round-trip time of the probe.
    pub rtt: Duration,
    /// When the probe ran.
    pub at: Instant,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(id: &str) -> Backend {
        Backend::new(id, "127.0.0.1:8080".parse().unwrap(), 1)
    }

    #[test]
    fn add_remove() {
        let mut p = Pool::default();
        p.add(b("a")).unwrap();
        assert!(matches!(p.add(b("a")), Err(PoolError::Duplicate(_))));
        assert!(p.remove("zz").is_err());
        assert_eq!(p.remove("a").unwrap().id, "a");
    }

    #[test]
    fn health_thresholds() {
        let pol = HealthPolicy {
            fail_threshold: 2,
            recover_threshold: 2,
        };
        let mut p = Pool::default();
        p.add(b("a")).unwrap();
        p.record_probe("a", true, pol); // unknown→healthy (success>=1? recover=2)
                                        // successes=1 < recover_threshold=2 but health was Unknown → set healthy
        assert_eq!(p.backends[0].health, Health::Healthy);
        p.record_probe("a", false, pol);
        assert_eq!(p.backends[0].health, Health::Healthy); // 1 fail < 2
        p.record_probe("a", false, pol);
        assert_eq!(p.backends[0].health, Health::Unhealthy);
        assert!(!p.backends[0].available());
        p.record_probe("a", true, pol);
        assert_eq!(p.backends[0].health, Health::Unhealthy); // needs 2
        p.record_probe("a", true, pol);
        assert_eq!(p.backends[0].health, Health::Healthy);
    }

    #[test]
    fn conn_tracking() {
        let mut p = Pool::default();
        p.add(b("a")).unwrap();
        p.conn_open("a");
        p.conn_open("a");
        assert_eq!(p.backends[0].active, 2);
        p.conn_close("a");
        assert_eq!(p.backends[0].active, 1);
        p.conn_close("a");
        p.conn_close("a"); // saturates at 0
        assert_eq!(p.backends[0].active, 0);
    }
}
