//! NCB-2 wire contracts and strict request validation.
pub mod capability;
pub mod codec;
pub mod event;
pub mod identity_parity;
pub mod request;
pub mod response;
pub mod schema;
pub mod validation;

pub use capability::*;
pub use event::*;
pub use identity_parity::{
    AudioProfileRequest, BatteryRequest, HttpClientHintsRequest, LineBreakStyle, MatchMediaRequest,
    MediaCodecsRequest, NetworkInfoRequest, ScreenOrientationRequest, WebGlParamsRequest,
    WindowFrameConfig,
};
pub use request::*;
pub use response::*;
pub use schema::export_schemas;
pub use validation::{decode_request, decode_request_raw, negotiate, validate_identity_request};

pub const NCB_NAMESPACE: &str = "numera.core";
pub const NCB_WIRE_MAJOR: u32 = 2;
pub const NCB_SCHEMA_REVISION: u32 = 1;
pub const MAX_FRAME_BYTES: usize = 1_048_576;
pub const MIN_DEADLINE_MS: u32 = 1;
pub const MAX_DEADLINE_MS: u32 = 300_000;
