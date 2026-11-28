use core_contracts::{ErrorEnvelope, MAX_FRAME_BYTES, OperationPayload, decode_request};
use core_domain::{DesktopOsProfile, ErrorCode, RequestId};
use serde_json::Value;

const ID: &str = "f9871396-69cc-4092-af79-6d5fc28d30aa";

fn frame(major: u32, payload: &str, extra: &str) -> String {
    format!(
        r#"{{"namespace":"numera.core","wire_major":{major},"schema_revision":1,"request_id":"{ID}","deadline_ms":1,"operation":"engines.list","payload":{payload}{extra}}}"#
    )
}

fn rejected(bytes: &[u8]) -> Result<ErrorEnvelope, &'static str> {
    let mut mutations = 0;
    let result = decode_request(bytes).inspect(|_| mutations += 1);
    assert_eq!(mutations, 0);
    result.err().ok_or("invalid request accepted")
}

#[test]
fn rejects_duplicate_nested_keys() -> Result<(), &'static str> {
    rejected(frame(2, "{}", r#", "extensions":{"nested":[{"a":0,"a":1}]}"#).as_bytes())?;
    Ok(())
}

#[test]
fn rejects_unicode_escaped_duplicate_keys() -> Result<(), &'static str> {
    rejected(frame(2, "{}", r#", "extensions":{"nested":[{"a":0,"\u0061":1}]}"#).as_bytes())?;
    Ok(())
}

#[test]
fn rejects_oversized_frame() -> Result<(), &'static str> {
    let base = frame(2, "{}", r#", "extensions":{"padding":""}"#);
    let padding = "x".repeat(MAX_FRAME_BYTES - base.len());
    let exact = base.replace(r#""padding":"""#, &format!(r#""padding":"{padding}""#));
    assert_eq!(exact.len(), MAX_FRAME_BYTES);
    assert!(decode_request(exact.as_bytes()).is_ok());
    rejected(format!("{exact}\n").as_bytes())?;
    Ok(())
}

#[test]
fn rejects_wrong_major_before_mutation() -> Result<(), &'static str> {
    let error = rejected(frame(3, "{}", "").as_bytes())?;
    assert_eq!(error.error.code, ErrorCode::ProtocolMismatch);
    Ok(())
}

#[test]
fn preserves_request_correlation() -> Result<(), Box<dyn std::error::Error>> {
    let expected = RequestId::parse(ID)?;
    for payload in ["[]", r#"{"unknown":"do not print me"}"#] {
        let error = rejected(frame(2, payload, "").as_bytes())?;
        assert_eq!(error.request_id.as_ref(), Some(&expected));
        assert!(!serde_json::to_string(&error)?.contains("do not print me"));
    }
    let ambiguous = frame(2, "{}", &format!(r#", "request_id":"{ID}""#));
    assert!(rejected(ambiguous.as_bytes())?.request_id.is_none());
    Ok(())
}

#[test]
fn rejects_positional_arrays() -> Result<(), &'static str> {
    rejected(b"[]")?;
    rejected(frame(2, "[]", "").as_bytes())?;
    let nested = frame(2, r#"{"theme":["1","dark"]}"#, "").replace("engines.list", "theme.set");
    rejected(nested.as_bytes())?;
    Ok(())
}

#[test]
fn rejects_trailing_and_embedded_bytes() -> Result<(), &'static str> {
    let good = frame(2, "{}", "");
    assert!(decode_request(format!("{good}\n").as_bytes()).is_ok());
    for end in [" ", "\t", "\r\n", "\n\n", " {}", "\n{}", "\0"] {
        rejected(format!("{good}{end}").as_bytes())?;
    }
    rejected(frame(2, "{\n}", "").as_bytes())?;
    rejected(b"\xff")?;
    Ok(())
}

#[test]
fn rejects_unknown_fields_and_mismatched_payloads() -> Result<(), &'static str> {
    rejected(frame(2, "{}", r#", "surprise":true"#).as_bytes())?;
    rejected(frame(2, r#"{"client_name":"client"}"#, "").as_bytes())?;
    Ok(())
}

#[test]
fn desktop_os_profile_round_trips_in_launch_requests() -> Result<(), Box<dyn std::error::Error>> {
    let mut frame: Value = serde_json::from_str(include_str!(
        "../../../contracts/ncb-2/fixtures/positive/04-launch-plan.json"
    ))?;
    for (name, expected) in [
        ("windows", DesktopOsProfile::Windows),
        ("macos", DesktopOsProfile::Macos),
        ("linux", DesktopOsProfile::Linux),
    ] {
        frame["payload"]["identity"]["desktop_os_profile"] = Value::from(name);
        let request = decode_request(&serde_json::to_vec(&frame)?).map_err(|error| error.error)?;
        let OperationPayload::LaunchPlan(snapshot) = &request.payload else {
            return Err("expected launch.plan payload".into());
        };
        assert_eq!(snapshot.identity.desktop_os_profile, Some(expected));
        let encoded = serde_json::to_value(request)?;
        assert_eq!(encoded["payload"]["identity"]["desktop_os_profile"], name);
    }
    frame["payload"]["identity"]["desktop_os_profile"] = Value::from("invalid");
    let error = rejected(&serde_json::to_vec(&frame)?)?;
    assert_eq!(error.error.code, ErrorCode::InvalidConfiguration);
    Ok(())
}
