#![forbid(unsafe_code)]

mod support;

use core_contracts::{LaunchPlan, SessionLaunchRequest, SessionView};
use core_domain::{ErrorCode, IdentitySeed};
use core_identity::seed_commitment;
use support::{Harness, TestResult, decode, register, snapshot};

#[tokio::test]
async fn same_profile_relaunch_is_stable() -> TestResult {
    let harness = Harness::start()?;
    let mut client = harness.connect().await?;
    let profile = register(&mut client).await?;
    let seed = IdentitySeed::parse("ab".repeat(32))?;
    let (first_worker, first) = harness.launch(&mut client, &profile, &seed).await?;
    assert_eq!(first.profile_seed_digest, seed_commitment(&seed));
    assert_eq!(first.derivation_revision.value(), 1);
    assert!(!first.user_agent.is_empty());
    assert!(!first.derived_fingerprints.is_empty());
    harness.stop(&mut client, &profile, &first_worker).await?;
    client.disconnect();

    let mut client = harness.connect().await?;
    // A different seed on relaunch must not replace the registered identity.
    let other_seed = IdentitySeed::parse("cd".repeat(32))?;
    let (second_worker, second) = harness.launch(&mut client, &profile, &other_seed).await?;
    assert_ne!(first_worker.session_id, second_worker.session_id);
    assert_eq!(first.profile_seed_digest, second.profile_seed_digest);
    assert_eq!(first.derivation_revision, second.derivation_revision);
    assert_eq!(first.user_agent, second.user_agent);
    assert_eq!(first.geometry, second.geometry);
    assert_eq!(first.derived_fingerprints, second.derived_fingerprints);
    assert_eq!(harness.frozen_identity(&first_worker.session_id)?, first);
    harness.stop(&mut client, &profile, &second_worker).await
}

#[tokio::test]
async fn unsupported_required_identity_rejects_launch() -> TestResult {
    let harness = Harness::start()?;
    let mut client = harness.connect().await?;
    let profile = register(&mut client).await?;
    let seed = IdentitySeed::parse("ab".repeat(32))?;
    let mut snapshot = snapshot(&profile, &seed)?;
    let baseline: LaunchPlan = decode(client.plan(snapshot.clone()).await)?;
    snapshot.required_capabilities = vec!["unsupported_webgl_hardware_spoof".into()];
    let reply = client
        .launch(SessionLaunchRequest {
            snapshot,
            plan_digest: baseline.plan_digest,
        })
        .await;
    assert!(matches!(reply, Err(reply) if reply.error.code == ErrorCode::UnsupportedCapability));
    let sessions: Vec<SessionView> = decode(client.list_sessions(None).await)?;
    assert!(sessions.is_empty());
    assert!(harness.lock(&profile)?.is_none());
    Ok(())
}
