#![forbid(unsafe_code)]

pub mod automation_broker;
pub mod cli;
pub mod ipc;
pub mod journal;
pub mod operations;
mod operations_extra;
mod plan_fields;
pub mod reconcile;
pub mod service;

pub use cli::run_main;

use core_contracts::CoreError;
use core_domain::{ErrorCode, RetryHint};

pub(crate) fn error(code: ErrorCode, message: &str) -> CoreError {
    CoreError {
        code,
        message: message.into(),
        retry_hint: RetryHint::Never,
        operation_id: None,
        safe_details: Default::default(),
    }
}

pub(crate) fn journal_error() -> CoreError {
    error(
        ErrorCode::RecoveryRequired,
        "The durable journal could not verify the requested action.",
    )
}

pub(crate) fn now() -> String {
    jiff::Timestamp::now().to_string()
}
