//! Chromium launch configuration shared by the engine host and control plane.

pub mod launch;

pub use launch::{ChromiumLaunchSpec, ChromiumLauncher, WorkerRuntime};
