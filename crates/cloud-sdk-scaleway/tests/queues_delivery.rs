//! Long polling, selector bounds, receipt secrecy and visibility effects.
#![cfg(feature = "queues")]

mod messaging_common;

use cloud_sdk_scaleway::{
    messaging::{Entry, Error, Outcome},
    queues::{
        AttributeName, ChangeMessageVisibility, ChangeMessageVisibilityBatch, DeleteMessage,
        DeleteMessageBatch, GetQueueAttributes, MessageField, QueueUrl, Receipt, ReceiveMessage,
        ReceivedValue, Visibility, VisibilityChange,
    },
};
use messaging_common::{OWNER, decode, prepare, scope};

fn queue(name: &str) -> Result<QueueUrl, Error> {
    QueueUrl::parse(
        scope()?,
        &format!("https://sqs.mnq.fr-par.scaleway.com/{OWNER}/{name}"),
    )
}

fn receive(queue: &QueueUrl) -> ReceiveMessage<'_> {
    ReceiveMessage {
        queue,
        system: &[MessageField::All],
        attributes: &["blob", "meta.*"],
        max_messages: Some(10),
        wait_seconds: Some(20),
    }
}

fn message(extra: &str) -> String {
    format!(
        "<Message><MessageId>id-1</MessageId><Body>private &amp; text</Body><ReceiptHandle>private+handle/=</ReceiptHandle><MD5OfBody>0123456789abcdef0123456789abcdef</MD5OfBody>{extra}</Message>"
    )
}

fn attr(name: &str, value: &str) -> String {
    format!("<Attribute><Name>{name}</Name><Value>{value}</Value></Attribute>")
}

#[test]
fn long_poll_handles_empty_and_scoped_messages() -> Result<(), Error> {
    let queue = queue("Work.fifo")?;
    let mut dst = [0; 1024];
    let request = prepare(receive(&queue), &mut dst)?;
    assert_eq!(request.wait_time_seconds(), Some(20));
    assert_eq!(request.body(),format!(concat!(
        "Action=ReceiveMessage&Version=2012-11-05&AttributeName.1=All&MaxNumberOfMessages=10",
        "&MessageAttributeName.1=blob&MessageAttributeName.2=meta.%2A",
        "&QueueUrl=https%3A%2F%2Fsqs.mnq.fr-par.scaleway.com%2F{}%2FWork.fifo&WaitTimeSeconds=20"
    ),OWNER).as_bytes());
    drop(request);
    assert!(decode(receive(&queue), Some(""))?.is_empty());
    let attrs = [
        attr("ApproximateReceiveCount", "2"),
        attr("MessageDeduplicationId", "private-id"),
        attr("SenderId", "sender"),
        attr("SequenceNumber", "128"),
        attr("SentTimestamp", "1760077233000"),
    ]
    .concat();
    let extra = format!(
        concat!(
            "{}<MD5OfMessageAttributes>0123456789abcdef0123456789abcdef</MD5OfMessageAttributes>",
            "<MessageAttribute><Name>blob</Name><Value><BinaryValue>AQ==</BinaryValue><DataType>Binary</DataType></Value></MessageAttribute>",
            "<MessageAttribute><Name>meta.num</Name><Value><DataType>Number.int</DataType><StringValue>3</StringValue></Value></MessageAttribute>",
            "<MessageAttribute><Name>meta.kind</Name><Value><StringValue>private-kind</StringValue><DataType>String</DataType></Value></MessageAttribute>"
        ),
        attrs
    );
    let response = decode(receive(&queue), Some(&message(&extra)))?;
    assert!(!format!("{response:?}").contains("private"));
    let delivery = response.first().ok_or(Error::Response)?;
    let item = delivery.message.as_ref().map_err(|_| Error::Response)?;
    assert!(item.body.with_text(|v| v == "private & text"));
    assert!(delivery.receipt.with_handle(|v| v == "private+handle/="));
    assert!(item.message_id.with_text(|v| v == "id-1"));
    assert!(item.attributes_md5.is_some());
    assert_eq!(item.system.sequence_number, Some(128));
    assert_eq!(item.system.approximate_receive_count, Some(2));
    assert_eq!(item.system.sent_timestamp, Some(1_760_077_233_000));
    assert!(
        item.system
            .sender_id
            .as_ref()
            .is_some_and(|s| s.with_text(|v| v == "sender"))
    );
    assert!(
        item.system
            .deduplication_id
            .as_ref()
            .is_some_and(|s| s.with_text(|v| v == "private-id"))
    );
    let [blob, num, kind] = item.attributes.as_slice() else {
        return Err(Error::Response);
    };
    assert!(matches!(&blob.value, ReceivedValue::BinaryBase64(s) if s.with_text(|v|v=="AQ==")));
    assert!(matches!(&num.value, ReceivedValue::Number(s) if s.with_text(|v|v=="3")));
    assert!(
        num.label
            .as_ref()
            .is_some_and(|s| s.with_text(|v| v == "int"))
    );
    assert!(matches!(&kind.value, ReceivedValue::String(s) if s.with_text(|v|v=="private-kind")));
    let delete = || DeleteMessage {
        queue: &queue,
        receipt: &delivery.receipt,
    };
    let prepared = prepare(delete(), &mut dst)?;
    assert!(
        prepared
            .body()
            .ends_with(b"&ReceiptHandle=private%2Bhandle%2F%3D")
    );
    assert!(!format!("{prepared:?}").contains("private"));
    drop(prepared);
    decode(delete(), None)?;
    Ok(())
}

