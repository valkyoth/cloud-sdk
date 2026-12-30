use super::*;
use crate::control::execute::{Delivery, Resolution};
use cloud_sdk::transport::{DeliveryClassified, DeliveryPhase};

// Unlike request rejection, a bad 200 can follow a completed remote write.
pub(super) fn rejected<O: Operation>(
    cx: Case<'_>,
    request: &Record<'_, O>,
    method: Method,
    path: &str,
    payload: Option<&str>,
    reply: &str,
) -> Result<()> {
    let headers: &[_] = if payload.is_some() {
        &[
            RequestHeader::accept(MediaType::JSON),
            RequestHeader::content_type(ContentType::JSON),
        ]
    } else {
        &[RequestHeader::accept(MediaType::JSON)]
    };
    let expected = ExpectedRequest::new(method, ok(RequestTarget::new(path)))
        .with_body(payload.unwrap_or_default().as_bytes())
        .with_headers(ok(RequestHeaders::new(headers)));
    let received = ResponseFixture::success(ok(FixtureBody::new(reply.as_bytes())))
        .with_content_type("application/json");
    let cases = [MockExchange::new(expected, received)];
    for mode in 0..3 {
        let client = cx.client::<O>(&cases);
        let prepared = client.prepare(request, cx.intent)?;
        let mut storage = PlanStorage::new();
        let mut plan = ok(prepared.review(decision(O::RISK), &mut storage));
        let mut run = ok(plan.authorize(CLOCK()));
        let mut body = [1; 4096];
        let mut headers = [1; 1024];
        let result = match mode {
            0 => run.execute_blocking(&client, &CLOCK, WALL, &mut body, &mut headers),
            1 => send(run.execute_async(&client, &CLOCK, WALL, &mut body, &mut headers)),
            _ => ready(run.execute_local_async(&client, &CLOCK, WALL, &mut body, &mut headers)),
        };
        let Err(error @ CallError::Decode(_)) = result else {
            return Err(ContractError::Combination);
        };
        assert_eq!(error.delivery_phase(), DeliveryPhase::ResponseStarted);
        assert!(body.iter().chain(&headers).all(|n| *n == 0));
        assert!(client.transport.is_complete());
        assert!(
            run.execute_blocking(&client, &CLOCK, WALL, &mut body, &mut headers)
                .is_err()
        );
    }
    Ok(())
}

#[test]
fn abandon_a_credential_change_once_even_before_poll() -> Result<()> {
    let observed = read(&cluster())?;
    let evidence =
        RedisReview::for_cluster::<UpdateCluster>(&observed).effects(&[ChangeCredentials]);
    let cx = approved(&evidence);
    let password = sample_password(19);
    let change = UpdateCluster::request(ID)?.with(UpdateCluster::PASSWORD, &password)?;
    assert_eq!(format!("{change:?}"), "Record([redacted])");
    for local in [true, false] {
        let client = cx.client::<UpdateCluster>(&[]);
        let prepared = client.prepare(&change, cx.intent)?;
        let mut storage = PlanStorage::new();
        for wrong in [Risk::Read, Risk::BillableMutation, Risk::Mutation] {
            assert!(prepared.review(decision(wrong), &mut storage).is_err());
        }
        let mut plan = ok(prepared.review(decision(UpdateCluster::RISK), &mut storage));
        let mut run = ok(plan.authorize(CLOCK()));
        let mut body = [1; 1024];
        let mut headers = [1; 512];
        if local {
            drop(run.execute_local_async(&client, &CLOCK, WALL, &mut body, &mut headers));
        } else {
            drop(run.execute_async(&client, &CLOCK, WALL, &mut body, &mut headers));
        }
        assert!(body.iter().chain(&headers).all(|b| *b == 0));
        assert_eq!(
            run.delivery(),
            Delivery::Failed(DeliveryPhase::PossiblySent)
        );
        ok(run.reconcile(Resolution::Partial));
        assert_eq!(run.delivery(), Delivery::Reconciled(Resolution::Partial));
        assert!(
            run.execute_blocking(&client, &CLOCK, WALL, &mut body, &mut headers)
                .is_err()
        );
        assert!(client.transport.is_complete());
    }
    Ok(())
}

