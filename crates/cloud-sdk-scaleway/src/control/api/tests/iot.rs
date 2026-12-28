use super::*;
use crate::control::{iot::v1::api::*, iot_review::*};
use crate::identity::{BucketName, Region, ResourceId, ResourceName};
use alloc::{format, string::String};

mod devices;
mod failures;
mod hubs;
mod metrics;
mod networks;
mod routes;
mod twins;

const BASE: &str = "/iot/v1/regions/fr-par";
const HUB: &str = "33333333-3333-4333-8333-333333333333";
const DEVICE: &str = "44444444-4444-4444-8444-444444444444";
const ROUTE: &str = "55555555-5555-4555-8555-555555555555";
const NETWORK: &str = "66666666-6666-4666-8666-666666666666";
const OTHER: &str = "77777777-7777-4777-8777-777777777777";
// Framing fixtures with short synthetic contents, not certificates or keys.
const CRT: &str = "-----BEGIN CERTIFICATE-----\nQUJD\n-----END CERTIFICATE-----";
const PROOF: &str = "-----BEGIN CERTIFICATE-----\nREVG\n-----END CERTIFICATE-----";
const CRT_JSON: &str = r#""-----BEGIN CERTIFICATE-----\nQUJD\n-----END CERTIFICATE-----""#;
const PROOF_JSON: &str = r#""-----BEGIN CERTIFICATE-----\nREVG\n-----END CERTIFICATE-----""#;
const KEY_JSON: &str = r#""-----BEGIN PRIVATE KEY-----\nRklYVFVSRQ==\n-----END PRIVATE KEY-----""#;

fn id(v: &'static str) -> ResourceId<'static> {
    ok(ResourceId::new(v))
}

fn review<O: Operation>(action: Action<'_>, credentials: Credentials) -> Review<'_> {
    let parent = (!matches!(action, Action::Hubs | Action::CreateHub(_))).then(|| id(HUB));
    Review::new::<O>(project(), Region::FrPar, parent, action, credentials)
}

fn cx<'a>(r: &'a Review<'a>) -> Case<'a> {
    Case {
        intent: Intent::default().sensitive().iot(r),
        locality: Locality::Regional(Region::FrPar),
        account: project(),
    }
}

fn approved<O: Operation>(action: Action<'_>) -> Review<'_> {
    review::<O>(action, Credentials::None)
}

fn page(field: &str, value: &str) -> String {
    format!(r#"{{"total_count":1,"{field}":[{value}]}}"#)
}

fn hub() -> String {
    format!(
        concat!(
            r#"{{"id":"{}","srn":"srn://iot-hub.scw.eu/regions/fr-par/hubs/{}","region":"fr-par","#,
            r#""project_id":"{}","organization_id":"{}","name":"sensors","enabled":true,"status":"ready","#,
            r#""product_plan":"plan_dedicated","endpoint":"iot.fr-par.scw.cloud","device_count":4,"connected_device_count":2,"#,
            r#""disable_events":false,"events_topic_prefix":"$SCW/events","has_custom_ca":false,"enable_device_auto_provisioning":false}}"#
        ),
        HUB, HUB, PROJECT, ORG
    )
}

fn read_hub(v: &str) -> Result<ControlResponse<GetHub>> {
    Ok(cx(&approved::<GetHub>(Action::InspectHub)).exchange(
        GetHub::request(HUB)?,
        Method::Get,
        &format!("{BASE}/hubs/{HUB}"),
        None,
        v,
    ))
}

fn read_device(v: &str) -> Result<ControlResponse<GetDevice>> {
    Ok(
        cx(&approved::<GetDevice>(Action::InspectDevice(id(DEVICE)))).exchange(
            GetDevice::request(DEVICE)?,
            Method::Get,
            &format!("{BASE}/devices/{DEVICE}"),
            None,
            v,
        ),
    )
}
