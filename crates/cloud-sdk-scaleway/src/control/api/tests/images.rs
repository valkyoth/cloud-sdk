use super::*;
use crate::control::api::{
    artifactregistry::v1alpha1::api as ar,
    images::{
        RegistryBinding as Binding, RegistryChange as Change, RegistryQuota as Quota,
        RegistryReview as Review, RegistryTarget as Target, RegistryVisibility as Visibility,
    },
    registry::v1::api as cr,
};
use crate::identity::{Region, ResourceId};
use alloc::{format, string::String};

mod artifact;
mod container;
mod dispatch;
mod request;
mod response;

const CR: &str = "/registry/v1/regions/fr-par";
const AR: &str = "/artifact-registry/v1alpha1/regions/it-mil";
const NS: &str = "33333333-3333-4333-8333-333333333333";
const IMAGE: &str = "44444444-4444-4444-8444-444444444444";
const TAG: &str = "55555555-5555-4555-8555-555555555555";
const REG: &str = "66666666-6666-4666-8666-666666666666";
const REPO: &str = "77777777-7777-4777-8777-777777777777";
const ART: &str = "88888888-8888-4888-8888-888888888888";
const KEY: &str = "99999999-9999-4999-8999-999999999999";
const NEXT: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const DIGEST: &str = "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const SLOT: Quota = Quota {
    used: 0,
    maximum: 1,
};

fn id(s: &'static str) -> ResourceId<'static> {
    ok(ResourceId::new(s))
}

fn image() -> Target<'static> {
    Target::Image {
        namespace: id(NS),
        image: id(IMAGE),
    }
}
fn tag() -> Target<'static> {
    Target::Tag {
        namespace: id(NS),
        image: id(IMAGE),
        tag: id(TAG),
    }
}
fn namespace() -> Target<'static> {
    Target::ArtifactNamespace {
        registry: id(REG),
        namespace: id(NS),
    }
}
fn repository() -> Target<'static> {
    Target::Repository {
        registry: id(REG),
        namespace: id(NS),
        repository: id(REPO),
    }
}
fn artifact() -> Target<'static> {
    Target::Artifact {
        registry: id(REG),
        namespace: id(NS),
        repository: id(REPO),
        artifact: id(ART),
    }
}

fn paris(target: Target<'_>) -> Binding<'_> {
    Binding {
        account: project(),
        region: Region::FrPar,
        target,
    }
}

fn milan(target: Target<'_>) -> Binding<'_> {
    Binding {
        account: project(),
        region: Region::ItMil,
        target,
    }
}

fn container<'a>(binding: &'a Binding<'a>, change: Change<'a>) -> Case<'a> {
    Case {
        account: project(),
        locality: Locality::Regional(Region::FrPar),
        intent: Intent::default().registry(Review::container(binding).change(change)),
    }
}

fn physical<'a>(binding: &'a Binding<'a>, change: Change<'a>) -> Case<'a> {
    Case {
        account: project(),
        locality: Locality::Regional(Region::ItMil),
        intent: Intent::default()
            .experimental()
            .registry(Review::eligible_artifacts(binding).change(change)),
    }
}

fn page(collection: &str, item: &str) -> String {
    format!(r#"{{"{collection}":[{item}],"total_count":1}}"#)
}

fn one<O: Operation>(response: ControlResponse<O>) {
    assert_eq!(response.page().map(Page::count), Some(1));
    assert_eq!(response.page().and_then(Page::total), Some(1));
}

fn container_namespace(public: bool) -> String {
    format!(
        r#"{{"id":"{NS}","name":"demo","organization_id":"{ORG}","project_id":"{PROJECT}","region":"fr-par","endpoint":"rg.fr-par.scw.cloud/demo","is_public":{public},"status":"ready","image_count":1,"size":12}}"#
    )
}
fn container_image(visibility: &str) -> String {
    format!(
        r#"{{"id":"{IMAGE}","namespace_id":"{NS}","region":"fr-par","name":"app/tools","visibility":"{visibility}","status":"ready","size":12,"tags":["one","two"]}}"#
    )
}
fn container_tag() -> String {
    format!(
        r#"{{"id":"{TAG}","image_id":"{IMAGE}","region":"fr-par","name":"latest","digest":"{DIGEST}","status":"ready"}}"#
    )
}
fn registry_item() -> String {
    format!(
        r#"{{"id":"{REG}","name":"build","organization_id":"{ORG}","project_id":"{PROJECT}","region":"it-mil","hostname":"build.example.invalid","default_kms_key_id":"{KEY}","size":18446744073709551615,"status":"future_status","created_at":null}}"#
    )
}
fn physical_namespace() -> String {
    format!(
        r#"{{"id":"{NS}","registry_id":"{REG}","region":"it-mil","name":"work","kms_key_id":"{KEY}","size":42}}"#
    )
}
fn repository_item() -> String {
    format!(
        r#"{{"id":"{REPO}","namespace_id":"{NS}","region":"it-mil","name":"lib","status":"ready","size":42}}"#
    )
}
fn artifact_item(tags: &str) -> String {
    format!(
        r#"{{"id":"{ART}","repository_id":"{REPO}","region":"it-mil","name":"work/lib/v2","digest":"{DIGEST}","size":42,"tags":{tags}}}"#
    )
}
