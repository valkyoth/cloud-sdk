//! SNS publication and per-entry acceptance, including FIFO and typed arrays.
#![cfg(feature = "topics")]

mod messaging_common;

use cloud_sdk_scaleway::{
    messaging::{
        ArrayValue as A, Attribute, AttributeValue as V, Deduplication, Entry, Error,
        MAX_MESSAGE_BYTES, Message, Outcome,
    },
    topics::{Publication, Publish, PublishBatch, TopicArn},
};
use messaging_common::{OWNER, decode, prepare, scope};

fn topic(name: &str) -> Result<TopicArn, Error> {
    TopicArn::parse(scope()?, &format!("arn:scw:sns:fr-par:{OWNER}:{name}"))
}

#[test]
fn publish_encodes_map_and_scalar_array_without_raw_json() -> Result<(), Error> {
    let topic = topic("News.fifo")?;
    let array = [
        A::String("x\"y"),
        A::Boolean(true),
        A::Number("0.001"),
        A::Null,
    ];
    let attributes = [
        Attribute {
            name: "items",
            label: None,
            value: V::StringArray(&array),
        },
        Attribute {
            name: "kind",
            label: None,
            value: V::String("a+b"),
        },
        Attribute {
            name: "price",
            label: None,
            value: V::Number("-1.25"),
        },
        Attribute {
            name: "data",
            label: None,
            value: V::BinaryBase64("AQ=="),
        },
    ];
    let message = Message {
        body: "private message",
        attributes: &attributes,
        deduplication: Deduplication::Id("d&1"),
    };
    let publication = Publication {
        message,
        subject: Some("private subject"),
    };
    let publish = || Publish {
        topic: &topic,
        publication,
    };
    let mut dst = [0; 2048];
    let expected = format!(
        concat!(
            "Action=Publish&Version=2010-03-31&Message=private%20message",
            "&MessageAttributes.entry.1.Name=items&MessageAttributes.entry.1.Value.DataType=String.Array",
            "&MessageAttributes.entry.1.Value.StringValue=%5B%22x%5C%22y%22%2Ctrue%2C0.001%2Cnull%5D",
            "&MessageAttributes.entry.2.Name=kind&MessageAttributes.entry.2.Value.DataType=String&MessageAttributes.entry.2.Value.StringValue=a%2Bb",
            "&MessageAttributes.entry.3.Name=price&MessageAttributes.entry.3.Value.DataType=Number&MessageAttributes.entry.3.Value.StringValue=-1.25",
            "&MessageAttributes.entry.4.Name=data&MessageAttributes.entry.4.Value.BinaryValue=AQ%3D%3D&MessageAttributes.entry.4.Value.DataType=Binary",
            "&MessageDeduplicationId=d%261&Subject=private%20subject&TopicArn=arn%3Ascw%3Asns%3Afr-par%3A{}%3ANews.fifo"
        ),
        OWNER
    );
    assert_eq!(prepare(publish(), &mut dst)?.body(), expected.as_bytes());
    assert!(!format!("{publication:?}").contains("private"));
    let ok = "<MessageId>message-id</MessageId>";
    let published = decode(publish(), Some(ok))?;
    assert!(published.message_id.with_text(|v| v == "message-id"));
    assert!(
        decode(
            publish(),
            Some(&format!("{ok}<SequenceNumber>1</SequenceNumber>"))
        )
        .is_err()
    );
    assert!(decode(publish(), Some("")).is_err());
    Ok(())
}

