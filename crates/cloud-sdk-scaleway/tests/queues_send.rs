//! SQS message admission, wire names, digest reports and per-item outcomes.
#![cfg(feature = "queues")]

mod messaging_common;

use cloud_sdk_scaleway::{
    messaging::{
        Attribute, AttributeValue as V, Deduplication, Entry, Error, MAX_MESSAGE_BYTES, Message,
        Outcome,
    },
    queues::{QueueUrl, SendMessage, SendMessageBatch},
};
use messaging_common::{OWNER, decode, prepare, scope};

fn queue(name: &str) -> Result<QueueUrl, Error> {
    QueueUrl::parse(
        scope()?,
        &format!("https://sqs.mnq.fr-par.scaleway.com/{OWNER}/{name}"),
    )
}

const SENT: &str = "<MessageId>message-id</MessageId><MD5OfMessageBody>ABCDEF0123456789ABCDEF0123456789</MD5OfMessageBody>";

#[test]
fn fifo_send_maps_all_supported_fields() -> Result<(), Error> {
    let queue = queue("Work.fifo")?;
    let attributes = [
        Attribute {
            name: "category",
            label: Some("text"),
            value: V::String("a & b"),
        },
        Attribute {
            name: "points",
            label: None,
            value: V::Number("-1.25e+1"),
        },
        Attribute {
            name: "data",
            label: None,
            value: V::BinaryBase64("+/8="),
        },
    ];
    let message = Message {
        body: "test =\n\u{03bb}",
        attributes: &attributes,
        deduplication: Deduplication::Id("d+1"),
    };
    let send = || SendMessage {
        queue: &queue,
        message,
    };
    let mut dst = [0; 1024];
    let expected = format!(
        concat!(
            "Action=SendMessage&Version=2012-11-05",
            "&MessageAttribute.1.Name=category&MessageAttribute.1.Value.DataType=String.text&MessageAttribute.1.Value.StringValue=a%20%26%20b",
            "&MessageAttribute.2.Name=points&MessageAttribute.2.Value.DataType=Number&MessageAttribute.2.Value.StringValue=-1.25e%2B1",
            "&MessageAttribute.3.Name=data&MessageAttribute.3.Value.BinaryValue=%2B%2F8%3D&MessageAttribute.3.Value.DataType=Binary",
            "&MessageBody=test%20%3D%0A%CE%BB&MessageDeduplicationId=d%2B1",
            "&QueueUrl=https%3A%2F%2Fsqs.mnq.fr-par.scaleway.com%2F{}%2FWork.fifo"
        ),
        OWNER
    );
    assert_eq!(prepare(send(), &mut dst)?.body(), expected.as_bytes());
    assert!(!format!("{message:?}").contains("test"));
    let xml = format!(
        "{SENT}<MD5OfMessageAttributes>0123456789abcdef0123456789abcdef</MD5OfMessageAttributes><SequenceNumber>{}</SequenceNumber>",
        u128::MAX
    );
    let response = decode(send(), Some(&xml))?;
    assert!(response.message_id.with_text(|s| s == "message-id"));
    assert_eq!(response.sequence_number, Some(u128::MAX));
    assert_eq!(
        response.body_md5.as_hex(),
        "abcdef0123456789abcdef0123456789"
    );
    assert_eq!(
        response.attributes_md5.ok_or(Error::Response)?.as_hex(),
        "0123456789abcdef0123456789abcdef"
    );
    for invalid in [
        xml.replace("ABCDEF", "ZZZZZZ"),
        xml.replace("ABCDEF", ""),
        xml.replace(&u128::MAX.to_string(), "-1"),
        xml.replace("MD5OfMessageAttributes", "MD5OfMessageSystemAttributes"),
        xml.replace("message-id", ""),
    ] {
        assert!(decode(send(), Some(&invalid)).is_err());
    }
    let content = Message {
        deduplication: Deduplication::ContentBased,
        ..message
    };
    let request = prepare(
        SendMessage {
            queue: &queue,
            message: content,
        },
        &mut dst,
    )?;
    assert!(
        !core::str::from_utf8(request.body())
            .map_err(|_| Error::Invalid)?
            .contains("DeduplicationId")
    );
    Ok(())
}

