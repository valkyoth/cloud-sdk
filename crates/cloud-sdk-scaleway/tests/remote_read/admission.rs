use super::*;
use cloud_sdk::authentication::CredentialAttemptStatus;
use cloud_sdk_scaleway::workflow::{Delivery, WorkflowError};

const OTHER: &str = "33333333-2222-4333-8444-555555555555";

#[test]
fn product_grant_project_region_source_and_origin_bound() -> Test {
    let (mut host, mut audience, mut target) = ([0; 253], [0; 1024], [0; 253]);
    let owner = owner(source()?, &mut host, &mut audience)?;
    let mut client = session(&owner)?;
    let mut mock = Mock::new(&mut target)?;
    let mut buffers = Buffers::new();
    let mut storage = [3; 100];
    let new = |s, grants| Session::new(s, grants, &owner, now().monotonic, 0);
    for grants in [
        &[][..],
        &[Grant::ReadLogs],
        &[Grant::ReadMetrics, Grant::ReadMetrics],
    ] {
        assert!(matches!(new(source()?, grants), Err(Error::Permission)));
    }
    let kind = CockpitKind::Metrics;
    let project = ProjectId::new(PROJECT)?;
    let id = ResourceId::new(SOURCE)?;
    let logs = Source::new(project, Region::FrPar, CockpitKind::Logs, id)?;
    assert_eq!(
        Prepared::new(logs, QUERIES, bounds(), &mut storage).err(),
        Some(Error::Scope)
    );
    assert_eq!(storage, [0; 100]);
    assert!(matches!(
        new(logs, &[Grant::ReadMetrics]),
        Err(Error::Scope)
    ));
    for other in [
        Source::new(ProjectId::new(OTHER)?, Region::FrPar, kind, id)?,
        Source::new(project, Region::NlAms, kind, id)?,
        Source::new(project, Region::FrPar, kind, ResourceId::new(OTHER)?)?,
    ] {
        assert!(matches!(
            new(other, &[Grant::ReadMetrics]),
            Err(Error::Credential(_))
        ));
        let p = Prepared::new(other, QUERIES, bounds(), &mut storage)?;
        let nonce = next_nonce(&client)?;
        let result = client.submit_blocking(&mock, p, nonce, budget()?, now, buffers.scratch());
        assert_eq!(result.err(), Some(Error::Scope));
    }
    assert_eq!(client.high_water_mark(), 3);
    mock.switched = true;
    let result = send(client.submit_async(
        &mock,
        prepare(&mut storage)?,
        next_nonce(&client)?,
        budget()?,
        now,
        buffers.scratch(),
    ))?;
    assert_eq!(result.err(), Some(Error::Scope));
    assert_eq!(client.high_water_mark(), 4);
    assert_eq!(mock.calls(), 0);
    assert_eq!(owner.status().1, CredentialAttemptStatus::Open);
    buffers.cleared();
    Ok(())
}

