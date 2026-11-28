//! Stable process exit codes and command output.

use std::io::{self, Write};

use serde::Serialize;

pub const EXIT_OK: u8 = 0;
pub const EXIT_INVALID_INPUT: u8 = 2;
pub const EXIT_UNAVAILABLE: u8 = 3;
pub const EXIT_AUTH_ERROR: u8 = 4;
pub const EXIT_RUNTIME_ERROR: u8 = 5;
pub const EXIT_CANCELLED: u8 = 6;
pub const EXIT_RECONCILE_REQUIRED: u8 = 7;

pub(crate) fn write_json(sink: &mut dyn Write, value: &impl Serialize) -> io::Result<()> {
    serde_json::to_writer(&mut *sink, value)?;
    writeln!(sink)
}
