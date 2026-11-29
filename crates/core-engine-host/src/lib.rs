//! Engine-host ownership and authenticated local worker control.

pub mod ownership;
pub mod worker_protocol;

pub use worker_protocol::{WorkerCommand, WorkerReady, WorkerReply, send_worker_command};
