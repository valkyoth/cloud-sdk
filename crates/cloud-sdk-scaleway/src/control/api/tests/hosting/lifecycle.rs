use super::*;
use api::{
    AddCustomDomain as Attach, DeleteHosting as Terminate, DeleteHostingDomains as Cascade,
    GetResourceSummary as Counts, RemoveCustomDomain as Detach, ResetHosting as Reset,
    UpdateHosting as Patch, UpdateHostingFreeDomain as Free,
};

fn no_custom() -> String {
    summary().replace(&format!(r#","custom_domain":{{"domain":"{DOMAIN}","domain_status":"valid","dns_status":"valid"}}"#),"").replace(DOMAIN,"shop")
}

#[test]
fn alias_and_free_domain_are_not_cascading_removal() -> Result<()> {
    let base = format!("{BASE}/hostings/{HOST}");
    let source = get(&active())?;
    let plan = source.data()?;
    let attach = Change::Attach(DOMAIN);
    let req = Attach::request(HOST, DOMAIN)?;
    cx(&selected::<Attach>(&plan, attach)).rejects(&req, Denied);
    let initial = get(&active().replace(&summary()[1..], &no_custom()[1..]))?;
    let free = initial.data()?;
    let _ = cx(&selected::<Attach>(&free, attach)).exchange(
        req,
        Method::Post,
        &format!("{base}/add-custom-domain"),
        Some(r#"{"domain_name":"store.example.test"}"#),
        &summary(),
    );
    let detach = selected::<Detach>(&plan, Change::Detach(DOMAIN));
    let case = cx(&detach);
    let _ = case.exchange(
        Detach::request(HOST, DOMAIN)?,
        Method::Post,
        &format!("{base}/remove-custom-domain"),
        Some(r#"{"domain_name":"store.example.test"}"#),
        &no_custom(),
    );
    case.rejects(&Detach::request(HOST, "other.example.test")?, Denied);
    bad(case, Detach::request(HOST, DOMAIN)?, &summary(), Scope);

    let action = selected::<Free>(&plan, Change::FreeDomain("new.scw.site"));
    let _ = sensitive(&action).exchange(
        Free::request(HOST, "new.scw.site")?,
        Method::Patch,
        &format!("{base}/update-free-domain"),
        Some(r#"{"free_domain":"new.scw.site"}"#),
        &active().replace("shop", "new.scw.site"),
    );
    sensitive(&action).rejects(&Free::request(HOST, "shop")?, Denied);
    let domains = &["old.example.test", "old2.example.test"];
    let cascade = selected::<Cascade>(&plan, Change::DeleteDomains(domains));
    let _ = sensitive(&cascade).exchange(
        Cascade::request(HOST, domains)?,
        Method::Post,
        &format!("{base}/delete-domains"),
        Some(r#"{"domains":["old.example.test","old2.example.test"]}"#),
        &active(),
    );
    sensitive(&cascade).rejects(&Cascade::request(HOST, &[DOMAIN])?, Denied);
    sensitive(&cascade.change(Change::DeleteDomains(&[DOMAIN])))
        .rejects(&Cascade::request(HOST, &[DOMAIN])?, Denied);
    let protected = &["old.example.test", "shop.scw.site"];
    sensitive(&cascade.change(Change::DeleteDomains(protected)))
        .rejects(&Cascade::request(HOST, protected)?, Denied);
    let legacy = no_custom().replace(r#","domain_info":{"subdomain":"shop"}"#, "");
    let source = get(&active().replace(&summary()[1..], &legacy[1..]))?;
    let legacy_plan = source.data()?;
    sensitive(&selected::<Cascade>(
        &legacy_plan,
        Change::DeleteDomains(protected),
    ))
    .rejects(&Cascade::request(HOST, protected)?, Denied);
    sensitive(&selected::<Terminate>(
        &free,
        Change::Delete("shop.scw.site"),
    ))
    .rejects(&Terminate::request(HOST)?, Denied);
    sensitive(&cascade.change(Change::DeleteDomains(&[])))
        .rejects(&Cascade::request(HOST, &[])?, Missing);
    Ok(())
}

#[test]
fn protected_and_unready_plans_do_not_grant_destruction() -> Result<()> {
    let path = format!("{BASE}/hostings/{HOST}");
    let source = get(&active())?;
    let current = source.data()?;
    let counts = selected::<Counts>(&current, Change::Observe);
    let summary = r#"{"databases_count":1,"mail_accounts_count":2,"ftp_accounts_count":2,"websites_count":3}"#;
    let result = cx(&counts).exchange(
        Counts::request(HOST)?,
        Method::Get,
        &format!("{path}/resource-summary"),
        None,
        summary,
    );
    assert_eq!(
        result
            .data()?
            .get(api::ResourceSummary::WEBSITES_COUNT)?
            .required()?,
        3
    );
    bad(
        cx(&counts),
        Counts::request(HOST)?,
        &summary.replacen('{', &format!(r#"{{"hosting_id":"{OTHER}","#), 1),
        Scope,
    );
    cx(&counts.current(&current, "other")).rejects(&Counts::request(HOST)?, Scope);
    let reset = selected::<Reset>(&current, Change::Reset(DOMAIN));
    let _ = sensitive(&reset).exchange(
        Reset::request(HOST)?,
        Method::Post,
        &format!("{path}/reset"),
        Some("{}"),
        &active().replace("ready", "delivering"),
    );
    let deletion = selected::<Terminate>(&current, Change::Delete(DOMAIN));
    let _ = sensitive(&deletion).exchange(
        Terminate::request(HOST)?,
        Method::Delete,
        &path,
        None,
        &active().replace("ready", "deleting"),
    );
    sensitive(&deletion).rejects(&Reset::request(HOST)?, Denied);
    sensitive(&deletion.change(Change::Delete("other.example.test")))
        .rejects(&Terminate::request(HOST)?, Denied);
    for changed in [
        active().replace("false,\"domain", "true,\"domain"),
        active().replace("ready", "locked"),
        active().replace("elements", "future"),
    ] {
        let result = get(&changed)?;
        let view = result.data()?;
        sensitive(&deletion.current(&view, USER)).rejects(&Terminate::request(HOST)?, Denied);
        sensitive(&reset.current(&view, USER)).rejects(&Reset::request(HOST)?, Denied);
    }
    Ok(())
}

#[test]
fn contact_tags_and_protection_patch_preserve_omission() -> Result<()> {
    let source = get(&active())?;
    let current = source.data()?;
    let change = HostingUpdate {
        email: Some("other@example.test"),
        tags: Some(&[]),
        protected: Some(true),
        ..HostingUpdate::default()
    };
    let selected = selected::<Patch>(&current, Change::Update(&change));
    let case = sensitive(&selected);
    let req = || {
        Patch::request(HOST)?
            .with(Patch::EMAIL, "other@example.test")?
            .with(Patch::TAGS, &[])?
            .with(Patch::PROTECTED, true)
    };
    let reply = active()
        .replace(MAIL, "other@example.test")
        .replace("[\"blue\"]", "[]")
        .replace("false,\"domain", "true,\"domain");
    let _ = case.exchange(
        req()?,
        Method::Patch,
        &format!("{BASE}/hostings/{HOST}"),
        Some(r#"{"email":"other@example.test","tags":[],"protected":true}"#),
        &reply,
    );
    bad(case, req()?, &active(), Scope);
    case.rejects(&Patch::request(HOST)?, Missing);
    case.rejects(&Patch::request(HOST)?.with_null(Patch::EMAIL)?, Value);
    case.rejects(
        &Patch::request(HOST)?.with(Patch::EMAIL, "other@example.test")?,
        Denied,
    );
    let request = Patch::request(HOST)?.with(Patch::PROTECTED, false)?;
    let remove = HostingUpdate {
        protected: Some(false),
        ..HostingUpdate::default()
    };
    sensitive(&selected.change(Change::Update(&remove))).rejects(&request, Denied);
    Ok(())
}
