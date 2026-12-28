//! Queue lifecycle, scope, attribute and dead-letter policy fixtures.
#![cfg(feature = "queues")]

mod messaging_common;

use cloud_sdk_scaleway::{
    messaging::{Action, Effect, Error, Intent, Operation, QueueArn, Region, Scope},
    queues::{
        AttributeName, CreateQueue, DeleteQueue, GetQueueAttributes, GetQueueUrl, ListQueues,
        PurgeQueue, QueueSettings, QueueUrl, Redrive, SetQueueAttributes,
    },
};
use messaging_common::{OWNER, PROJECT, decode, prepare, scope};

fn url(name: &str) -> String {
    format!("https://sqs.mnq.fr-par.scaleway.com/{OWNER}/{name}")
}

fn attr(name: &str, value: &str) -> String {
    format!("<Attribute><Name>{name}</Name><Value>{value}</Value></Attribute>")
}

#[test]
fn no_queue_url_substitution_before_or_after_delivery() -> Result<(), Error> {
    let canonical = url("Work");
    let queue = QueueUrl::parse(scope()?, &canonical)?;
    assert_eq!(queue.name(), "Work");
    assert_eq!(queue.scope(), scope()?);
    assert!(!queue.fifo());
    assert!(!format!("{queue:?}").contains(PROJECT));
    let other = Scope::new(Region::NlAms, PROJECT)?;
    let intent = Intent::new(other, Action::DeleteQueue, Effect::Destroy)?;
    assert_eq!(
        DeleteQueue { queue: &queue }
            .prepare(intent, &mut [0; 512])
            .err(),
        Some(Error::Scope)
    );
    for wrong in [
        canonical.replace("https:", "http:"),
        canonical.replace("fr-par", "nl-ams"),
        canonical.replace("sqs.", "sns."),
        canonical.replace("sqs.", "SQS."),
        canonical.replace(".com/", ".com.example/"),
        canonical.replace(".com/", ".com:443/"),
        canonical.replace(".com/", ".com./"),
        canonical.replace(".com/", ".com@other.example/"),
        canonical.replace(".com/", ".com//"),
        canonical.replace("project-", ""),
        canonical.replace("11111111", "21111111"),
        canonical.replace("/Work", "/../Work"),
        url("Work/"),
        url("Work.fifo.fifo"),
        url("%57ork"),
        url("Work?query=1"),
        url("Work#fragment"),
        url("Work%2Fchild"),
        url("Work\\child"),
        url(".fifo"),
        url(""),
        url(&"x".repeat(81)),
    ] {
        assert!(QueueUrl::parse(scope()?, &wrong).is_err());
        let reply = format!("<QueueUrl>{wrong}</QueueUrl>");
        assert!(
            decode(
                GetQueueUrl {
                    name: "Work",
                    owner: None
                },
                Some(&reply)
            )
            .is_err()
        );
        assert!(decode(ListQueues { prefix: None }, Some(&reply)).is_err());
    }
    assert_eq!(
        decode(
            GetQueueUrl {
                name: "work",
                owner: None
            },
            Some(&format!("<QueueUrl>{canonical}</QueueUrl>"))
        )
        .err(),
        Some(Error::Mismatch)
    );
    assert_eq!(
        prepare(
            GetQueueUrl {
                name: "Work",
                owner: Some(PROJECT)
            },
            &mut [0; 512]
        )
        .err(),
        Some(Error::Scope)
    );
    Ok(())
}

#[test]
fn lifecycle_and_prefix_bound_lists() -> Result<(), Error> {
    let mut dst = [0; 1024];
    let create = || CreateQueue {
        name: "Work",
        settings: QueueSettings::default(),
    };
    assert_eq!(
        prepare(create(), &mut dst)?.body(),
        b"Action=CreateQueue&Version=2012-11-05&QueueName=Work"
    );
    let first = format!("<QueueUrl>{}</QueueUrl>", url("Work"));
    let queue = decode(create(), Some(&first))?;
    assert_eq!(queue.as_str(), url("Work"));
    let lookup = || GetQueueUrl {
        name: "Work",
        owner: Some(OWNER),
    };
    assert_eq!(
        prepare(lookup(), &mut dst)?.body(),
        format!(
            "Action=GetQueueUrl&Version=2012-11-05&QueueName=Work&QueueOwnerAWSAccountId={OWNER}"
        )
        .as_bytes()
    );
    assert_eq!(decode(lookup(), Some(&first))?, queue);
    let list = || ListQueues {
        prefix: Some("Work"),
    };
    let oversized = ListQueues {
        prefix: Some(&"x".repeat(81)),
    };
    assert_eq!(prepare(oversized, &mut dst).err(), Some(Error::Limit));
    assert_eq!(
        prepare(list(), &mut dst)?.body(),
        b"Action=ListQueues&Version=2012-11-05&QueueNamePrefix=Work"
    );
    let queues = decode(
        list(),
        Some(&format!(
            "{first}<QueueUrl>{}</QueueUrl>",
            url("Work_2.fifo")
        )),
    )?;
    assert_eq!(queues.len(), 2);
    assert_eq!(queues.first(), Some(&queue));
    assert_eq!(
        decode(list(), Some(&format!("{first}{first}"))).err(),
        Some(Error::Duplicate)
    );
    assert_eq!(
        decode(
            ListQueues {
                prefix: Some("ABC")
            },
            Some(&first)
        )
        .err(),
        Some(Error::Mismatch)
    );
    assert!(decode(list(), Some("<NextToken>foo</NextToken>")).is_err());
    let suffix = format!("&QueueUrl=https%3A%2F%2Fsqs.mnq.fr-par.scaleway.com%2F{OWNER}%2FWork");
    assert_eq!(
        prepare(PurgeQueue { queue: &queue }, &mut dst)?.body(),
        format!("Action=PurgeQueue&Version=2012-11-05{suffix}").as_bytes()
    );
    assert_eq!(
        prepare(DeleteQueue { queue: &queue }, &mut dst)?.body(),
        format!("Action=DeleteQueue&Version=2012-11-05{suffix}").as_bytes()
    );
    assert!(decode(PurgeQueue { queue: &queue }, Some("")).is_err());
    decode(PurgeQueue { queue: &queue }, None)?;
    decode(DeleteQueue { queue: &queue }, None)?;
    Ok(())
}

