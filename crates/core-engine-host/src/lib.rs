//! Engine-host ownership and authenticated local worker control.
#![forbid(unsafe_code)]

pub mod bootstrap;
pub mod ownership;
pub mod runner;
pub mod worker_protocol;

pub use runner::run_main;
pub use worker_protocol::{WorkerCommand, WorkerReady, WorkerReply, send_worker_command};
