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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exports_all_expected_ncb2_schemas() {
        let schemas = export_schemas();
        assert_eq!(schemas.len(), 9);
        for name in [
            "request-envelope.schema.json",
            "success-envelope.schema.json",
            "error-envelope.schema.json",
            "event-envelope.schema.json",
            "hello-request.schema.json",
            "hello-result.schema.json",
            "capability-set.schema.json",
            "launch-snapshot.schema.json",
            "launch-plan.schema.json",
        ] {
            let schema = schemas.get(name);
            assert!(schema.is_some_and(Value::is_object), "missing {name}");
        }
    }
}