#[test]
fn fifo_create_settings_and_checked_metadata() -> Result<(), Error> {
    let mut dst = [0; 2048];
    let arn = format!("arn:scw:sqs:fr-par:{OWNER}:Dead.fifo");
    let dlq = QueueArn::parse(scope()?, &arn)?;
    let settings = QueueSettings {
        fifo: Some(true),
        content_based_deduplication: Some(true),
        maximum_message_size: Some(262_144),
        message_retention_period: Some(1_209_600),
        receive_wait_seconds: Some(20),
        visibility_timeout: Some(43_200),
        redrive: Some(Redrive::Set {
            dead_letter: &dlq,
            max_receive_count: 1000,
        }),
    };
    let create = || CreateQueue {
        name: "Work.fifo",
        settings,
    };
    let expected = format!(
        concat!(
            "Action=CreateQueue&Version=2012-11-05",
            "&Attribute.1.Name=FifoQueue&Attribute.1.Value=true",
            "&Attribute.2.Name=ContentBasedDeduplication&Attribute.2.Value=true",
            "&Attribute.3.Name=MaximumMessageSize&Attribute.3.Value=262144",
            "&Attribute.4.Name=MessageRetentionPeriod&Attribute.4.Value=1209600",
            "&Attribute.5.Name=ReceiveMessageWaitTimeSeconds&Attribute.5.Value=20",
            "&Attribute.6.Name=VisibilityTimeout&Attribute.6.Value=43200",
            "&Attribute.7.Name=RedrivePolicy&Attribute.7.Value=%7B%22deadLetterTargetArn%22%3A%22arn%3Ascw%3Asqs%3Afr-par%3A{}%3ADead.fifo%22%2C%22maxReceiveCount%22%3A1000%7D",
            "&QueueName=Work.fifo"
        ),
        OWNER
    );
    assert_eq!(prepare(create(), &mut dst)?.body(), expected.as_bytes());
    let queue = decode(
        create(),
        Some(&format!("<QueueUrl>{}</QueueUrl>", url("Work.fifo"))),
    )?;
    let read = || GetQueueAttributes {
        queue: &queue,
        names: &[AttributeName::All],
    };
    let body = prepare(read(), &mut dst)?;
    assert!(body.body().starts_with(
        b"Action=GetQueueAttributes&Version=2012-11-05&AttributeName.1=All&QueueUrl="
    ));
    drop(body);
    let policy = format!(
        "{{&quot;maxReceiveCount&quot;:&quot;1000&quot;,&quot;deadLetterTargetArn&quot;:&quot;{arn}&quot;}}"
    );
    let attrs = [
        attr("ApproximateNumberOfMessages", "23"),
        attr("ApproximateNumberOfMessagesNotVisible", "11"),
        attr("ContentBasedDeduplication", "true"),
        attr("CreatedTimestamp", "1692251001"),
        attr("FifoQueue", "true"),
        attr("MaximumMessageSize", "262144"),
        attr("MessageRetentionPeriod", "1209600"),
        attr("QueueArn", &arn.replace("Dead", "Work")),
        attr("ReceiveMessageWaitTimeSeconds", "20"),
        attr("RedrivePolicy", &policy),
        attr("VisibilityTimeout", "43200"),
    ]
    .concat();
    let data = decode(read(), Some(&attrs))?;
    assert_eq!(data.approximate_messages, Some(23));
    assert_eq!(data.approximate_not_visible, Some(11));
    assert_eq!(data.content_based_deduplication, Some(true));
    assert_eq!(data.created_timestamp, Some(1_692_251_001));
    assert_eq!(data.fifo, Some(true));
    assert_eq!(data.maximum_message_size, Some(262_144));
    assert_eq!(data.message_retention_period, Some(1_209_600));
    assert_eq!(data.arn.ok_or(Error::Response)?.name(), "Work.fifo");
    assert_eq!(data.receive_wait_seconds, Some(20));
    let checked = data.redrive.ok_or(Error::Response)?;
    assert_eq!(checked.dead_letter, dlq);
    assert_eq!(checked.max_receive_count, 1000);
    assert_eq!(
        data.visibility_timeout.ok_or(Error::Response)?.seconds(),
        43_200
    );
    let clear = || SetQueueAttributes {
        queue: &queue,
        settings: QueueSettings {
            redrive: Some(Redrive::Clear),
            ..Default::default()
        },
    };
    assert!(prepare(clear(), &mut dst)?.body().starts_with(b"Action=SetQueueAttributes&Version=2012-11-05&Attribute.1.Name=RedrivePolicy&Attribute.1.Value=&QueueUrl="));
    decode(clear(), None)?;
    assert!(
        decode(read(), Some(&attr("RedrivePolicy", "")))?
            .redrive
            .is_none()
    );
    let numeric = format!(r#"{{"deadLetterTargetArn":"{arn}","maxReceiveCount":3}}"#);
    assert_eq!(
        decode(read(), Some(&attr("RedrivePolicy", &numeric)))?
            .redrive
            .ok_or(Error::Response)?
            .max_receive_count,
        3
    );
    Ok(())
}