#[test]
fn exact_approval_high_water_delay_and_capacity_before_handoff() -> Test {
    let (mut host, mut audience, mut target) = ([0; 253], [0; 1024], [0; 253]);
    let owner = owner(source()?, &mut host, &mut audience)?;
    let mut client = Session::new(
        source()?,
        &[Grant::ReadMetrics],
        &owner,
        now().monotonic,
        17,
    )?;
    let mock = Mock::new(&mut target)?;
    let mut buffers = Buffers::new();
    let mut storage = [3; 100];
    for (approval, expected) in [
        (
            Budget {
                approval: Approval::Mutation,
                ..budget()?
            },
            Error::Workflow(WorkflowError::WrongApproval),
        ),
        (
            Budget {
                max_delay_seconds: 301,
                ..budget()?
            },
            Error::Deadline,
        ),
        (
            Budget {
                timeout_seconds: 0,
                ..budget()?
            },
            Error::Deadline,
        ),
        (
            Budget {
                timeout_seconds: 91,
                ..budget()?
            },
            Error::Deadline,
        ),
        (
            Budget {
                timeout_seconds: 301,
                ..budget()?
            },
            Error::Deadline,
        ),
    ] {
        let nonce = next_nonce(&client)?;
        let r = ready(client.submit_local_async(
            &mock,
            prepare(&mut storage)?,
            nonce,
            approval,
            now,
            buffers.scratch(),
        ))?;
        assert_eq!(r.err(), Some(expected));
        let replay = client.submit_blocking(
            &mock,
            prepare(&mut storage)?,
            nonce,
            budget()?,
            now,
            buffers.scratch(),
        );
        assert_eq!(replay.err(), Some(Error::Intent));
        assert_eq!(
            client.last_submission().ok_or("missing")?.delivery,
            Delivery::Unattempted
        );
        buffers.cleared();
    }
    assert_eq!(client.high_water_mark(), 22);
    let late = || Observation {
        utc: PermitTimestamp::from_seconds(1_700_000_006),
        ..now()
    };
    let r = client.submit_blocking(
        &mock,
        prepare(&mut storage)?,
        next_nonce(&client)?,
        budget()?,
        late,
        buffers.scratch(),
    );
    assert_eq!(r.err(), Some(Error::Deadline));
    assert_eq!(client.high_water_mark(), 23);
    for (body_size, header_size) in [(4096, 139), (4095, 256)] {
        let mut body = vec![111; body_size];
        let mut headers = vec![222; header_size];
        let scratch = Scratch {
            body: &mut body,
            headers: &mut headers,
        };
        let nonce = next_nonce(&client)?;
        let r = client.submit_blocking(
            &mock,
            prepare(&mut storage)?,
            nonce,
            budget()?,
            now,
            scratch,
        );
        assert_eq!(r.err(), Some(Error::Limit));
        assert!(body.iter().chain(&headers).all(|b| *b == 0));
    }
    assert_eq!(client.high_water_mark(), 25);
    assert_eq!(mock.calls(), 0);
    assert_eq!(owner.status().1, CredentialAttemptStatus::Open);
    Ok(())
}

#[test]
fn never_follows_rotation_or_revocation() -> Test {
    let (mut host, mut audience, mut target) = ([0; 253], [0; 1024], [0; 253]);
    let mut owner = owner(source()?, &mut host, &mut audience)?;
    let mut retired = session(&owner)?;
    let mock = Mock::new(&mut target)?;
    let mut buffers = Buffers::new();
    let mut replacement = *b"synthetic-changed";
    owner.rotate(
        ProductToken::from_mut_bytes(&mut replacement)?,
        owner.lifetime(),
        now().monotonic,
    )?;
    let mut current = session(&owner)?;
    for (index, client) in [&mut retired, &mut current].into_iter().enumerate() {
        if index == 1 {
            owner.revoke()?;
        }
        let r = client.submit_blocking(
            &mock,
            prepare(&mut [0; 64])?,
            1,
            budget()?,
            now,
            buffers.scratch(),
        );
        assert!(matches!(r, Err(Error::Credential(_))));
        assert_eq!(
            client.last_submission().ok_or("missing")?.phase,
            DeliveryPhase::NotSent
        );
        buffers.cleared();
    }
    assert_eq!(mock.calls(), 0);
    Ok(())
}

#[test]
fn overlong_bearer_overlay_never_reaches_executor() -> Test {
    let (mut host, mut audience, mut target) = ([0; 253], [0; 1024], [0; 253]);
    let mut owner = owner(source()?, &mut host, &mut audience)?;
    let mut too_long = [b'a'; cloud_sdk::transport::MAX_HEADER_VALUE_BYTES];
    let token = ProductToken::from_mut_bytes(&mut too_long)?;
    owner.rotate(token, owner.lifetime(), now().monotonic)?;
    assert!(too_long.iter().all(|b| *b == 0));
    let mut client = session(&owner)?;
    let mock = Mock::new(&mut target)?;
    let mut buffers = Buffers::new();
    let result = client.submit_blocking(
        &mock,
        prepare(&mut [3; 100])?,
        next_nonce(&client)?,
        budget()?,
        now,
        buffers.scratch(),
    );
    assert_eq!(result.err(), Some(Error::Limit));
    assert_eq!(client.high_water_mark(), 1);
    assert_eq!(owner.status().1, CredentialAttemptStatus::Open);
    assert_eq!(mock.calls(), 0);
    buffers.cleared();
    Ok(())
}