#[test]
fn publish_limit_and_attribute_validation() -> Result<(), Error> {
    let standard = topic("News")?;
    let mut dst = [0; 2048];
    let message = Message::standard("body");
    for subject in ["line\nbreak", "line\u{2028}break", &"x".repeat(100)] {
        let publication = Publication {
            message,
            subject: Some(subject),
        };
        assert!(
            prepare(
                Publish {
                    topic: &standard,
                    publication
                },
                &mut dst
            )
            .is_err()
        );
    }
    let base = Attribute {
        name: "value",
        label: None,
        value: V::Number("1"),
    };
    for attribute in [
        Attribute {
            label: Some("int"),
            ..base
        },
        Attribute {
            value: V::Number("1000000001"),
            ..base
        },
        Attribute {
            value: V::Number("0.000001"),
            ..base
        },
        Attribute {
            value: V::StringArray(&[A::Number("1,2")]),
            ..base
        },
        Attribute {
            value: V::StringArray(&[A::Number("NaN")]),
            ..base
        },
        Attribute {
            value: V::StringArray(&[A::Null; 1025]),
            ..base
        },
    ] {
        let publication = Publication {
            message: Message {
                attributes: &[attribute],
                ..message
            },
            subject: None,
        };
        assert!(
            prepare(
                Publish {
                    topic: &standard,
                    publication
                },
                &mut dst
            )
            .is_err()
        );
    }
    let too_large = "x".repeat(MAX_MESSAGE_BYTES.saturating_add(1));
    let array = [A::String(&too_large)];
    let attr = Attribute {
        value: V::StringArray(&array),
        ..base
    };
    let publication = Publication {
        message: Message {
            attributes: &[attr],
            ..message
        },
        subject: None,
    };
    assert_eq!(
        prepare(
            Publish {
                topic: &standard,
                publication
            },
            &mut dst
        )
        .err(),
        Some(Error::Limit)
    );
    let large = "x".repeat(MAX_MESSAGE_BYTES);
    let publication = Publication {
        message: Message::standard(&large),
        subject: None,
    };
    let entries = [
        Entry {
            id: "a",
            value: publication,
        },
        Entry {
            id: "b",
            value: publication,
        },
    ];
    assert_eq!(
        prepare(
            PublishBatch {
                topic: &standard,
                entries: &entries
            },
            &mut dst
        )
        .err(),
        Some(Error::Limit)
    );
    Ok(())
}

#[test]
fn batch_member_bindings_and_failure_results() -> Result<(), Error> {
    let topic = topic("News.fifo")?;
    let message = Message {
        deduplication: Deduplication::ContentBased,
        ..Message::standard("x")
    };
    let entries = [
        Entry {
            id: "one",
            value: Publication {
                message,
                subject: Some("first"),
            },
        },
        Entry {
            id: "two",
            value: Publication {
                message: Message {
                    deduplication: Deduplication::Id("2"),
                    ..message
                },
                subject: None,
            },
        },
    ];
    let publish = || PublishBatch {
        topic: &topic,
        entries: &entries,
    };
    let mut dst = [0; 1024];
    assert!(prepare(publish(),&mut dst)?.body().starts_with(concat!(
        "Action=PublishBatch&Version=2010-03-31",
        "&PublishBatchRequestEntries.member.1.Id=one&PublishBatchRequestEntries.member.1.Message=x&PublishBatchRequestEntries.member.1.Subject=first",
        "&PublishBatchRequestEntries.member.2.Id=two&PublishBatchRequestEntries.member.2.Message=x&PublishBatchRequestEntries.member.2.MessageDeduplicationId=2&TopicArn="
    ).as_bytes()));
    let success = "<Successful><member><Id>two</Id><MessageId>second</MessageId><SequenceNumber>127</SequenceNumber></member></Successful>";
    let failed = "<Failed><member><Id>one</Id><SenderFault>false</SenderFault><Code>InternalError</Code><Message>private</Message></member></Failed>";
    let xml = format!("{success}{failed}");
    let result = decode(publish(), Some(&xml))?;
    assert!(!result.all_succeeded());
    assert_eq!(result.entries().next().map(|(id, _)| id), Some("one"));
    assert!(matches!(
        result.get("one"),
        Some(Outcome::Failed(error)) if !error.sender_fault
            && error.kind() == cloud_sdk_scaleway::messaging::FaultKind::Server
    ));
    assert!(
        matches!(result.get("two"),Some(Outcome::Success(value)) if value.sequence_number==Some(127) && value.message_id.with_text(|s|s=="second"))
    );
    assert!(!format!("{result:?}").contains("private"));
    for wrong in [
        success.to_owned(),
        failed.to_owned(),
        xml.replace("one", "two"),
        xml.replace("one", "other"),
        xml.replace("127", "-1"),
        xml.replace("member", "entry"),
    ] {
        assert!(decode(publish(), Some(&wrong)).is_err());
    }
    Ok(())
}
