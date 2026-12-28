//! Subscription protocol pairs, scope, confirmation, and capability failures.
#![cfg(feature = "topics")]

mod messaging_common;

use cloud_sdk_scaleway::{
    messaging::{Action, Error, QueueArn, Region, Scope},
    topics::{
        ConfirmSubscription, Endpoint, FunctionEndpoint, GetSubscriptionAttributes,
        ListSubscriptions, ListSubscriptionsByTopic, ObservedEndpoint, SetSubscriptionAttributes,
        Subscribe, SubscriptionArn, SubscriptionAttribute as Attribute, SubscriptionAttributes,
        SubscriptionIdentity, TopicArn, Unsubscribe,
    },
};
use messaging_common::{OWNER, PROJECT, decode, prepare, scope};

const UUID: &str = "11111111-2222-4333-8444-666666666666";
const HTTP: &str = "http://notify.example:8080/events?x=a&y=b";
const LAMBDA: &str = "https://namespace-notify.functions.fnc.fr-par.scw.cloud";
const PENDING: &str = "<SubscriptionArn>pending confirmation</SubscriptionArn>";

fn topic() -> Result<TopicArn, Error> {
    TopicArn::parse(scope()?, &format!("arn:scw:sns:fr-par:{OWNER}:News"))
}

fn sub(topic: &TopicArn) -> String {
    format!("{}:{UUID}", topic.as_str())
}

fn subscribe<'a>(topic: &'a TopicArn, endpoint: Endpoint<'a>) -> Subscribe<'a> {
    Subscribe {
        topic,
        endpoint,
        return_subscription_arn: Some(true),
    }
}

#[test]
fn three_endpoint_types_and_pending_subscription() -> Result<(), Error> {
    let topic = topic()?;
    let arn = format!("arn:scw:sqs:fr-par:{OWNER}:Inbox");
    let queue = QueueArn::parse(scope()?, &arn)?;
    let http = || subscribe(&topic, Endpoint::Http(HTTP));
    let mut dst = [0; 1024];
    let suffix =
        format!("&ReturnSubscriptionArn=true&TopicArn=arn%3Ascw%3Asns%3Afr-par%3A{OWNER}%3ANews");
    assert_eq!(prepare(http(),&mut dst)?.body(),format!(
        "Action=Subscribe&Version=2010-03-31&Endpoint=http%3A%2F%2Fnotify.example%3A8080%2Fevents%3Fx%3Da%26y%3Db&Protocol=http{suffix}"
    ).as_bytes());
    assert_eq!(decode(http(), Some(PENDING)).err(), Some(Error::Mismatch));
    for flag in [None, Some(false)] {
        let request = Subscribe {
            return_subscription_arn: flag,
            ..http()
        };
        assert_eq!(
            decode(request, Some(PENDING))?,
            SubscriptionIdentity::Pending
        );
    }
    let xml = format!("<SubscriptionArn>{}</SubscriptionArn>", sub(&topic));
    let sqs = || subscribe(&topic, Endpoint::Queue(&queue));
    assert_eq!(prepare(sqs(),&mut dst)?.body(),format!(
        "Action=Subscribe&Version=2010-03-31&Endpoint=arn%3Ascw%3Asqs%3Afr-par%3A{OWNER}%3AInbox&Protocol=sqs{suffix}"
    ).as_bytes());
    assert!(
        matches!(decode(sqs(),Some(&xml))?,SubscriptionIdentity::Assigned(a) if a.topic()==&topic)
    );
    let public = FunctionEndpoint::public(scope()?, LAMBDA)?;
    let lambda = subscribe(&topic, Endpoint::Lambda(public));
    assert_eq!(prepare(lambda,&mut dst)?.body(),format!(
        "Action=Subscribe&Version=2010-03-31&Endpoint=https%3A%2F%2Fnamespace-notify.functions.fnc.fr-par.scw.cloud&Protocol=lambda{suffix}"
    ).as_bytes());
    assert_eq!(
        decode(http(), Some(&xml.replace("News", "Other"))).err(),
        Some(Error::Mismatch)
    );
    Ok(())
}