#[test]
fn receive_rejects_unsolicited_and_conflicting_attributes() -> Result<(), Error> {
    let queue = queue("Work")?;
    let mut dst = [0; 1024];
    for input in [
        ReceiveMessage {
            wait_seconds: Some(21),
            ..receive(&queue)
        },
        ReceiveMessage {
            max_messages: Some(0),
            ..receive(&queue)
        },
        ReceiveMessage {
            max_messages: Some(11),
            ..receive(&queue)
        },
        ReceiveMessage {
            attributes: &["All", "other"],
            ..receive(&queue)
        },
        ReceiveMessage {
            attributes: &["meta", "meta"],
            ..receive(&queue)
        },
        ReceiveMessage {
            attributes: &["a*"],
            ..receive(&queue)
        },
        ReceiveMessage {
            system: &[MessageField::All, MessageField::SenderId],
            ..receive(&queue)
        },
    ] {
        assert!(prepare(input, &mut dst).is_err());
    }
    let xml = message("");
    assert_eq!(
        decode(receive(&queue), Some(&xml.repeat(2))).err(),
        Some(Error::Duplicate)
    );
    let one = ReceiveMessage {
        max_messages: None,
        ..receive(&queue)
    };
    assert_eq!(
        decode(one, Some(&xml.repeat(2))).err(),
        Some(Error::Mismatch)
    );
    let custom = "<MessageAttribute><Name>blob</Name><Value><DataType>Binary</DataType><BinaryValue>AQ==</BinaryValue></Value></MessageAttribute>";
    for extra in [
        attr("MessageGroupId", "no"),
        attr("SequenceNumber", "9"),
        attr("ApproximateReceiveCount", "0"),
        attr("SenderId", "a").repeat(2),
        custom.replace("blob", "other"),
        custom.replace("AQ==", "AZ=="),
        custom.replace("BinaryValue", "StringValue"),
        custom.repeat(2),
        custom.replace("</Value>", "<StringValue>x</StringValue></Value>"),
    ] {
        let deliveries = decode(receive(&queue), Some(&message(&extra)))?;
        assert!(deliveries.first().ok_or(Error::Response)?.message.is_err());
    }
    Ok(())
}

#[test]
fn rejected_payload_does_not_discard_receipts_or_neighboring_messages() -> Result<(), Error> {
    let queue = queue("Work")?;
    let bad = message(concat!(
        "<MessageAttribute><Name>meta.num</Name><Value><DataType>Number</DataType>",
        "<StringValue>007</StringValue></Value></MessageAttribute>"
    ));
    let good = message("").replace("private+handle/=", "other");
    let missing = message("")
        .replace("<Body>private &amp; text</Body>", "")
        .replace("private+handle/=", "missing");
    let deliveries = decode(receive(&queue), Some(&format!("{bad}{good}{missing}")))?;
    assert!(!format!("{deliveries:?}").contains("private"));
    let [first, second, third] = deliveries.as_slice() else {
        return Err(Error::Response);
    };
    assert!(matches!(first.message, Err(Error::Invalid)));
    assert!(second.message.is_ok());
    assert!(second.receipt.with_handle(|v| v == "other"));
    assert!(matches!(third.message, Err(Error::Response)));
    let mut dst = [0; 512];
    let delete = DeleteMessage {
        queue: &queue,
        receipt: &first.receipt,
    };
    assert!(
        prepare(delete, &mut dst)?
            .body()
            .ends_with(b"&ReceiptHandle=private%2Bhandle%2F%3D")
    );
    assert_eq!(
        decode(receive(&queue), Some(&bad.repeat(2))).err(),
        Some(Error::Duplicate)
    );
    assert!(decode(receive(&queue), Some(&bad.replace("private+handle/=", ""))).is_err());
    Ok(())
}

