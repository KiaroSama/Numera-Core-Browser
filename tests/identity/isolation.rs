#![forbid(unsafe_code)]

mod support;

use core_contracts::SessionView;
use core_domain::{IdentitySeed, SessionLifecycle};
use core_identity::seed_commitment;
use std::io;
use support::{Harness, TestResult, decode, register};

#[tokio::test]
async fn separate_profiles_do_not_share_mutable_identity() -> TestResult {
    let harness = Harness::start()?;
    let mut client = harness.connect().await?;
    let left_profile = register(&mut client).await?;
    let right_profile = register(&mut client).await?;
    let left_seed = IdentitySeed::parse("ab".repeat(32))?;
    let right_seed = IdentitySeed::parse("cd".repeat(32))?;
    let (left_worker, left) = harness
        .launch(&mut client, &left_profile, &left_seed)
        .await?;
    let (right_worker, right) = harness
        .launch(&mut client, &right_profile, &right_seed)
        .await?;

    assert_eq!(left.profile_seed_digest, seed_commitment(&left_seed));
    assert_eq!(right.profile_seed_digest, seed_commitment(&right_seed));
    assert_ne!(left.profile_seed_digest, right.profile_seed_digest);
    assert_ne!(left_worker.pid, right_worker.pid);
    assert_ne!(left_worker.session_id, right_worker.session_id);
    for field in ["canvas_noise", "webgl_noise", "audio_noise"] {
        let left = left
            .derived_fingerprints
            .get(field)
            .ok_or_else(|| io::Error::other("Missing left profile fingerprint."))?;
        let right = right
            .derived_fingerprints
            .get(field)
            .ok_or_else(|| io::Error::other("Missing right profile fingerprint."))?;
        assert_ne!(left, right, "Profiles shared a {field} fingerprint.");
    }

    harness
        .stop(&mut client, &left_profile, &left_worker)
        .await?;
    let right_session: SessionView =
        decode(client.get_session(right_worker.session_id.clone()).await)?;
    assert_eq!(right_session.lifecycle, SessionLifecycle::Running);
    assert_eq!(harness.lock(&right_profile)?.as_ref(), Some(&right_worker));
    assert_eq!(harness.frozen_identity(&left_worker.session_id)?, left);
    assert_eq!(harness.frozen_identity(&right_worker.session_id)?, right);
    harness
        .stop(&mut client, &right_profile, &right_worker)
        .await?;
    let sessions: Vec<SessionView> = decode(client.list_sessions(None).await)?;
    assert_eq!(sessions.len(), 2);
    assert!(
        sessions
            .iter()
            .all(|session| session.lifecycle == SessionLifecycle::Stopped)
    );
    Ok(())
}
