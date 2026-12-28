//! Topic administration and attribute contracts.
#![cfg(feature = "topics")]

mod messaging_common;

use cloud_sdk_scaleway::{
    messaging::{Action, Effect, Error, Intent, Operation, Region, Scope},
    topics::{
        CreateTopic, DeleteTopic, GetTopicAttributes, ListTopics, SetTopicAttributes, TopicArn,
        TopicSettings,
    },
};
use messaging_common::{OWNER, PROJECT, decode, prepare, scope};

fn id() -> String {
    format!("arn:scw:sns:fr-par:{OWNER}:News.fifo")
}

#[test]
fn create_list_delete_and_correlate_topic() -> Result<(), Error> {
    let mut dst = [0; 1024];
    let create = || CreateTopic {
        name: "News.fifo",
        settings: TopicSettings {
            fifo: Some(true),
            content_based_deduplication: Some(false),
        },
    };
    assert_eq!(prepare(create(),&mut dst)?.body(),concat!(
        "Action=CreateTopic&Version=2010-03-31&Attributes.entry.1.key=FifoTopic&Attributes.entry.1.value=true",
        "&Attributes.entry.2.key=ContentBasedDeduplication&Attributes.entry.2.value=false&Name=News.fifo"
    ).as_bytes());
    let xml = format!("<TopicArn>{}</TopicArn>", id());
    let topic = decode(create(), Some(&xml))?;
    assert_eq!(topic.as_str(), id());
    assert_eq!(topic.name(), "News.fifo");
    assert_eq!(topic.scope(), scope()?);
    assert!(topic.fifo());
    assert!(!format!("{topic:?}").contains(PROJECT));
    assert_eq!(
        decode(create(), Some(&xml.replace("News", "Other"))).err(),
        Some(Error::Mismatch)
    );
    assert_eq!(
        prepare(ListTopics, &mut dst)?.body(),
        b"Action=ListTopics&Version=2010-03-31"
    );
    assert!(decode(ListTopics, Some("<Topics/>"))?.is_empty());
    let member = format!("<member>{xml}</member>");
    let list = format!("<Topics>{member}</Topics>");
    assert_eq!(decode(ListTopics, Some(&list))?.first(), Some(&topic));
    assert!(decode(ListTopics, Some(&format!("{list}<NextToken>1</NextToken>"))).is_err());
    assert_eq!(
        decode(
            ListTopics,
            Some(&format!("<Topics>{member}{member}</Topics>"))
        )
        .err(),
        Some(Error::Duplicate)
    );
    let delete = || DeleteTopic { topic: &topic };
    assert_eq!(prepare(delete(),&mut dst)?.body(),format!("Action=DeleteTopic&Version=2010-03-31&TopicArn=arn%3Ascw%3Asns%3Afr-par%3A{OWNER}%3ANews.fifo").as_bytes());
    decode(delete(), None)?;
    let other = Scope::new(Region::NlAms, PROJECT)?;
    let wrong = Intent::new(other, Action::DeleteTopic, Effect::Destroy)?;
    assert_eq!(delete().prepare(wrong, &mut dst).err(), Some(Error::Scope));
    Ok(())
}

#[test]
fn topic_names_type_flags_and_arns_are_constrained() -> Result<(), Error> {
    let mut dst = [0; 1024];
    for wrong in [
        id().replace("scw", "aws"),
        id().replace("sns", "sqs"),
        id().replace("fr-par", "nl-ams"),
        id().replace("project-", ""),
        id().replace("11111111", "21111111"),
        format!("{}:{PROJECT}", id()),
        id().replace("News", ""),
    ] {
        assert!(TopicArn::parse(scope()?, &wrong).is_err());
    }
    let base = TopicSettings::default();
    for (name, settings) in [
        ("", base),
        ("news.topic", base),
        ("News.fifo", base),
        (
            "News",
            TopicSettings {
                fifo: Some(true),
                ..base
            },
        ),
        (
            "News",
            TopicSettings {
                content_based_deduplication: Some(true),
                ..base
            },
        ),
        (&"x".repeat(257), base),
    ] {
        assert_eq!(
            prepare(CreateTopic { name, settings }, &mut dst).err(),
            Some(Error::Invalid)
        );
    }
    let standard = TopicArn::parse(scope()?, &id().replace(".fifo", ""))?;
    assert!(
        prepare(
            SetTopicAttributes {
                topic: &standard,
                content_based_deduplication: true
            },
            &mut dst
        )
        .is_err()
    );
    Ok(())
}

fn pair(key: &str, value: &str) -> String {
    format!("<entry><key>{key}</key><value>{value}</value></entry>")
}

#[test]
fn checked_attribute_map_and_only_mutable_flag() -> Result<(), Error> {
    let topic = TopicArn::parse(scope()?, &id())?;
    let read = || GetTopicAttributes { topic: &topic };
    let mut dst = [0; 1024];
    let suffix = format!("&TopicArn=arn%3Ascw%3Asns%3Afr-par%3A{OWNER}%3ANews.fifo");
    assert_eq!(
        prepare(read(), &mut dst)?.body(),
        format!("Action=GetTopicAttributes&Version=2010-03-31{suffix}").as_bytes()
    );
    let entries = [
        pair("ContentBasedDeduplication", "true"),
        pair("FifoTopic", "true"),
        pair("Owner", OWNER),
        pair("SubscriptionsConfirmed", "5"),
        pair("SubscriptionsDeleted", "0"),
        pair("SubscriptionsPending", "6"),
        pair("TopicArn", &id()),
    ]
    .concat();
    let xml = format!("<Attributes>{entries}</Attributes>");
    let attrs = decode(read(), Some(&xml))?;
    assert_eq!(attrs.content_based_deduplication, Some(true));
    assert_eq!(attrs.fifo, Some(true));
    assert!(attrs.owner.is_some_and(|v| v.with_text(|s| s == OWNER)));
    assert_eq!(
        (attrs.confirmed, attrs.deleted, attrs.pending),
        (Some(5), Some(0), Some(6))
    );
    assert_eq!(attrs.topic.as_ref(), Some(&topic));
    for wrong in [
        xml.replace("News", "Other"),
        xml.replace("project-", ""),
        xml.replace("true", "false"),
        xml.replace(">5<", ">-1<"),
        xml.replace("Owner", "SignatureVersion"),
        xml.replace("SubscriptionsDeleted", "SubscriptionsPending"),
    ] {
        assert!(decode(read(), Some(&wrong)).is_err());
    }
    let set = || SetTopicAttributes {
        topic: &topic,
        content_based_deduplication: true,
    };
    assert_eq!(prepare(set(),&mut dst)?.body(),format!("Action=SetTopicAttributes&Version=2010-03-31&AttributeName=ContentBasedDeduplication&AttributeValue=true{suffix}").as_bytes());
    decode(set(), None)?;
    Ok(())
}
