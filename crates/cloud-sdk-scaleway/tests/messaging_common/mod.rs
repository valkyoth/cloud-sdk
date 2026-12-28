//! Offline fixtures only. Production callers must choose an independent intent.
use cloud_sdk_scaleway::{
    messaging::{Error, Intent, Operation, Prepared, Region, Scope},
    wire::aws_query::Service,
};

pub const PROJECT: &str = "11111111-2222-4333-8444-555555555555";
pub const OWNER: &str = "project-11111111-2222-4333-8444-555555555555";

pub fn scope() -> Result<Scope, Error> {
    Scope::new(Region::FrPar, PROJECT)
}

pub fn prepare<T: Operation>(request: T, storage: &mut [u8]) -> Result<Prepared<'_, T>, Error> {
    let action = T::ACTION;
    let intent = Intent::new(scope()?, action, action.effect())?;
    let prepared = request.prepare(intent, storage)?;
    assert_eq!(prepared.action(), action);
    assert_eq!(prepared.scope(), scope()?);
    assert!(prepared.scope().owns(OWNER));
    assert_eq!(prepared.method(), cloud_sdk::Method::Post);
    assert_eq!(prepared.target(), "/");
    assert_eq!(prepared.content_type(), "application/x-www-form-urlencoded");
    let (host, service, version) = match action.service() {
        Service::Sqs => ("sqs.mnq.fr-par.scaleway.com", "sqs", "2012-11-05"),
        Service::Sns => ("sns.mnq.fr-par.scaleway.com", "sns", "2010-03-31"),
    };
    assert_eq!(prepared.authority(), host);
    assert_eq!(prepared.signing_service(), service);
    let prefix = format!("Action={}&Version={version}", action.name());
    assert!(prepared.body().starts_with(prefix.as_bytes()));
    Ok(prepared)
}

pub fn decode<T: Operation>(request: T, result: Option<&str>) -> Result<T::Output, Error> {
    let mut storage = [0; 8192];
    let prepared = prepare(request, &mut storage)?;
    let ns = match T::ACTION.service() {
        Service::Sqs => "http://queue.amazonaws.com/doc/2012-11-05/",
        Service::Sns => "https://sns.amazonaws.com/doc/2010-03-31/",
    };
    let name = T::ACTION.name();
    let result = result
        .map(|text| format!("<{name}Result>{text}</{name}Result>"))
        .unwrap_or_default();
    let xml = format!(
        "<{name}Response xmlns=\"{ns}\">{result}<ResponseMetadata><RequestId>fixture-1</RequestId></ResponseMetadata></{name}Response>"
    );
    let response = prepared.decode(200, "text/xml; charset=UTF-8", xml.as_bytes())?;
    assert!(response.request_id.with_text(|v| v == "fixture-1"));
    assert!(storage.iter().all(|v| *v == 0));
    Ok(response.value)
}