#[test]
fn visibility_requires_bound_receipt_and_observed_timeout() -> Result<(), Error> {
    let source = queue("Work")?;
    let other = queue("Other")?;
    let first = Receipt::from_handle(&source, "handle1")?;
    let second = Receipt::from_handle(&other, "handle2")?;
    for bad in ["", "a b", "a\n", &"x".repeat(4097)] {
        assert!(Receipt::from_handle(&source, bad).is_err());
    }
    let mut dst = [0; 1024];
    assert_eq!(
        prepare(
            DeleteMessage {
                queue: &source,
                receipt: &second
            },
            &mut dst
        )
        .err(),
        Some(Error::Mismatch)
    );
    let observation = decode(
        GetQueueAttributes {
            queue: &source,
            names: &[AttributeName::VisibilityTimeout],
        },
        Some(&attr("VisibilityTimeout", "30")),
    )?;
    let observed = observation.visibility_timeout.ok_or(Error::Response)?;
    let current = Visibility::Current(&observed);
    let wrong = ChangeMessageVisibility {
        queue: &other,
        receipt: &second,
        visibility: current,
    };
    assert_eq!(prepare(wrong, &mut dst).err(), Some(Error::Mismatch));
    for (visibility, seconds) in [(current, "30"), (Visibility::Release, "0")] {
        let change = || ChangeMessageVisibility {
            queue: &source,
            receipt: &first,
            visibility,
        };
        let suffix = format!("&ReceiptHandle=handle1&VisibilityTimeout={seconds}");
        assert!(
            prepare(change(), &mut dst)?
                .body()
                .ends_with(suffix.as_bytes())
        );
        decode(change(), None)?;
    }
    Ok(())
}

#[test]
fn batch_receipts_and_partial_failures() -> Result<(), Error> {
    let queue = queue("Work")?;
    let first = Receipt::from_handle(&queue, "handle1")?;
    let second = Receipt::from_handle(&queue, "handle2")?;
    let mut dst = [0; 1024];
    let entries = [
        Entry {
            id: "1",
            value: &first,
        },
        Entry {
            id: "2",
            value: &second,
        },
    ];
    let delete = || DeleteMessageBatch {
        queue: &queue,
        entries: &entries,
    };
    assert!(prepare(delete(),&mut dst)?.body().starts_with(concat!(
        "Action=DeleteMessageBatch&Version=2012-11-05&DeleteMessageBatchRequestEntry.1.Id=1&DeleteMessageBatchRequestEntry.1.ReceiptHandle=handle1",
        "&DeleteMessageBatchRequestEntry.2.Id=2&DeleteMessageBatchRequestEntry.2.ReceiptHandle=handle2&QueueUrl="
    ).as_bytes()));
    let failure = "<BatchResultErrorEntry><Id>2</Id><Code>InternalError</Code><SenderFault>false</SenderFault></BatchResultErrorEntry>";
    let results = format!(
        "<DeleteMessageBatchResultEntry><Id>1</Id></DeleteMessageBatchResultEntry>{failure}"
    );
    let batch = decode(delete(), Some(&results))?;
    assert!(matches!(batch.get("1"), Some(Outcome::Success(()))));
    assert!(
        matches!(batch.get("2"),Some(Outcome::Failed(error)) if !error.sender_fault && error.message.is_none())
    );
    let duplicates = [
        Entry {
            id: "1",
            value: &first,
        },
        Entry {
            id: "2",
            value: &first,
        },
    ];
    assert_eq!(
        prepare(
            DeleteMessageBatch {
                queue: &queue,
                entries: &duplicates
            },
            &mut dst
        )
        .err(),
        Some(Error::Duplicate)
    );
    let changes = [
        Entry {
            id: "1",
            value: VisibilityChange {
                receipt: &first,
                visibility: Some(Visibility::Release),
            },
        },
        Entry {
            id: "2",
            value: VisibilityChange {
                receipt: &second,
                visibility: None,
            },
        },
    ];
    let change = || ChangeMessageVisibilityBatch {
        queue: &queue,
        entries: &changes,
    };
    assert!(prepare(change(),&mut dst)?.body().starts_with(concat!(
        "Action=ChangeMessageVisibilityBatch&Version=2012-11-05",
        "&ChangeMessageVisibilityBatchRequestEntry.1.Id=1&ChangeMessageVisibilityBatchRequestEntry.1.ReceiptHandle=handle1",
        "&ChangeMessageVisibilityBatchRequestEntry.1.VisibilityTimeout=0",
        "&ChangeMessageVisibilityBatchRequestEntry.2.Id=2&ChangeMessageVisibilityBatchRequestEntry.2.ReceiptHandle=handle2&QueueUrl="
    ).as_bytes()));
    assert!(
        !decode(
            change(),
            Some(&results.replace("DeleteMessage", "ChangeMessageVisibility"))
        )?
        .all_succeeded()
    );
    let both = "<ChangeMessageVisibilityBatchResultEntry><Id>2</Id></ChangeMessageVisibilityBatchResultEntry><ChangeMessageVisibilityBatchResultEntry><Id>1</Id></ChangeMessageVisibilityBatchResultEntry>";
    assert!(decode(change(), Some(both))?.all_succeeded());
    assert!(decode(change(), Some(failure)).is_err());
    Ok(())
}
