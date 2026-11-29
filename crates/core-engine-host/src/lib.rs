//! Engine-host ownership and authenticated local worker control.
#![forbid(unsafe_code)]

pub mod bootstrap;
pub mod ownership;
pub mod worker_protocol;

pub use worker_protocol::{WorkerCommand, WorkerReady, WorkerReply, send_worker_command};
