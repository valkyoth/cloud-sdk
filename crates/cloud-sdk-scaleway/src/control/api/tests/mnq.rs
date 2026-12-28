use super::super::mnq::v1beta1::{console::GetProtocols, sns::*, sqs::*};
use super::*;
use crate::identity::Region;
use ContractError::{Intent as Denied, Missing, Scope, Value};
use MessagingProtocol::{Sns, Sqs};
use MessagingReview::{Activate, Change, Deactivate, Issue, Revoke};
use alloc::{format, string::String};
use cloud_sdk::authentication::{CredentialTimestamp, MAX_SCOPE_VALUE_BYTES};

const REGION: Region = Region::FrPar;
const BASE: &str = "/mnq/v1beta1/regions/fr-par";
const ID: &str = "33333333-3333-4333-8333-333333333333";
const PUBLISH: MessagingPermissions = MessagingPermissions {
    can_publish: true,
    can_receive: false,
    can_manage: false,
};

fn cx() -> Case<'static> {
    Case {
        account: project(),
        locality: Locality::Regional(REGION),
        intent: Intent::default().sensitive(),
    }
}

fn review(service: MessagingProtocol, decision: MessagingReview<'_>) -> Case<'_> {
    Case {
        intent: cx()
            .intent
            .messaging(ok(ProjectId::new(PROJECT)), REGION, service, decision),
        ..cx()
    }
}

fn info(service: &str, state: &str) -> String {
    format!(
        r#"{{"project_id":"{PROJECT}","region":"fr-par","status":"{state}","{service}_endpoint_url":"https://{service}.mnq.fr-par.scaleway.com"}}"#
    )
}

fn row(creation: bool) -> String {
    let extra = if creation {
        format!(r#","secret_key":"local-{ID}""#)
    } else {
        String::new()
    };
    format!(
        r#"{{"id":"{ID}","name":"producer","project_id":"{PROJECT}","region":"fr-par","permissions":{{"can_publish":true,"can_receive":false,"can_manage":false}},"access_key":"user-{PROJECT}"{extra}}}"#
    )
}

#[test]
fn protocols_are_not_interchangeable() -> Result<()> {
    let path = format!("{BASE}/protocols?project_id={PROJECT}");
    let record = format!(
        r#"{{"type":"sns","region":"fr-par","project_id":"{PROJECT}","active":true,"credentials":3}}"#
    );
    let list = GetProtocols::request(PROJECT)?;
    let _ = cx().exchange(
        GetProtocols::request(PROJECT)?,
        Method::Get,
        &path,
        None,
        &format!(r#"{{"protocols":[{record}]}}"#),
    );
    for malformed in [
        record.replace(PROJECT, ORG),
        record.replace("fr-par", "nl-ams"),
        record.replace("\":3", "\":-1"),
        format!("{record},{record}"),
    ] {
        cx().rejects_body(&list, &path, &format!(r#"{{"protocols":[{malformed}]}}"#));
    }
    Ok(())
}

#[test]
fn product_info_is_confined_to_the_official_region_and_service() -> Result<()> {
    let request = GetSqsInfo::request(PROJECT)?;
    let path = format!("{BASE}/sqs-info?project_id={PROJECT}");
    let valid = info("sqs", "enabled");
    for replacement in [
        "sqs.mnq.fr-par.scaleway.com.invalid",
        "sqs.mnq.nl-ams.scaleway.com",
        "sns.mnq.fr-par.scaleway.com",
        "sqs.mnq.fr-par.scaleway.com@invalid",
        "sqs.mnq.fr-par.scaleway.com/?extra",
        "sqs.mnq.fr-par.scaleway.com//",
    ] {
        cx().rejects_body(
            &request,
            &path,
            &valid.replace("sqs.mnq.fr-par.scaleway.com", replacement),
        );
    }
    cx().rejects_body(&request, &path, &valid.replace("https://", "http://"));
    cx().rejects_body(&request, &path, &valid.replace(PROJECT, ORG));
    review(Sns, Activate).rejects(&ActivateSqs::request(PROJECT)?, Scope);
    review(Sqs, Activate).rejects(&DeactivateSqs::request(PROJECT)?, Denied);
    review(Sqs, Activate).rejects(&ActivateSqs::request(ORG)?, Scope);
    Ok(())
}

#[test]
fn hidden_grants_nulls_and_cross_scope_replay_are_rejected() -> Result<()> {
    let absent = SqsPermissionsInput::object()?.with(SqsPermissionsInput::CAN_PUBLISH, true)?;
    let issue = review(Sqs, Issue(PUBLISH));
    issue.rejects(&CreateSqsCredentials::request(PROJECT, &absent)?, Missing);
    let extra = absent
        .with(SqsPermissionsInput::CAN_RECEIVE, false)?
        .with(SqsPermissionsInput::CAN_MANAGE, true)?;
    issue.rejects(&CreateSqsCredentials::request(PROJECT, &extra)?, Denied);
    let partial = SqsPermissionsInput::object()?.with_null(SqsPermissionsInput::CAN_MANAGE)?;
    let change = review(
        Sqs,
        Change {
            id: ID,
            permissions: PUBLISH,
        },
    );
    change.rejects(&UpdateSqsCredentials::request(ID)?, Missing);
    change.rejects(
        &UpdateSqsCredentials::request(ID)?.with(UpdateSqsCredentials::PERMISSIONS, &partial)?,
        Value,
    );
    cx().rejects(&ListSqsCredentials::request()?, Scope);
    review(Sns, Revoke(PROJECT)).rejects(&DeleteSnsCredentials::request(ID)?, Denied);
    review(Sqs, Revoke(ID)).rejects(&DeleteSnsCredentials::request(ID)?, Scope);
    Case {
        locality: Locality::Regional(Region::NlAms),
        ..review(Sns, Revoke(ID))
    }
    .rejects(&DeleteSnsCredentials::request(ID)?, Scope);
    let request = GetSqsCredentials::request(ID)?;
    let path = format!("{BASE}/sqs-credentials/{ID}");
    Case {
        intent: Intent::default(),
        ..cx()
    }
    .rejects(&request, Denied);
    for malformed in [
        row(true),
        row(false).replace(ID, ORG),
        row(false).replace(PROJECT, ORG),
        row(false).replace("fr-par", "nl-ams"),
        row(false).replace("false", "null"),
    ] {
        cx().rejects_body(&request, &path, &malformed);
    }
    let list = ListSqsCredentials::request()?.with(ListSqsCredentials::PROJECT_ID, PROJECT)?;
    cx().rejects_body(
        &list,
        &format!("{BASE}/sqs-credentials?project_id={PROJECT}"),
        &format!(
            r#"{{"total_count":2,"sqs_credentials":[{0},{0}]}}"#,
            row(false)
        ),
    );
    Ok(())
}

macro_rules! exercise {
    ($test:ident, $kind:ident, $service:ident, $other:ident, $on:ty, $off:ty, $lookup:ty,
     $list:ty, $get:ty, $issue:ty, $flags:ty, $update:ty, $revoke:ty) => {
        #[test]
        fn $test() -> Result<()> {
            let code = stringify!($service);
            let input = format!(r#"{{"project_id":"{PROJECT}"}}"#);
            let enabled = info(code,"enabled");
            let _ = review($kind,Activate).exchange(<$on>::request(PROJECT)?,Method::Post,
                &format!("{BASE}/activate-{code}"),Some(&input),&enabled);
            let _ = review($kind,Deactivate).exchange(<$off>::request(PROJECT)?,Method::Post,
                &format!("{BASE}/deactivate-{code}"),Some(&input),&info(code,"disabled"));
            let _ = cx().exchange(<$lookup>::request(PROJECT)?,Method::Get,
                &format!("{BASE}/{code}-info?project_id={PROJECT}"),None,&enabled);
            let path=format!("{BASE}/{code}-credentials");
            let item=format!("{path}/{ID}");
            let page=cx().exchange(<$list>::request()?.with(<$list>::PROJECT_ID,PROJECT)?,
                Method::Get,&format!("{path}?project_id={PROJECT}"),None,&format!(r#"{{"total_count":1,"{code}_credentials":[{}]}}"#,row(false)));
            assert_eq!(page.page().and_then(Page::total),Some(1));
            let _=cx().exchange(<$get>::request(ID)?,Method::Get,&item,None,&row(false));
            let grants=<$flags>::object()?.with(<$flags>::CAN_PUBLISH,true)?
                .with(<$flags>::CAN_RECEIVE,false)?.with(<$flags>::CAN_MANAGE,false)?;
            let create = || -> Result<_> {
                let request = <$issue>::request(PROJECT,&grants)?.with(<$issue>::NAME,"producer")?;
                let body=format!(r#"{{"project_id":"{PROJECT}","name":"producer","permissions":{{"can_publish":true,"can_receive":false,"can_manage":false}}}}"#);
                Ok(review($kind,Issue(PUBLISH)).exchange(request,Method::Post,&path,Some(&body),&row(true)))
            };
            let now=CredentialTimestamp::from_seconds(1);
            let mut audience=[0;MAX_SCOPE_VALUE_BYTES];
            let project=ok(ProjectId::new(PROJECT));
            assert!(matches!(create()?.into_messaging_credentials(project,Region::NlAms,&mut audience,None,now),Err(Scope)));
            assert!(matches!(create()?.into_messaging_credentials(ok(ProjectId::new(ORG)),REGION,&mut audience,None,now),Err(Scope)));
            let response = create()?;
            assert_eq!(format!("{response:?}"),"ControlResponse([redacted])");
            let (credentials,permissions)=response.into_messaging_credentials(project,REGION,&mut audience,None,now)?;
            assert_eq!(permissions,PUBLISH);
            let mut other=[0;MAX_SCOPE_VALUE_BYTES];
            let wrong=ok(ok(ok(Destination::$other(project,REGION)).authentication(&mut other)).credential_scope());
            assert!(credentials.snapshot(wrong,now).is_err());
            let mut storage=[0;MAX_SCOPE_VALUE_BYTES];
            let trusted=ok(ok(ok(Destination::$service(project,REGION)).authentication(&mut storage)).credential_scope());
            let snapshot=ok(credentials.snapshot(trusted,now));
            #[cfg(any(feature = "queues", feature = "topics"))]
            {
                use crate::{messaging, wire::aws_query::Service};
                let scope=ok(messaging::Scope::new(messaging::Region::FrPar,PROJECT));
                let (correct,other)=match $kind {
                    Sqs => (Service::Sqs,Service::Sns),
                    Sns => (Service::Sns,Service::Sqs),
                };
                assert!(messaging::Session::new(scope,other,permissions,&credentials,now,0).is_err());
                let session=ok(messaging::Session::new(scope,correct,permissions,&credentials,now,0));
                assert_eq!(session.generation(),snapshot.generation());
                let elsewhere=ok(messaging::Scope::new(messaging::Region::NlAms,PROJECT));
                assert!(messaging::Session::new(elsewhere,correct,permissions,&credentials,now,0).is_err());
            }
            let _=review($kind,Change{id:ID,permissions:PUBLISH}).exchange(
                <$update>::request(ID)?.with(<$update>::NAME,"producer")?,
                Method::Patch,&item,Some(r#"{"name":"producer"}"#),&row(false));
            let _=review($kind,Revoke(ID)).exchange(<$revoke>::request(ID)?,Method::Delete,&item,None,"");
            ok(credentials.revoke());
            assert!(snapshot.reserve_dispatch(trusted,now).is_err());
            Ok(())
        }
    };
}

exercise!(
    queues_control_and_scoped_handoff,
    Sqs,
    sqs,
    sns,
    ActivateSqs,
    DeactivateSqs,
    GetSqsInfo,
    ListSqsCredentials,
    GetSqsCredentials,
    CreateSqsCredentials,
    SqsPermissionsInput,
    UpdateSqsCredentials,
    DeleteSqsCredentials
);
exercise!(
    topics_control_and_scoped_handoff,
    Sns,
    sns,
    sqs,
    ActivateSns,
    DeactivateSns,
    GetSnsInfo,
    ListSnsCredentials,
    GetSnsCredentials,
    CreateSnsCredentials,
    SnsPermissionsInput,
    UpdateSnsCredentials,
    DeleteSnsCredentials
);
