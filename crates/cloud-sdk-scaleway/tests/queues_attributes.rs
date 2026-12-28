//! Queue setting constraints apply on input and when reading metadata.
#![cfg(feature = "queues")]

mod messaging_common;

use cloud_sdk_scaleway::{
    messaging::{Error, QueueArn, Region, Scope},
    queues::{
        AttributeName as A, CreateQueue, GetQueueAttributes, QueueSettings, QueueUrl, Redrive,
        SetQueueAttributes,
    },
};
use messaging_common::{OWNER, PROJECT, decode, prepare, scope};

fn queue() -> Result<QueueUrl, Error> {
    QueueUrl::parse(
        scope()?,
        &format!("https://sqs.mnq.fr-par.scaleway.com/{OWNER}/Work"),
    )
}

fn attr(name: &str, value: &str) -> String {
    format!("<Attribute><Name>{name}</Name><Value>{value}</Value></Attribute>")
}

#[test]
fn selectors_values_and_immutability() -> Result<(), Error> {
    let queue = queue()?;
    let mut dst = [0; 1024];
    let base = QueueSettings::default();
    for settings in [
        QueueSettings {
            fifo: Some(true),
            ..base
        },
        QueueSettings {
            content_based_deduplication: Some(false),
            ..base
        },
        QueueSettings {
            maximum_message_size: Some(1023),
            ..base
        },
        QueueSettings {
            maximum_message_size: Some(262_145),
            ..base
        },
        QueueSettings {
            message_retention_period: Some(59),
            ..base
        },
        QueueSettings {
            message_retention_period: Some(1_209_601),
            ..base
        },
        QueueSettings {
            receive_wait_seconds: Some(21),
            ..base
        },
        QueueSettings {
            visibility_timeout: Some(0),
            ..base
        },
        QueueSettings {
            visibility_timeout: Some(43_201),
            ..base
        },
        QueueSettings {
            redrive: Some(Redrive::Clear),
            ..base
        },
    ] {
        assert_eq!(
            prepare(
                CreateQueue {
                    name: "Work",
                    settings
                },
                &mut dst
            )
            .err(),
            Some(Error::Invalid)
        );
    }
    for settings in [
        base,
        QueueSettings {
            fifo: Some(false),
            ..base
        },
    ] {
        assert_eq!(
            prepare(
                SetQueueAttributes {
                    queue: &queue,
                    settings
                },
                &mut dst
            )
            .err(),
            Some(Error::Invalid)
        );
    }
    for name in ["Work.fifo", "", "a.b", "a+", "a\n"] {
        assert!(
            prepare(
                CreateQueue {
                    name,
                    settings: base
                },
                &mut dst
            )
            .is_err()
        );
    }
    assert!(
        prepare(
            GetQueueAttributes {
                queue: &queue,
                names: &[A::All, A::FifoQueue]
            },
            &mut dst
        )
        .is_err()
    );
    assert_eq!(
        prepare(
            GetQueueAttributes {
                queue: &queue,
                names: &[A::FifoQueue, A::FifoQueue]
            },
            &mut dst
        )
        .err(),
        Some(Error::Duplicate)
    );
    let selected = || GetQueueAttributes {
        queue: &queue,
        names: &[A::FifoQueue, A::VisibilityTimeout],
    };
    assert!(prepare(selected(), &mut dst)?.body().starts_with(b"Action=GetQueueAttributes&Version=2012-11-05&AttributeName.1=FifoQueue&AttributeName.2=VisibilityTimeout&"));
    let ok = attr("FifoQueue", "false");
    assert_eq!(decode(selected(), Some(&ok))?.fifo, Some(false));
    assert_eq!(
        decode(selected(), Some(&format!("{ok}{ok}"))).err(),
        Some(Error::Duplicate)
    );
    assert_eq!(
        decode(selected(), Some(&attr("QueueArn", "x"))).err(),
        Some(Error::Mismatch)
    );
    for (name, value) in [
        ("DelaySeconds", "0"),
        ("FifoQueue", "true"),
        ("FifoQueue", "1"),
        ("VisibilityTimeout", "0"),
        ("VisibilityTimeout", "+1"),
        ("QueueArn", &format!("arn:scw:sqs:fr-par:{OWNER}:Other")),
        ("All", ""),
        ("ContentBasedDeduplication", "true"),
        ("MaximumMessageSize", "42"),
    ] {
        assert!(
            decode(
                GetQueueAttributes {
                    queue: &queue,
                    names: &[A::All]
                },
                Some(&attr(name, value))
            )
            .is_err()
        );
    }
    Ok(())
}

#[test]
fn dead_letter_constraints_and_closed_json() -> Result<(), Error> {
    let queue = queue()?;
    let valid = format!("arn:scw:sqs:fr-par:{OWNER}:Dead");
    let other = Scope::new(Region::NlAms, PROJECT)?;
    for (arn, count) in [
        (QueueArn::parse(scope()?, &valid)?, 0),
        (QueueArn::parse(scope()?, &valid)?, 1001),
        (QueueArn::parse(scope()?, &format!("{valid}.fifo"))?, 2),
        (
            QueueArn::parse(scope()?, &valid.replace("Dead", "Work"))?,
            2,
        ),
        (
            QueueArn::parse(other, &valid.replace("fr-par", "nl-ams"))?,
            2,
        ),
    ] {
        let settings = QueueSettings {
            redrive: Some(Redrive::Set {
                dead_letter: &arn,
                max_receive_count: count,
            }),
            ..Default::default()
        };
        assert!(
            prepare(
                SetQueueAttributes {
                    queue: &queue,
                    settings
                },
                &mut [0; 1024]
            )
            .is_err()
        );
    }
    let policy = format!(r#"{{"deadLetterTargetArn":"{valid}","maxReceiveCount":2}}"#);
    for value in [
        "{}".to_owned(),
        "[]".to_owned(),
        policy.replace("Dead", "Work"),
        policy.replace("Dead", "Dead.fifo"),
        policy.replace("fr-par", "nl-ams"),
        policy.replace("maxReceiveCount", "unknown"),
        policy.replace(":2}", ":2.1}"),
        policy.replace(":2}", ":0}"),
        policy.replace(":2}", ":false}"),
        policy.replace(":2}", ":{}}"),
        policy.replace(":2}", ":2,\"maxReceiveCount\":3}"),
        policy.replace(":2}", ":2,\"extra\":1}"),
        format!("{policy}{policy}"),
    ] {
        let read = GetQueueAttributes {
            queue: &queue,
            names: &[A::RedrivePolicy],
        };
        assert!(decode(read, Some(&attr("RedrivePolicy", &value))).is_err());
    }
    Ok(())
}
