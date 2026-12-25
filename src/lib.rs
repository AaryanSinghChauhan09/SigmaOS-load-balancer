//! SigmaOS-load-balancer — backend pool with health checks.
//!
//! - [`pool`]: `Backend`/`Pool` model, health state machine
//!   (fail/recover thresholds), connection accounting, atomic JSON
//!   persistence via [`store`].
//! - [`lb`]: selection algorithms — round-robin, smooth weighted
//!   round-robin (nginx-style), least-connections.
//! - [`health`]: active probing (`TcpStream::connect_timeout` liveness)
//!   with injectable probe functions for tests.
//!
//! The balancer is a library + CLI; it does not terminate TLS or proxy
//! bytes itself — callers use `pick`/`conn_open`/`conn_close` around
//! their own forwarding.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod health;
pub mod lb;
pub mod pool;
pub mod store;

pub use health::{probe_all, probe_all_tcp};
pub use lb::{Algorithm, Balancer};
pub use pool::{tcp_probe, Backend, Health, HealthPolicy, Pool, PoolError, ProbeResult};
pub use store::{default_state_path, load, save, StoreError};
