use super::super::streams::*;
use super::*;
use crate::identity::{Region, ResourceId, Zone};
use alloc::{format, string::String};

mod accounts;
mod catalog;
mod checks;
mod clusters;
mod credentials;
mod failures;

const K: &str = "/kafka/v1alpha1/regions/fr-par";
const N: &str = "/mnq/v1beta1/regions/fr-par";
const CLUSTER: &str = "33333333-3333-4333-8333-333333333333";
const PN: &str = "44444444-4444-4444-8444-444444444444";
const ENDPOINT: &str = "55555555-5555-4555-8555-555555555555";
const ACCOUNT: &str = "66666666-6666-4666-8666-666666666666";
const CRED: &str = "77777777-7777-4777-8777-777777777777";
const OTHER: &str = "88888888-8888-4888-8888-888888888888";
const USER: &str = "ingest.worker";
const NODE: &str = "KAFKA-DEV-S";
const INPUT: &str = "fixture-not-a-password";
const VERSION: &str = "4.0.0";
const BYTES: u64 = 20_000_000_000;

fn id(value: &'static str) -> ResourceId<'static> {
    ok(ResourceId::new(value))
}

fn cx() -> Case<'static> {
    Case {
        account: project(),
        locality: Locality::Regional(Region::FrPar),
        intent: Intent::default().sensitive(),
    }
}

fn review<O: Operation>(action: StreamAction<'_>) -> StreamReview<'_> {
    StreamReview::new::<O>(project(), Region::FrPar, action)
}

fn approved<'a>(review: &'a StreamReview<'a>) -> Case<'a> {
    Case {
        intent: cx().intent.streams(review),
        ..cx()
    }
}

fn plan<'a>(networks: &'a [ResourceId<'a>]) -> KafkaPlan<'a> {
    KafkaPlan {
        version: VERSION,
        node_type: NODE,
        brokers: 3,
        placement: KafkaPlacement::Multi,
        volume_type: "sbs_5k",
        bytes_per_broker: BYTES,
        volume_bounds: (10_000_000_000, 100_000_000_000, 1_000_000_000),
        storage_budget: 150_000_000_000,
        networks,
    }
}

fn page(name: &str, item: &str) -> String {
    format!(r#"{{"{name}":[{item}],"total_count":"1"}}"#)
}

fn endpoint() -> String {
    format!(
        r#"{{"id":"{ENDPOINT}","region":"fr-par","port":9093,"dns_records":["broker-1.kafka.fr-par.scw.cloud"],"private_network":{{"private_network_id":"{PN}"}},"srn":"srn://kafka.scw.eu/regions/fr-par/endpoints/{ENDPOINT}"}}"#
    )
}

fn cluster() -> String {
    format!(
        concat!(
            r#"{{"id":"{}","project_id":"{}","organization_id":"{}","region":"fr-par","name":"orders","status":"ready","#,
            r#""srn":"srn://kafka.scw.eu/regions/fr-par/clusters/{}","version":"4.0.0","tags":["env=dev","test"],"#,
            r#""node_type":"KAFKA-DEV-S","node_amount":3,"multi_az":{{}},"volume":{{"type":"sbs_5k","size_bytes":"20000000000"}},"#,
            r#""settings":[{{"name":"retention.ms","int_value":1000}}],"endpoints":[{}]}}"#
        ),
        CLUSTER,
        PROJECT,
        ORG,
        CLUSTER,
        endpoint()
    )
}

fn account() -> String {
    format!(
        r#"{{"id":"{ACCOUNT}","project_id":"{PROJECT}","region":"fr-par","name":"workers","endpoint":"nats://nats.mnq.fr-par.scaleway.com:4222"}}"#
    )
}

fn credential() -> String {
    format!(
        r#"{{"id":"{CRED}","nats_account_id":"{ACCOUNT}","region":"fr-par","name":"worker-1","checksum":"fixture"}}"#
    )
}