#[test]
fn paid_capacity_change_requires_correct_permit_and_remote_preconditions() -> Result<()> {
    let observed = read(&cluster())?;
    let evidence =
        RedisReview::for_cluster::<MigrateCluster>(&observed).effects(&[ScaleWithoutRenewal]);
    let cx = approved(&evidence);
    let request = MigrateCluster::request(ID)?.with(MigrateCluster::CLUSTER_SIZE, 5)?;
    let client = cx.client::<MigrateCluster>(&[]);
    let prepared = client.prepare(&request, cx.intent)?;
    let mut storage = PlanStorage::new();
    for wrong in [Risk::Read, Risk::BillableMutation, Risk::Destructive] {
        assert!(prepared.review(decision(wrong), &mut storage).is_err());
    }
    for state in [
        RemoteState::NoChange,
        RemoteState::Unsatisfied,
        RemoteState::Unchecked,
    ] {
        let mut wrong = decision(MigrateCluster::RISK);
        let Decision::Confirm { remote, .. } = &mut wrong else {
            return Err(ContractError::Intent);
        };
        *remote = state;
        assert!(prepared.review(wrong, &mut storage).is_err());
    }
    for reply in [
        cluster(),
        cluster().replace(r#""cluster_size":3"#, r#""cluster_size":6"#),
    ] {
        rejected(
            cx,
            &request,
            Method::Post,
            &format!("{BASE}/clusters/{ID}/migrate"),
            Some(r#"{"cluster_size":5}"#),
            &reply,
        )?;
    }
    Ok(())
}

#[test]
fn http_success_is_not_proof_of_complete_acl_or_settings_application() -> Result<()> {
    let old = read(&cluster())?;
    let rule = ACLRuleSpec::object()?.with(ACLRuleSpec::IP_CIDR, "198.51.100.0/24")?;
    let rules = [&rule];
    let request = AddAclRules::request(ID, &rules)?;
    let evidence = RedisReview::for_cluster::<AddAclRules>(&old).effects(&[WidenAcl]);
    let new = format!(r#"{{"id":"{OTHER}","ip_cidr":"198.51.100.0/24"}}"#);
    for reply in [
        format!(r#"{{"acl_rules":[{}],"total_count":1}}"#, acl()),
        format!(r#"{{"acl_rules":[{new}],"total_count":1}}"#),
        format!(r#"{{"acl_rules":[{new},{}],"total_count":3}}"#, acl()),
        format!(
            r#"{{"acl_rules":[{new},{}],"total_count":2}}"#,
            acl().replace("192.0.2.0/24", "0.0.0.0/0")
        ),
    ] {
        rejected(
            approved(&evidence),
            &request,
            Method::Post,
            &format!("{BASE}/clusters/{ID}/acls"),
            Some(r#"{"acl_rules":[{"ip_cidr":"198.51.100.0/24"}]}"#),
            &reply,
        )?;
    }
    let engine = versions()?;
    let change = RedisReview::for_cluster::<SetClusterSettings>(&old)
        .versions(&engine)
        .effects(&[ReplaceSettings]);
    let timeout = ClusterSettingInput::object()?
        .with(ClusterSettingInput::NAME, "timeout")?
        .with(ClusterSettingInput::VALUE, "180")?;
    let settings = [&timeout];
    let update = SetClusterSettings::request(ID, &settings)?;
    for invalid in [
        r#"{"settings":[]}"#,
        r#"{"settings":[{"name":"timeout","value":"60"}]}"#,
    ] {
        rejected(
            approved(&change),
            &update,
            Method::Put,
            &format!("{BASE}/clusters/{ID}/settings"),
            Some(r#"{"settings":[{"value":"180","name":"timeout"}]}"#),
            invalid,
        )?;
    }
    Ok(())
}

#[test]
fn a_deleted_child_must_be_absent_and_the_cluster_identity_must_survive() -> Result<()> {
    let observed = read(&cluster())?;
    let evidence = RedisReview::for_cluster::<DeleteAclRule>(&observed).effects(&[WidenAcl]);
    let request = DeleteAclRule::request(ACL)?;
    let deleted = cluster().replace(&acl(), "");
    for invalid in [
        cluster(),
        deleted.replace(ID, OTHER),
        deleted.replace(PROJECT, OTHER),
        deleted.replace(SKU, "RED1-small"),
        deleted.replace("2026-03-05", "2026-03-04"),
        deleted.replace("2026-04-04", "2026-04-02"),
        deleted.replace(r#""tls_enabled":true"#, r#""tls_enabled":false"#),
    ] {
        rejected(
            approved(&evidence),
            &request,
            Method::Delete,
            &format!("{BASE}/acls/{ACL}"),
            None,
            &invalid,
        )?;
    }
    Ok(())
}

#[test]
fn malformed_scope_shape_and_sensitive_echo_are_never_observations() -> Result<()> {
    let get = GetCluster::request(ID)?;
    let path = format!("{BASE}/clusters/{ID}");
    for data in [
        cluster().replace(ID, OTHER),
        cluster().replace(PROJECT, OTHER),
        cluster().replace("fr-par-1", "nl-ams-1"),
        cluster().replace("clusters/333", "clusters/999"),
        cluster().replace("2026-04-04", "2026-02-02"),
        cluster().replace(
            r#""status":"ready""#,
            r#""status":"ready","password":"unexpected""#,
        ),
        cluster().replace(r#""cluster_size":3"#, r#""cluster_size":0"#),
        cluster().replace(r#""cluster_size":3"#, r#""cluster_size":7"#),
        cluster().replace("192.0.2.0/24", "::/0"),
        cluster().replace("6379", "65536"),
        cluster().replace("192.0.2.10", "invalid"),
        cluster().replace(&public(), &format!("{},{}", public(), public())),
    ] {
        case().rejects_body(&get, &path, &data);
    }
    let list = ListClusters::request()?
        .with(ListClusters::PROJECT_ID, PROJECT)?
        .with(ListClusters::TAGS, &["cache"])?;
    let path = format!("{BASE}/clusters?tags=cache&project_id={PROJECT}");
    for data in [
        format!(
            r#"{{"clusters":[{}],"total_count":1}}"#,
            cluster().replace(PROJECT, OTHER)
        ),
        format!(
            r#"{{"clusters":[{}],"total_count":1}}"#,
            cluster().replace(r#"["cache","tier 2"]"#, "[]")
        ),
        format!(r#"{{"clusters":[{}],"total_count":0}}"#, cluster()),
        format!(
            r#"{{"clusters":[{},{}],"total_count":2}}"#,
            cluster(),
            cluster()
        ),
        String::from(r#"{"clusters":[]}"#),
    ] {
        case().rejects_body(&list, &path, &data);
    }
    Ok(())
}