#[test]
fn closed_fields_message_and_number_limits() -> Result<(), Error> {
    let standard = queue("Work")?;
    let fifo = queue("Work.fifo")?;
    let mut dst = vec![0; MAX_MESSAGE_BYTES.saturating_add(1024)];
    let base = Message::standard("body");
    for (queue, message) in [
        (&standard, Message::standard("")),
        (&standard, Message::standard("a\0b")),
        (
            &standard,
            Message {
                deduplication: Deduplication::Id("x"),
                ..base
            },
        ),
        (&fifo, base),
        (
            &fifo,
            Message {
                deduplication: Deduplication::Id("bad id"),
                ..base
            },
        ),
    ] {
        assert_eq!(
            prepare(SendMessage { queue, message }, &mut dst).err(),
            Some(Error::Invalid)
        );
    }
    let full = "x".repeat(MAX_MESSAGE_BYTES);
    fn admit<'a>(
        queue: &'a QueueUrl,
        body: &'a str,
        attributes: &'a [Attribute<'a>],
    ) -> SendMessage<'a> {
        SendMessage {
            queue,
            message: Message {
                attributes,
                ..Message::standard(body)
            },
        }
    }
    assert!(prepare(admit(&standard, &full, &[]), &mut dst).is_ok());
    assert_eq!(
        prepare(admit(&standard, &format!("{full}x"), &[]), &mut dst).err(),
        Some(Error::Limit)
    );
    let good = Attribute {
        name: "key",
        label: None,
        value: V::Number("0"),
    };
    for label in ["x\ty", "x\ny", &"x".repeat(250)] {
        let attr = Attribute {
            label: Some(label),
            ..good
        };
        assert_eq!(
            prepare(admit(&standard, "x", &[attr]), &mut dst).err(),
            Some(Error::Invalid)
        );
    }
    assert_eq!(
        prepare(admit(&standard, &full, &[good]), &mut dst).err(),
        Some(Error::Limit)
    );
    assert_eq!(
        prepare(admit(&standard, "x", &[good, good]), &mut dst).err(),
        Some(Error::Duplicate)
    );
    assert_eq!(
        prepare(admit(&standard, "x", &[good; 11]), &mut dst).err(),
        Some(Error::Limit)
    );
    for name in ["", "a.", ".a", "name..x", "aWs.key", "AMAZON.kind", "bad="] {
        assert!(
            prepare(
                admit(&standard, "x", &[Attribute { name, ..good }]),
                &mut dst
            )
            .is_err()
        );
    }
    for value in [
        V::Number("+2"),
        V::Number("1.1e126"),
        V::Number("1e-129"),
        V::Number("3e999999999"),
        V::Number("123456789012345678901234567890123456789"),
        V::Number("1."),
        V::Number("01"),
        V::BinaryBase64("AB=="),
        V::BinaryBase64("AAA"),
        V::BinaryBase64("A=AA"),
        V::StringArray(&[]),
        V::String("\0"),
        V::String(""),
    ] {
        assert!(
            prepare(
                admit(&standard, "x", &[Attribute { value, ..good }]),
                &mut dst
            )
            .is_err()
        );
    }
    for number in [
        "1e126",
        "1e-128",
        "12345678901234567890123456789012345678",
        "-0.1",
    ] {
        assert!(
            prepare(
                admit(
                    &standard,
                    "x",
                    &[Attribute {
                        value: V::Number(number),
                        ..good
                    }]
                ),
                &mut dst
            )
            .is_ok()
        );
    }
    assert!(
        decode(
            admit(&standard, "x", &[]),
            Some(&format!("{SENT}<SequenceNumber>1</SequenceNumber>"))
        )
        .is_err()
    );
    Ok(())
}

#[test]
fn send_batch_correlates_every_id_once() -> Result<(), Error> {
    let queue = queue("Work")?;
    let entry = |id| Entry {
        id,
        value: Message::standard("payload"),
    };
    let entries = [entry("A"), entry("b-2")];
    let request = || SendMessageBatch {
        queue: &queue,
        entries: &entries,
    };
    let mut dst = [0; 2048];
    let suffix = b"&SendMessageBatchRequestEntry.1.Id=A&SendMessageBatchRequestEntry.1.MessageBody=payload&SendMessageBatchRequestEntry.2.Id=b-2&SendMessageBatchRequestEntry.2.MessageBody=payload";
    assert!(prepare(request(), &mut dst)?.body().ends_with(suffix));
    let ok =
        format!("<SendMessageBatchResultEntry><Id>b-2</Id>{SENT}</SendMessageBatchResultEntry>");
    let fail = "<BatchResultErrorEntry><Id>A</Id><SenderFault>true</SenderFault><Code>BadInput</Code><Message>private-info</Message></BatchResultErrorEntry>";
    let xml = format!("{ok}{fail}");
    let result = decode(request(), Some(&xml))?;
    assert!(!result.all_succeeded());
    assert_eq!(
        result.entries().map(|(id, _)| id).collect::<Vec<_>>(),
        ["A", "b-2"]
    );
    assert!(
        matches!(result.get("b-2"), Some(Outcome::Success(sent)) if sent.message_id.with_text(|s|s=="message-id"))
    );
    assert!(
        matches!(result.get("A"), Some(Outcome::Failed(error)) if error.sender_fault && error.code.with_text(|s| s=="BadInput"))
    );
    assert!(!format!("{result:?}").contains("private-info"));
    for invalid in [
        ok.clone(),
        format!("{ok}{ok}"),
        xml.replace(">A<", ">b-2<"),
        xml.replace(">A<", ">other<"),
        xml.replace("true", "yes"),
        xml.replace("BadInput", "Invalid code"),
        xml.replace("MD5OfMessageBody", "MD5OfMessageSystemAttributes"),
    ] {
        assert!(decode(request(), Some(&invalid)).is_err());
    }
    for group in [
        vec![],
        vec![entry("")],
        vec![entry("a.b")],
        vec![entry("x"), entry("x")],
        (0..11).map(|_| entry("item")).collect(),
    ] {
        assert!(
            prepare(
                SendMessageBatch {
                    queue: &queue,
                    entries: &group
                },
                &mut dst
            )
            .is_err()
        );
    }
    let body = "x".repeat(MAX_MESSAGE_BYTES);
    let large: Vec<_> = ["a", "b", "c", "d", "e"]
        .into_iter()
        .map(|id| Entry {
            id,
            value: Message::standard(&body),
        })
        .collect();
    assert_eq!(
        prepare(
            SendMessageBatch {
                queue: &queue,
                entries: &large
            },
            &mut dst
        )
        .err(),
        Some(Error::Limit)
    );
    Ok(())
}
