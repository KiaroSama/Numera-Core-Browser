use crate::{
    CapabilitySet, ErrorEnvelope, EventEnvelope, HelloRequest, HelloResult, LaunchPlan,
    LaunchSnapshot, RequestEnvelope, SuccessEnvelope,
};
use serde_json::Value;
use std::collections::BTreeMap;

pub fn export_schemas() -> BTreeMap<&'static str, Value> {
    macro_rules! schema {
        ($name:literal, $ty:ty) => {
            ($name, schemars::schema_for!($ty).into())
        };
    }
    BTreeMap::from([
        schema!("request-envelope.schema.json", RequestEnvelope),
        schema!("success-envelope.schema.json", SuccessEnvelope),
        schema!("error-envelope.schema.json", ErrorEnvelope),
        schema!("event-envelope.schema.json", EventEnvelope),
        schema!("hello-request.schema.json", HelloRequest),
        schema!("hello-result.schema.json", HelloResult),
        schema!("capability-set.schema.json", CapabilitySet),
        schema!("launch-snapshot.schema.json", LaunchSnapshot),
        schema!("launch-plan.schema.json", LaunchPlan),
    ])
}
