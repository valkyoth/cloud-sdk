use super::super::k8s::v1::api::*;
use super::*;
use crate::identity::{Region, ResourceId, Zone};
use alloc::{format, string::String};

mod access;
mod checks;
mod clusters;
mod files;
mod lifecycle;
mod limits;
mod pools;

const ROOT: &str = "/k8s/v1/regions/fr-par";
const CLUSTER: &str = "33333333-3333-4333-8333-333333333333";
const POOL: &str = "44444444-4444-4444-8444-444444444444";
const NODE: &str = "55555555-5555-4555-8555-555555555555";
const ACL: &str = "66666666-6666-4666-8666-666666666666";
const NETWORK: &str = "77777777-7777-4777-8777-777777777777";
const GROUP: &str = "88888888-8888-4888-8888-888888888888";
const TYPE: &str = "DEV1-M";

fn cx() -> Case<'static> {
    Case {
        account: project(),
        locality: Locality::Regional(Region::FrPar),
        intent: Intent::default().sensitive(),
    }
}

fn id(value: &'static str) -> ResourceId<'static> {
    ok(ResourceId::new(value))
}

fn review<O: Operation>() -> KubeReview<'static> {
    KubeReview::new::<O>(
        ok(ProjectId::new(PROJECT)),
        Region::FrPar,
        Some(id(CLUSTER)),
    )
}

fn new_cluster() -> KubeReview<'static> {
    KubeReview::new::<CreateCluster>(ok(ProjectId::new(PROJECT)), Region::FrPar, None)
        .offer("kapsule", 150, 0)
        .release("1.31.2", "cilium")
}

fn approved<'a>(review: &'a KubeReview<'a>) -> Case<'a> {
    Case {
        intent: cx().intent.kubernetes(review),
        ..cx()
    }
}

fn cluster() -> String {
    format!(
        r#"{{"id":"{CLUSTER}","srn":"srn://k8s.scw.eu/regions/fr-par/clusters/{CLUSTER}","name":"edge","type":"kapsule","version":"1.31.2","cni":"cilium","region":"fr-par","project_id":"{PROJECT}","organization_id":"{ORG}","status":"ready","private_network_id":"{NETWORK}","acl_available":true}}"#
    )
}

fn pool() -> String {
    format!(
        r#"{{"id":"{POOL}","cluster_id":"{CLUSTER}","region":"fr-par","zone":"fr-par-1","name":"workers","node_type":"{TYPE}","status":"ready","size":3,"version":"1.31.2","autoscaling":false,"autohealing":true,"public_ip_disabled":false}}"#
    )
}

fn page(collection: &str, value: &str) -> String {
    format!(r#"{{"{collection}":[{value}],"total_count":"1"}}"#)
}