#[test]
fn no_endpoint_widening_or_cross_scope_queue() -> Result<(), Error> {
    let topic = topic()?;
    let mut dst = [0; 1024];
    for invalid in [
        "https://notify.example",
        "http://localhost",
        "http://127.0.0.1",
        "http://user@notify.example",
        "http://notify.example:0",
        "http://notify.example:70000",
        "http://notify.example/%2e%2e",
        "http://notify.example/../x",
        "http://notify.example/#frag",
        "http://notify.example\\other",
        "http://notify.example/x\r\n",
        "http://bad.local",
        "http://notify.example?x=%0A",
        LAMBDA,
    ] {
        assert!(prepare(subscribe(&topic, Endpoint::Http(invalid)), &mut dst).is_err());
    }
    for invalid in [
        LAMBDA.replace("https:", "http:"),
        LAMBDA.replace("fr-par", "nl-ams"),
        format!("{LAMBDA}.example"),
        format!("{LAMBDA}:443"),
        format!("{LAMBDA}/foo"),
        format!("{LAMBDA}?key=value"),
        LAMBDA.replace("namespace", "user@namespace"),
        LAMBDA.replace("namespace", "other.namespace"),
    ] {
        assert!(FunctionEndpoint::public(scope()?, &invalid).is_err());
    }
    let mismatch = Scope::new(Region::FrPar, UUID)?;
    let queue = QueueArn::parse(
        mismatch,
        &format!("arn:scw:sqs:fr-par:project-{UUID}:Inbox"),
    )?;
    assert_eq!(
        prepare(subscribe(&topic, Endpoint::Queue(&queue)), &mut dst).err(),
        Some(Error::Scope)
    );
    let unbound = FunctionEndpoint::public(mismatch, LAMBDA)?;
    assert_eq!(
        prepare(subscribe(&topic, Endpoint::Lambda(unbound)), &mut dst).err(),
        Some(Error::Scope)
    );
    Ok(())
}

#[test]
fn confirm_and_unsubscribe_never_route_by_token() -> Result<(), Error> {
    let topic = topic()?;
    let xml = format!("<SubscriptionArn>{}</SubscriptionArn>", sub(&topic));
    let confirm = || ConfirmSubscription {
        topic: &topic,
        token: "private-token+/=",
    };
    let mut dst = [0; 1024];
    let request = prepare(confirm(), &mut dst)?;
    assert!(Action::ConfirmSubscription.permissions().is_empty());
    assert_eq!(request.signing_service(), "sns");
    assert_eq!(request.body(),format!("Action=ConfirmSubscription&Version=2010-03-31&Token=private-token%2B%2F%3D&TopicArn=arn%3Ascw%3Asns%3Afr-par%3A{OWNER}%3ANews").as_bytes());
    assert!(!format!("{request:?}").contains("private"));
    drop(request);
    assert_eq!(dst, [0; 1024]);
    for token in [
        "",
        "a b",
        "a\n",
        "https://notify.example/confirm",
        &"x".repeat(4097),
    ] {
        assert!(prepare(ConfirmSubscription { token, ..confirm() }, &mut dst).is_err());
    }
    for wrong in [
        PENDING.to_owned(),
        xml.replace("News", "Other"),
        xml.replace(UUID, "malformed"),
        xml.replace("sns", "sqs"),
        xml.replace(PROJECT, UUID),
        xml.replace("fr-par", "nl-ams"),
    ] {
        assert!(decode(confirm(), Some(&wrong)).is_err());
    }
    let subscription = decode(confirm(), Some(&xml))?;
    assert_eq!(subscription.as_str(), sub(&topic));
    assert!(!format!("{subscription:?}").contains(UUID));
    let unsubscribe = || Unsubscribe {
        subscription: &subscription,
    };
    assert_eq!(prepare(unsubscribe(),&mut dst)?.body(),format!("Action=Unsubscribe&Version=2010-03-31&SubscriptionArn=arn%3Ascw%3Asns%3Afr-par%3A{OWNER}%3ANews%3A{UUID}").as_bytes());
    decode(unsubscribe(), None)?;
    Ok(())
}

fn member(topic: &TopicArn, identity: &str, protocol: &str, endpoint: &str) -> String {
    format!(
        "<member><Owner>{OWNER}</Owner><SubscriptionArn>{identity}</SubscriptionArn><Protocol>{protocol}</Protocol><Endpoint>{endpoint}</Endpoint><TopicArn>{}</TopicArn></member>",
        topic.as_str()
    )
}

