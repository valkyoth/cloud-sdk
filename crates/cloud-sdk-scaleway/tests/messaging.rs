//! Shared prepared-request invariants, AWS Query faults and closed envelopes.
#![cfg(any(feature = "queues", feature = "topics"))]

mod messaging_common;

use cloud_sdk_scaleway::{
    messaging::{
        Action, Effect, Error, Fault, FaultKind, Intent, MAX_RESPONSE_BYTES, Operation, QueueArn,
        Region, Scope,
    },
    wire::aws_query::Service,
};
use messaging_common::{OWNER, PROJECT, decode, prepare, scope};

#[cfg(feature = "queues")]
fn list() -> impl Operation {
    cloud_sdk_scaleway::queues::ListQueues { prefix: None }
}
#[cfg(not(feature = "queues"))]
fn list() -> impl Operation {
    cloud_sdk_scaleway::topics::ListTopics
}

fn fixture() -> (&'static str, &'static str) {
    if cfg!(feature = "queues") {
        ("http://queue.amazonaws.com/doc/2012-11-05/", "")
    } else {
        ("http://sns.amazonaws.com/doc/2010-03-31/", "<Topics/>")
    }
}

#[test]
fn intent_binds_action_and_effect_before_encoding() -> Result<(), Error> {
    let bad = Intent::new(scope()?, Action::ReceiveMessage, Effect::Inspect);
    assert_eq!(bad.err(), Some(Error::Intent));
    let wrong = Intent::new(scope()?, Action::GetQueueUrl, Effect::Inspect)?;
    let mut dst = [21; 512];
    assert_eq!(list().prepare(wrong, &mut dst).err(), Some(Error::Intent));
    assert_eq!(dst, [21; 512]);
    assert!(prepare(list(), &mut [0; 1]).is_err());
    let prepared = prepare(list(), &mut dst)?;
    assert_eq!(prepared.wait_time_seconds(), None);
    assert!(!format!("{prepared:?}").contains(PROJECT));
    drop(prepared);
    assert_eq!(dst, [0; 512]);
    decode(list(), Some(fixture().1))?;
    Ok(())
}

#[test]
fn credential_scope_and_independent_permissions() -> Result<(), Error> {
    use cloud_sdk_scaleway::messaging::Permissions;
    let mut dst = [0; 128];
    let request = prepare(list(), &mut dst)?;
    let service = request.action().service();
    let wrong = match service {
        Service::Sqs => Service::Sns,
        Service::Sns => Service::Sqs,
    };
    let none = Permissions::default();
    let manage = Permissions {
        can_manage: true,
        ..none
    };
    let receive = Permissions {
        can_receive: true,
        ..none
    };
    let publish = Permissions {
        can_publish: true,
        ..none
    };
    assert!(!manage.permits(Action::SendMessage));
    assert!(!manage.permits(Action::Subscribe));
    assert!(!receive.permits(Action::PublishBatch));
    assert!(!publish.permits(Action::ReceiveMessage));
    assert!(none.permits(Action::ConfirmSubscription));
    assert!(!receive.permits(Action::SetSubscriptionAttributes));
    assert!(receive.permits(Action::ChangeMessageVisibility));
    assert!(manage.permits(Action::ChangeMessageVisibility));
    assert!(publish.permits(Action::GetQueueAttributes));
    assert_eq!(
        request.check_credential(scope()?, service, none),
        Err(Error::Permission)
    );
    assert_eq!(
        request.check_credential(scope()?, wrong, manage),
        Err(Error::Scope)
    );
    let other = Scope::new(Region::NlAms, PROJECT)?;
    assert_eq!(
        request.check_credential(other, service, manage),
        Err(Error::Scope)
    );
    request.check_credential(scope()?, service, manage)
}

#[test]
fn canonical_project_and_exact_region() -> Result<(), Error> {
    for s in [
        "",
        "00000000-0000-0000-0000-000000000000",
        OWNER,
        "A1111111-2222-4333-8444-555555555555",
        "11111111-2222-4333-84445555-55555555",
    ] {
        assert_eq!(Scope::new(Region::FrPar, s), Err(Error::Scope));
    }
    for (region, name) in [(Region::FrPar, "fr-par"), (Region::NlAms, "nl-ams")] {
        assert_eq!(Region::parse(name)?, region);
        assert_eq!(Region::parse("pl-waw"), Err(Error::Scope));
        assert_eq!(region.name(), name);
        assert_eq!(
            region.authority(Service::Sqs),
            format!("sqs.mnq.{name}.scaleway.com")
        );
        assert_eq!(
            region.authority(Service::Sns),
            format!("sns.mnq.{name}.scaleway.com")
        );
        let bound = Scope::new(region, PROJECT)?;
        assert!(!format!("{bound:?}").contains(PROJECT));
        assert_eq!(bound.project(), PROJECT);
        let id = format!("arn:scw:sqs:{name}:{OWNER}:item.fifo");
        let arn = QueueArn::parse(bound, &id)?;
        assert_eq!(arn.as_str(), id);
        assert_eq!(arn.scope(), bound);
        assert_eq!(arn.name(), "item.fifo");
        assert!(!format!("{arn:?}").contains(PROJECT));
        for other in [
            id.replace("scw", "aws"),
            id.replace("sqs", "sns"),
            id.replace("project-", ""),
            id.replace(name, "us-east-1"),
            format!("{id}:extra"),
            id.replace("item", "."),
        ] {
            assert!(QueueArn::parse(bound, &other).is_err());
        }
    }
    Ok(())
}

