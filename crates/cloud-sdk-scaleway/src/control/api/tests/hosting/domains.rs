use super::*;
use crate::control::webhosting::v1::control_panel::ListControlPanels as Panels;
use dns::{CheckUserOwnsDomain as Check, GetDomain as Get, SearchDomains as Search};
use free::{CheckFreeDomainAvailability as Available, ListFreeRootDomains as Roots};

fn info(name: &str) -> String {
    format!(
        r#"{{"name":"{name}","status":"valid","owner":"scaleway","zone_domain_name":"example.test","available_actions":["renew"],"available_dns_actions":["auto_config_web_records","auto_config_mail_records"],"auto_config_domain_dns":{{"web_records":true,"mail_records":true}}}}"#
    )
}

pub(super) fn with_zone(
    name: &str,
    owned: bool,
    test: impl FnOnce(HostingZone<'_>) -> Result<()>,
) -> Result<()> {
    let get = review::<Get>(None).service(Service::Domain(name));
    let domain = sensitive(&get).exchange(
        Get::request(name, PROJECT)?,
        Method::Get,
        &format!("{BASE}/domains/{name}?project_id={PROJECT}"),
        None,
        &info(name),
    );
    let check = review::<Check>(None).service(Service::Domain(name));
    let result = cx(&check).exchange(
        Check::request(name, PROJECT)?,
        Method::Post,
        &format!("{BASE}/domains/{name}/check-ownership"),
        Some(&format!(r#"{{"project_id":"{PROJECT}"}}"#)),
        &format!(r#"{{"owns_domain":{owned}}}"#),
    );
    test(HostingZone {
        name,
        zone: "example.test",
        domain: &domain.data()?,
        check: &check,
        ownership: &result.data()?,
    })
}

#[test]
fn scoped_search_and_ownership_are_not_registration() -> Result<()> {
    let lookup = review::<Get>(None).service(Service::Domain(DOMAIN));
    let req = || Get::request(DOMAIN, PROJECT);
    cx(&lookup).rejects(&req()?, Denied);
    let case = sensitive(&lookup);
    case.rejects(&Get::request(DOMAIN, OTHER)?, Scope);
    case.rejects(&Get::request("another.test", PROJECT)?, Denied);
    let target = info(DOMAIN);
    bad(case, req()?, &target.replace(DOMAIN, "other.test"), Scope);
    bad(
        case,
        req()?,
        &target.replace(r#""example.test""#, r#""ample.test""#),
        Scope,
    );
    bad(
        case,
        req()?,
        &target.replace(r#""renew""#, r#""renew","renew""#),
        Duplicate,
    );
    let check = review::<Check>(None).service(Service::Domain(DOMAIN));
    cx(&check).rejects(&Check::request(DOMAIN, OTHER)?, Scope);
    bad(cx(&check), Check::request(DOMAIN, PROJECT)?, "{}", Value);
    bad(
        cx(&check),
        Check::request(DOMAIN, PROJECT)?,
        r#"{"domain":"example.test","owns_domain":true}"#,
        Scope,
    );
    let search = review::<Search>(None).service(Service::Domain("store"));
    let item = format!(
        r#"{{"name":"{DOMAIN}","zone_name":"example.test","status":"available","available_actions":["register"],"can_create_hosting":true,"price":{PRICE}}}"#
    );
    let results = format!(r#"{{"domains_available":[{item}]}}"#);
    let request = || Search::request("store", PROJECT);
    let response = cx(&search).exchange(
        request()?,
        Method::Get,
        &format!("{BASE}/search-domains?domain_name=store&project_id={PROJECT}"),
        None,
        &results,
    );
    assert!(response.page().is_none());
    for (payload, error) in [
        (results.replace("store.", "rename."), Scope),
        (results.replace(&item, &format!("{item},{item}")), Duplicate),
        (
            results.replace(r#""available""#, r#""validating""#),
            Combination,
        ),
        (results.replace(r#""2""#, r#""-2""#), Value),
    ] {
        bad(cx(&search), request()?, &payload, error);
    }
    Ok(())
}

#[test]
fn catalog_panels_require_experimental_intent_and_no_host_binding() -> Result<()> {
    let approval = review::<Panels>(None);
    let base = cx(&approval);
    let req = || {
        Panels::request()?
            .with(Panels::PAGE, 1)?
            .with(Panels::PAGE_SIZE, 2)
    };
    base.rejects(&req()?, Denied);
    let panel = r#"{"name":"plesk","available":true,"logo_url":"https://assets.example.test/panel","available_languages":["de_DE","fr_FR"]}"#;
    let case = Case {
        intent: base.intent.experimental(),
        ..base
    };
    one(&case.exchange(
        req()?,
        Method::Get,
        &format!("{BASE}/control-panels?page=1&page_size=2"),
        None,
        &page("control_panels", panel),
    ));
    bad(
        case,
        req()?,
        &page("control_panels", &panel.replace("https:", "http:")),
        Value,
    );
    bad(
        case,
        req()?,
        &page("control_panels", &format!("{panel},{panel}")),
        Duplicate,
    );
    bad(
        case,
        req()?,
        &page("control_panels", &panel.replace("fr_FR", "de_DE")),
        Duplicate,
    );
    let scoped = review::<Panels>(Some(HOST));
    Case {
        intent: case.intent.hosting(&scoped),
        ..case
    }
    .rejects(&req()?, Scope);
    Ok(())
}

#[test]
fn free_name_must_be_available_under_an_advertised_root() -> Result<()> {
    let choice = review::<Roots>(None);
    let response = cx(&choice).exchange(
        Roots::request()?
            .with(Roots::PAGE, 1)?
            .with(Roots::PAGE_SIZE, 50)?,
        Method::Get,
        &format!("{BASE}/free-domains/root-domains?page=1&page_size=50"),
        None,
        r#"{"root_domains":["free.example.test"],"total_count":1}"#,
    );
    one(&response);
    let catalog = response.data()?;
    bad(
        cx(&choice),
        Roots::request()?,
        r#"{"root_domains":["free.example.test","free.example.test"],"total_count":2}"#,
        Duplicate,
    );
    bad(
        cx(&choice),
        Roots::request()?,
        r#"{"root_domains":["free.example.test"],"total_count":"1"}"#,
        Value,
    );
    cx(&choice).rejects(&Roots::request()?.with(Roots::PAGE_SIZE, 101)?, Limit);
    let root = "free.example.test";
    let name = review::<Available>(None).service(Service::Free {
        slug: "shop",
        root,
        catalog: &catalog,
    });
    let req = || Available::request("shop", root);
    let body = r#"{"slug":"shop","root_domain":"free.example.test"}"#;
    let reply = format!(
        r#"{{"free_domain":{body},"is_available":true,"reason":"unavailable_reason_unknown"}}"#
    );
    let taken = reply.replace("unknown", "already_used");
    for result in [&reply, &taken.replace("true", "false")] {
        let _ = cx(&name).exchange(
            req()?,
            Method::Post,
            &format!("{BASE}/free-domains/check-availability"),
            Some(body),
            result,
        );
    }
    bad(cx(&name), req()?, &taken, Combination);
    bad(cx(&name), req()?, &reply.replace("shop", "other"), Scope);
    for (slug, other, error) in [
        ("-bad", root, Value),
        ("a.b", root, Value),
        ("shop", "other.test", Scope),
    ] {
        let choice = name.service(Service::Free {
            slug,
            root: other,
            catalog: &catalog,
        });
        cx(&choice).rejects(&Available::request(slug, other)?, error);
    }
    Ok(())
}
