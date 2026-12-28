use super::super::monitoring::*;
use super::*;
use crate::control::{
    cockpit::v1::{global as g, regional as r},
    dataviz::v1alpha1::api as d,
};
use crate::identity::{Region, ResourceId, ResourceName};
use alloc::{format, string::String};
mod access;
mod alerts;
mod deployments;
mod exports;
mod failures;
mod global;
mod rules;
mod sources;
mod tokens;

const SOURCE: &str = "33333333-3333-4333-8333-333333333333";
const OTHER: &str = "44444444-4444-4444-8444-444444444444";
const MANAGER: &str = "55555555-5555-4555-8555-555555555555";
const RULE: &str = "66666666-6666-4666-8666-666666666666";
const EXPORT: &str = "77777777-7777-4777-8777-777777777777";
const DV: &str = "88888888-8888-4888-8888-888888888888";
const PN: &str = "99999999-9999-4999-8999-999999999999";
const ENDPOINT: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const CERT: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
const R: &str = "/cockpit/v1/regions/fr-par";
const D: &str = "/dataviz/v1alpha1/regions/fr-par";
const PARIS: Locality = Locality::Regional(Region::FrPar);

fn id(v: &'static str) -> ResourceId<'static> {
    ok(ResourceId::new(v))
}

fn review<O: Operation>(action: Action<'_>) -> Review<'_> {
    Review::new::<O>(project(), PARIS, action)
}

fn cx<'a>(review: &'a Review<'a>) -> Case<'a> {
    Case {
        account: project(),
        locality: PARIS,
        intent: Intent::default().sensitive().monitoring(review),
    }
}

fn alpha<'a>(review: &'a Review<'a>) -> Case<'a> {
    let c = cx(review);
    Case {
        intent: c.intent.experimental(),
        ..c
    }
}

fn page(key: &str, row: &str) -> String {
    format!(r#"{{"{key}":[{row}],"total_count":"1"}}"#)
}

fn data_source(origin: &str) -> String {
    format!(
        r#"{{"id":"{SOURCE}","project_id":"{PROJECT}","name":"orders","url":"https://{SOURCE}.metrics.cockpit.fr-par.scw.cloud","origin":"{origin}","type":"metrics","retention_days":31,"region":"fr-par","synchronized_with_grafana":true,"srn":"srn://cockpit.scw.eu/regions/fr-par/data-sources/{SOURCE}","metrics_limits":{{"ingestion_rate_limit_samples_per_second":1000,"max_series":100}}}}"#
    )
}

fn source(origin: &str) -> Result<ControlResponse<r::GetDataSource>> {
    Ok(
        cx(&review::<r::GetDataSource>(Action::Get(id(SOURCE)))).exchange(
            r::GetDataSource::request(SOURCE)?,
            Method::Get,
            &format!("{R}/data-sources/{SOURCE}"),
            None,
            &data_source(origin),
        ),
    )
}