#[test]
fn list_checks_owner_protocol_topic_and_identity() -> Result<(), Error> {
    let topic = topic()?;
    let queue = format!("arn:scw:sqs:fr-par:{OWNER}:Inbox");
    let http = member(
        &topic,
        "PendingConfirmation",
        "http",
        &HTTP.replace('&', "&amp;"),
    );
    let sqs = member(&topic, &sub(&topic), "sqs", &queue);
    let lambda = member(&topic, "Deleted", "lambda", LAMBDA);
    let xml = format!("<Subscriptions>{http}{sqs}{lambda}</Subscriptions>");
    let mut dst = [0; 1024];
    assert_eq!(
        prepare(ListSubscriptions, &mut dst)?.body(),
        b"Action=ListSubscriptions&Version=2010-03-31"
    );
    let list = || ListSubscriptionsByTopic { topic: &topic };
    assert_eq!(prepare(list(),&mut dst)?.body(),format!(
        "Action=ListSubscriptionsByTopic&Version=2010-03-31&TopicArn=arn%3Ascw%3Asns%3Afr-par%3A{OWNER}%3ANews"
    ).as_bytes());
    assert_eq!(decode(ListSubscriptions, Some(&xml))?.len(), 3);
    let entries = decode(list(), Some(&xml))?;
    assert!(!format!("{entries:?}").contains("notify"));
    let [a, b, c] = entries.as_slice() else {
        return Err(Error::Response);
    };
    assert!(matches!(&a.endpoint, ObservedEndpoint::Http(v) if v.with_text(|s|s==HTTP)));
    assert_eq!(a.identity, SubscriptionIdentity::Pending);
    assert!(matches!(&b.endpoint, ObservedEndpoint::Queue(q) if q.as_str()==queue));
    assert!(matches!(&c.endpoint, ObservedEndpoint::Lambda(v) if v.with_text(|s|s==LAMBDA)));
    assert_eq!(c.identity, SubscriptionIdentity::Deleted);
    assert!(decode(list(), Some("<Subscriptions/>"))?.is_empty());
    for wrong in [
        xml.replace("News", "Other"),
        xml.replace("http", "https"),
        xml.replace("<Protocol>sqs", "<Protocol>email"),
        xml.replace(&queue, &queue.replace(PROJECT, UUID)),
        xml.replace(&sqs, &sqs.repeat(2)),
        xml.replace("<Owner>project-", "<Owner>"),
        xml.replace(LAMBDA, HTTP),
        format!("{xml}<NextToken>1</NextToken>"),
    ] {
        assert!(decode(list(), Some(&wrong)).is_err());
    }
    Ok(())
}

#[test]
fn no_admitted_subscription_attributes_means_no_setter_request() -> Result<(), Error> {
    let topic = topic()?;
    let subscription = SubscriptionArn::parse(scope()?, &sub(&topic))?;
    let get = || GetSubscriptionAttributes {
        subscription: &subscription,
    };
    let mut dst = [5; 1024];
    for attribute in [
        Attribute::DeliveryPolicy,
        Attribute::FilterPolicy,
        Attribute::RawMessageDelivery,
        Attribute::RedrivePolicy,
        Attribute::SubscriptionRoleArn,
    ] {
        let request = SetSubscriptionAttributes {
            subscription: &subscription,
            attribute,
        };
        assert_eq!(prepare(request, &mut dst).err(), Some(Error::Unsupported));
        assert_eq!(dst, [5; 1024]);
    }
    assert_eq!(prepare(get(),&mut dst)?.body(),format!(
        "Action=GetSubscriptionAttributes&Version=2010-03-31&SubscriptionArn=arn%3Ascw%3Asns%3Afr-par%3A{OWNER}%3ANews%3A{UUID}"
    ).as_bytes());
    assert_eq!(
        decode(get(), Some("<Attributes/>"))?,
        SubscriptionAttributes
    );
    assert_eq!(
        decode(
            get(),
            Some(
                "<Attributes><entry><key>FilterPolicy</key><value>{}</value></entry></Attributes>"
            )
        )
        .err(),
        Some(Error::Unsupported)
    );
    Ok(())
}
