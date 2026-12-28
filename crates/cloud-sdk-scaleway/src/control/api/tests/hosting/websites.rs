use super::*;
use site::{
    CreateWebsite as Create, DeleteWebsite as Delete, ListWebsites as List, ResetWebsite as Reset,
};

const BLOG: &str = "blog.example.test";
const ROOT: &str = "public_html/blog";
const ITEM: &str = r#"{"domain":"blog.example.test","path":"public_html/blog","ssl_status":false}"#;

#[test]
fn website_publication_requires_independent_zone_and_project_ownership() -> Result<()> {
    let source = get(&active())?;
    let current = source.data()?;
    for owned in [false, true] {
        domains::with_zone(BLOG, owned, |zone| {
            let publish = manage::<Create>(&current, Service::CreateWebsite(zone));
            let req = || Create::request(HOST, BLOG);
            if !owned {
                cx(&publish).rejects(&req()?, Denied);
                return Ok(());
            }
            let response = cx(&publish).exchange(
                req()?,
                Method::Post,
                &format!("{BASE}/hostings/{HOST}/websites"),
                Some(r#"{"domain_name":"blog.example.test"}"#),
                ITEM,
            );
            assert!(
                !response
                    .data()?
                    .get(site::Website::SSL_STATUS)?
                    .required()?
            );
            cx(&publish).rejects(&Create::request(HOST, DOMAIN)?, Denied);
            let mismatch = HostingZone {
                name: DOMAIN,
                ..zone
            };
            cx(&publish.service(Service::CreateWebsite(mismatch)))
                .rejects(&Create::request(HOST, DOMAIN)?, Scope);
            for other in [
                review::<dns::CheckUserOwnsDomain>(None).service(Service::Domain(DOMAIN)),
                review::<dns::GetDomain>(None).service(Service::Domain(BLOG)),
                HostingReview::for_operation::<dns::CheckUserOwnsDomain>(
                    org(),
                    Region::FrPar,
                    None,
                )
                .service(Service::Domain(BLOG)),
                HostingReview::for_operation::<dns::CheckUserOwnsDomain>(
                    project(),
                    Region::PlWaw,
                    None,
                )
                .service(Service::Domain(BLOG)),
            ] {
                let foreign = HostingZone {
                    check: &other,
                    ..zone
                };
                cx(&publish.service(Service::CreateWebsite(foreign))).rejects(&req()?, Scope);
            }
            let lookalike = HostingZone {
                zone: "ample.test",
                ..zone
            };
            cx(&publish.service(Service::CreateWebsite(lookalike))).rejects(&req()?, Denied);
            bad(cx(&publish), req()?, &ITEM.replace(BLOG, DOMAIN), Scope);
            bad(
                cx(&publish),
                req()?,
                &ITEM.replace(ROOT, "../public_html"),
                Value,
            );
            bad(
                cx(&publish),
                req()?,
                &ITEM.replace("false", r#""true""#),
                Value,
            );
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn site_reset_erases_content_and_delete_has_no_json_success() -> Result<()> {
    let source = get(&active())?;
    let current = source.data()?;
    let base = format!("{BASE}/hostings/{HOST}/websites");
    let list = selected::<List>(&current, Change::Observe);
    let response = cx(&list).exchange(
        List::request(HOST)?
            .with(List::PAGE, 1)?
            .with(List::PAGE_SIZE, 10)?
            .with(List::ORDER_BY, "domain_desc")?,
        Method::Get,
        &format!("{base}?page=1&page_size=10&order_by=domain_desc"),
        None,
        &page("websites", ITEM),
    );
    one(&response);
    bad(
        cx(&list),
        List::request(HOST)?,
        &page("websites", &format!("{ITEM},{ITEM}")),
        Duplicate,
    );
    let observed = response
        .data()?
        .get(site::ListWebsitesResponse::WEBSITES)?
        .required()?
        .iter()
        .next()
        .ok_or(Missing)??;
    let domain = HostingDomain {
        name: BLOG,
        website: Some((&list, &observed)),
    };
    let account = manage::<mail::ListMailAccounts>(&current, Service::Filter(domain));
    let _ = sensitive(&account).exchange(
        mail::ListMailAccounts::request(HOST)?.with(mail::ListMailAccounts::DOMAIN, BLOG)?,
        Method::Get,
        &format!("{BASE}/hostings/{HOST}/mail-accounts?domain={BLOG}"),
        None,
        r#"{"mail_accounts":[],"total_count":"0"}"#,
    );
    let other = review::<List>(Some(OTHER)).current(&current, USER);
    let unrelated = HostingDomain {
        website: Some((&other, &observed)),
        ..domain
    };
    sensitive(&account.service(Service::Filter(unrelated))).rejects(
        &mail::ListMailAccounts::request(HOST)?.with(mail::ListMailAccounts::DOMAIN, BLOG)?,
        Scope,
    );
    let target = HostingWipe {
        hosting: HOST,
        name: BLOG,
        path: ROOT,
        website: &observed,
        ftp_accounts: 0,
        mail_accounts: 0,
        other_consumers: 0,
        backup_verified: true,
    };
    let reset = manage::<Reset>(&current, Service::Wipe(&target));
    let delete = manage::<Delete>(&current, Service::Wipe(&target));
    let _ = cx(&reset).exchange(
        Reset::request(HOST, BLOG)?,
        Method::Post,
        &format!("{base}/{BLOG}/reset"),
        Some("{}"),
        ITEM,
    );
    bad(
        cx(&reset),
        Reset::request(HOST, BLOG)?,
        &ITEM.replace(ROOT, "public_html"),
        Scope,
    );
    let result = cx(&delete).exchange(
        Delete::request(HOST, BLOG)?,
        Method::Delete,
        &format!("{base}/{BLOG}"),
        None,
        "",
    );
    assert!(matches!(result.data(), Err(Missing)));
    cx(&delete).rejects(&Reset::request(HOST, BLOG)?, Denied);
    cx(&delete).rejects(&Delete::request(HOST, DOMAIN)?, Denied);
    for invalid in [
        HostingWipe {
            hosting: OTHER,
            ..target
        },
        HostingWipe {
            ftp_accounts: 1,
            ..target
        },
        HostingWipe {
            mail_accounts: 1,
            ..target
        },
        HostingWipe {
            backup_verified: false,
            ..target
        },
        HostingWipe {
            other_consumers: 1,
            ..target
        },
    ] {
        cx(&delete.service(Service::Wipe(&invalid))).rejects(&Delete::request(HOST, BLOG)?, Denied);
        cx(&reset.service(Service::Wipe(&invalid))).rejects(&Reset::request(HOST, BLOG)?, Denied);
    }
    let different = HostingWipe {
        path: "public_html",
        ..target
    };
    cx(&delete.service(Service::Wipe(&different))).rejects(&Delete::request(HOST, BLOG)?, Scope);
    let primary = get(&active().replace(DOMAIN, BLOG))?;
    let primary = primary.data()?;
    sensitive(&account.current(&primary, USER)).rejects(
        &mail::ListMailAccounts::request(HOST)?.with(mail::ListMailAccounts::DOMAIN, BLOG)?,
        Scope,
    );
    let prefix = get(&active().replace("shop", "blog"))?;
    cx(&delete.current(&prefix.data()?, USER)).rejects(&Delete::request(HOST, BLOG)?, Denied);
    cx(&delete.current(&primary, USER)).rejects(&Delete::request(HOST, BLOG)?, Denied);
    Ok(())
}