fn attempt(status: u16, media: &str, body: &[u8]) -> Result<(), Error> {
    let mut dst = [7; 128];
    let request = prepare(list(), &mut dst)?;
    let result = request.decode(status, media, body).map(|_| ());
    assert_eq!(dst, [0; 128]);
    result
}

#[test]
fn strict_xml_envelope_status_and_content_type() -> Result<(), Error> {
    let (ns, result) = fixture();
    let action = if cfg!(feature = "queues") {
        "ListQueues"
    } else {
        "ListTopics"
    };
    let body = format!(
        "<{action}Response xmlns=\"{ns}\"><{action}Result>{result}</{action}Result><ResponseMetadata><RequestId>id</RequestId></ResponseMetadata></{action}Response>"
    );
    attempt(200, "Application/XML; charset=\"utf-8\"", body.as_bytes())?;
    for media in [
        "text/plain",
        "",
        "text/xml; charset=latin-1",
        "application/xml; charset=utf-8; charset=utf-8",
        "text/xml\r\n",
    ] {
        assert_eq!(attempt(200, media, body.as_bytes()), Err(Error::MediaType));
    }
    for status in [100, 201, 204, 301, 404, 503] {
        assert_eq!(
            attempt(status, "text/xml", body.as_bytes()),
            Err(Error::Status(status))
        );
    }
    for invalid in [
        body.replace(ns, "urn:wrong"),
        body.replace(action, "CreateQueue"),
        body.replace("<RequestId>id</RequestId>", ""),
        body.replace(">id<", "><"),
        body.replace(">id<", "> <"),
        body.replace(">id<", ">id other<"),
        body.replace(">id<", ">id</RequestId><RequestId>other<"),
        body.replace("</ResponseMetadata>", "<Extra/></ResponseMetadata>"),
        body.replace("Result>", "Unknown>"),
        format!("<!DOCTYPE x>{body}"),
        format!("{body}{body}"),
        "<".to_owned(),
    ] {
        assert!(attempt(200, "application/xml", invalid.as_bytes()).is_err());
    }
    let huge = vec![b' '; MAX_RESPONSE_BYTES.saturating_add(1)];
    assert_eq!(attempt(200, "text/xml", &huge), Err(Error::Limit));
    Ok(())
}

#[test]
fn typed_faults_never_include_remote_message_or_code() {
    for (code, kind) in [
        ("AccessDenied", FaultKind::Denied),
        (
            "AWS.SimpleQueueService.NonExistentQueue",
            FaultKind::NotFound,
        ),
        ("InvalidSecurity", FaultKind::Denied),
        ("InvalidParameterValue", FaultKind::Invalid),
        ("ParameterValueInvalid", FaultKind::Invalid),
        ("BatchEntryIdsNotDistinct", FaultKind::Invalid),
        (
            "AWS.SimpleQueueService.PurgeQueueInProgress",
            FaultKind::Conflict,
        ),
        ("ReceiptHandleIsInvalid", FaultKind::Receipt),
        ("MessageNotInflight", FaultKind::Receipt),
        ("SubscriptionLimitExceeded", FaultKind::Quota),
        ("UnsupportedOperation", FaultKind::Unsupported),
        ("Throttling", FaultKind::Throttled),
        ("InternalError", FaultKind::Server),
        ("private-code", FaultKind::Other),
    ] {
        for (status, sender, role) in [
            (200, true, "Sender"),
            (400, true, "Sender"),
            (500, false, "Receiver"),
        ] {
            let xml = format!(
                "<ErrorResponse xmlns=\"{}\"><Error><Type>{role}</Type><Code>{code}</Code><Message>private-message</Message><Detail/></Error><RequestId>private-id</RequestId></ErrorResponse>",
                fixture().0
            );
            let failure = attempt(status, "text/xml", xml.as_bytes());
            assert_eq!(
                failure,
                Err(Error::Service(Fault {
                    status,
                    kind,
                    sender
                }))
            );
            assert!(!format!("{failure:?}").contains("private"));
            assert!(attempt(status, "text/xml", xml.replace(role, "unknown").as_bytes()).is_err());
        }
    }
}
