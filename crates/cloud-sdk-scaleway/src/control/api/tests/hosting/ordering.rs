use super::*;
use crate::control::execute::{Delivery, Resolution};
use api::{
    AutoConfigDomainDnsInput as Dns, CreateHosting as Create,
    CreateHostingRequestDomainConfiguration as Legacy, MigrateControlPanel as Migrate,
    OfferOptionRequest as OptionRow, UpdateHosting as Patch,
};
use cloud_sdk::transport::DeliveryPhase;
use offers::{ListOffers as List, ListOffersResponse};

const OPTIONS: &[HostingQuantity<'_>] = &[HostingQuantity {
    id: "disk",
    quantity: 5,
    used: 3,
}];
const TERMS: &[HostingTerm<'_>] = &[
    HostingTerm {
        id: "annual",
        billing_mode: "purchase_order",
        months: 12,
        max_nanos: 2_000_000_000,
    },
    HostingTerm {
        id: "monthly",
        billing_mode: "sample",
        months: 1,
        max_nanos: 2_000_000_000,
    },
];

fn commitment() -> String {
    format!(
        r#"{{"id":"annual","type":"first_commitment","billing_mode":"purchase_order","duration_in_month":12,"is_default":true,"price":{PRICE},"next":{{"id":"monthly","type":"next_commitment","billing_mode":"sample","duration_in_month":1,"price":{PRICE}}}}}"#
    )
}

fn committed() -> String {
    active().replacen('{',&format!(r#"{{"commitment":{{"offer_commitment":{},"start_at":"2025-01-01T00:00:00Z","end_at":"2026-01-01T00:00:00Z","delete_hosting_at_end":false}},"#,commitment()),1)
}

fn with_offer(
    row: &str,
    current: Option<&View<'_, api::Hosting>>,
    check: impl FnOnce(HostingOffer<'_>) -> Result<()>,
) -> Result<()> {
    let mut list = List::request()?
        .with(List::PAGE, 1)?
        .with(List::ORDER_BY, "price_asc")?
        .with(List::PAGE_SIZE, 2)?
        .with(List::CONTROL_PANELS, &["cpanel"])?;
    let mut path = format!("{BASE}/offers?page=1&page_size=2&order_by=price_asc");
    let choice = if let Some(current) = current {
        list = list.with(List::HOSTING_ID, HOST)?;
        path.push_str(&format!("&hosting_id={HOST}"));
        selected::<List>(current, Change::Observe)
    } else {
        review::<List>(None)
    };
    path.push_str("&control_panels=cpanel");
    let response = cx(&choice).exchange(list, Method::Get, &path, None, &page("offers", row));
    one(&response);
    let view = response
        .data()?
        .get(ListOffersResponse::OFFERS)?
        .required()?
        .iter()
        .next()
        .ok_or(Missing)??;
    check(HostingOffer {
        hosting: current.map(|_| HOST),
        catalog: &view,
        id: OFFER,
        panel: "cpanel",
        currency: "EUR",
        max_nanos: 12_000_000_000,
        options: OPTIONS,
        terms: &[],
    })
}

fn order<'a>(offer: &'a HostingOffer<'a>) -> HostingOrder<'a> {
    HostingOrder {
        offer,
        email: MAIL,
        welcome: true,
        domain: Some(DOMAIN),
        subdomain: None,
        dns: HostingDns::Manual,
        tags: &[],
    }
}

fn disk() -> Result<Record<'static, OptionRow>> {
    OptionRow::object()?
        .with(OptionRow::ID, "disk")?
        .with(OptionRow::QUANTITY, 5)
}

#[test]
fn ordering_binds_initial_and_next_term_and_abolishes_implicit_retry() -> Result<()> {
    let row = offer().replacen('{', &format!(r#"{{"commitments":[{}],"#, commitment()), 1);
    with_offer(&row, None, |base| {
        let quote = HostingOffer {
            terms: TERMS,
            ..base
        };
        let action = HostingOrder {
            welcome: false,
            tags: &["blue"],
            dns: HostingDns::Selected {
                nameservers: false,
                web: true,
                mail: false,
            },
            ..order(&quote)
        };
        let choice = review::<Create>(None).change(Change::Order(&action));
        let opt = disk()?;
        let options = [&opt];
        let dns = Dns::object()?.with(Dns::WEB_RECORDS, true)?;
        let request = || {
            Create::request(OFFER, PROJECT, MAIL)?
                .with(Create::TAGS, &["blue"])?
                .with(Create::DOMAIN, DOMAIN)?
                .with(Create::OFFER_OPTIONS, &options)?
                .with(Create::LANGUAGE, "en_US")?
                .with(Create::SKIP_WELCOME_EMAIL, true)?
                .with(Create::AUTO_CONFIG_DOMAIN_DNS, &dns)?
                .with(Create::OFFER_COMMITMENT_ID, "annual")
        };
        let case = sensitive(&choice);
        cx(&choice).rejects(&request()?, Denied);
        let _=case.exchange(request()?,Method::Post,&format!("{BASE}/hostings"),Some(&format!(r#"{{"offer_id":"{OFFER}","project_id":"{PROJECT}","email":"{MAIL}","tags":["blue"],"domain":"{DOMAIN}","offer_options":[{{"id":"disk","quantity":5}}],"language":"en_US","skip_welcome_email":true,"auto_config_domain_dns":{{"web_records":true}},"offer_commitment_id":"annual"}}"#)),&committed());
        let client = case.client::<Create>(&[]);
        let req = request()?;
        let prepared = client.prepare(&req, case.intent)?;
        let mut storage = PlanStorage::new();
        assert!(
            prepared
                .review(decision(Risk::Mutation), &mut storage)
                .is_err()
        );
        let mut unchecked = decision(Risk::BillableMutation);
        if let Decision::Confirm { remote, .. } = &mut unchecked {
            *remote = RemoteState::Unchecked;
        }
        assert!(prepared.review(unchecked, &mut storage).is_err());
        for local in [true, false] {
            let mut plan = ok(prepared.review(decision(Create::RISK), &mut storage));
            let mut attempt = ok(plan.authorize(CLOCK()));
            let mut bytes = [1; 512];
            let mut headers = [1; 512];
            if local {
                drop(attempt.execute_local_async(&client, &CLOCK, WALL, &mut bytes, &mut headers));
            } else {
                drop(attempt.execute_async(&client, &CLOCK, WALL, &mut bytes, &mut headers));
            }
            assert_eq!(
                attempt.delivery(),
                Delivery::Failed(DeliveryPhase::PossiblySent)
            );
            assert!(bytes.iter().chain(&headers).all(|b| *b == 0));
            ok(attempt.reconcile(Resolution::Partial));
            assert!(
                attempt
                    .execute_blocking(&client, &CLOCK, WALL, &mut bytes, &mut headers)
                    .is_err()
            );
            assert!(plan.authorize(CLOCK()).is_err());
        }
        let hidden = HostingOffer {
            terms: TERMS.get(..1).ok_or(Missing)?,
            ..quote
        };
        let missing = HostingOrder {
            offer: &hidden,
            ..action
        };
        sensitive(&choice.change(Change::Order(&missing))).rejects(&request()?, Denied);
        bad(
            case,
            request()?,
            &committed().replace("duration_in_month\":1,", "duration_in_month\":2,"),
            Scope,
        );
        bad(
            case,
            request()?,
            &committed().replace("units\":\"2\"", "units\":\"3\""),
            Limit,
        );
        bad(
            case,
            request()?,
            &committed().replace("annual", "other"),
            Scope,
        );
        bad(
            case,
            request()?,
            &committed().replace("current_value\":5", "current_value\":8"),
            Scope,
        );
        Ok(())
    })
}

#[test]
fn same_panel_server_move_and_reviewed_upgrade() -> Result<()> {
    let response = get(&active())?;
    let current = response.data()?;
    let path = format!("{BASE}/hostings/{HOST}");
    with_offer(&offer().replace(OFFER, OTHER), Some(&current), |base| {
        let target = HostingOffer {
            id: OTHER,
            options: &[],
            ..base
        };
        let action = selected::<Migrate>(&current, Change::Migrate(&target));
        let _ = cx(&action).exchange(
            Migrate::request(HOST, "cpanel", OTHER)?,
            Method::Post,
            &format!("{path}/migrate-control-panel"),
            Some(&format!(
                r#"{{"control_panel_name":"cpanel","offer_id":"{OTHER}"}}"#
            )),
            &summary().replace("ready", "migrating"),
        );
        cx(&action).rejects(&Migrate::request(HOST, "plesk", OTHER)?, Denied);
        let target = HostingOffer { id: OTHER, ..base };
        let edit = HostingUpdate {
            offer: Some(&target),
            ..HostingUpdate::default()
        };
        let action = selected::<Patch>(&current, Change::Update(&edit));
        let opt = disk()?;
        let _ = sensitive(&action).exchange(
            Patch::request(HOST)?
                .with(Patch::OFFER_OPTIONS, &[&opt])?
                .with(Patch::OFFER_ID, OTHER)?,
            Method::Patch,
            &path,
            Some(&format!(
                r#"{{"offer_options":[{{"id":"disk","quantity":5}}],"offer_id":"{OTHER}"}}"#
            )),
            &active().replace(OFFER, OTHER),
        );
        Ok(())
    })?;
    let source = get(&committed())?;
    let plan = source.data()?;
    let change = HostingUpdate {
        terminate: Some(("annual", true)),
        ..HostingUpdate::default()
    };
    let selected = selected::<Patch>(&plan, Change::Update(&change));
    let _ = sensitive(&selected).exchange(
        Patch::request(HOST)?.with(Patch::DELETE_HOSTING_AFTER_COMMITMENT, true)?,
        Method::Patch,
        &path,
        Some(r#"{"delete_hosting_after_commitment":true}"#),
        &committed().replace("at_end\":false", "at_end\":true"),
    );
    Ok(())
}

#[test]
fn quotes_usage_and_dns_are_checked_before_spending() -> Result<()> {
    with_offer(&offer(), None, |quote| {
        let disk = disk()?;
        let opts = [&disk];
        let req = || {
            Create::request(OFFER, PROJECT, MAIL)?
                .with(Create::DOMAIN, DOMAIN)?
                .with(Create::OFFER_OPTIONS, &opts)
        };
        for (invalid, error) in [
            (
                HostingOffer {
                    max_nanos: 11_999_999_999,
                    ..quote
                },
                Limit,
            ),
            (
                HostingOffer {
                    currency: "USD",
                    ..quote
                },
                Scope,
            ),
            (
                HostingOffer {
                    options: &[HostingQuantity {
                        id: "disk",
                        quantity: 5,
                        used: 6,
                    }],
                    ..quote
                },
                Limit,
            ),
            (
                HostingOffer {
                    hosting: Some(HOST),
                    ..quote
                },
                Scope,
            ),
        ] {
            let action = order(&invalid);
            let v = review::<Create>(None).change(Change::Order(&action));
            sensitive(&v).rejects(&req()?, error);
        }
        let order = order(&quote);
        let choice = review::<Create>(None).change(Change::Order(&order));
        let case = sensitive(&choice);
        let all = Legacy::object()?.with(Legacy::UPDATE_ALL_RECORDS, true)?;
        let mixed = Dns::object()?
            .with(Dns::NONE, true)?
            .with(Dns::WEB_RECORDS, true)?;
        case.rejects(&req()?.with(Create::DOMAIN_CONFIGURATION, &all)?, Denied);
        case.rejects(
            &req()?.with(Create::AUTO_CONFIG_DOMAIN_DNS, &mixed)?,
            Combination,
        );
        case.rejects(&req()?.with_null(Create::SKIP_WELCOME_EMAIL)?, Value);
        case.rejects(&req()?.with(Create::LANGUAGE, "de_DE")?, Denied);
        case.rejects(&req()?.with(Create::SUBDOMAIN, "new")?, Denied);
        let legacy = HostingOrder {
            dns: HostingDns::All,
            ..order
        };
        let _=sensitive(&choice.change(Change::Order(&legacy))).exchange(req()?.with(Create::DOMAIN_CONFIGURATION,&all)?,Method::Post,&format!("{BASE}/hostings"),Some(&format!(r#"{{"offer_id":"{OFFER}","project_id":"{PROJECT}","email":"{MAIL}","domain":"{DOMAIN}","offer_options":[{{"id":"disk","quantity":5}}],"domain_configuration":{{"update_all_records":true}}}}"#)),&active().replace("ready","delivering"));
        let quote = HostingOffer {
            options: &[],
            ..quote
        };
        let free = HostingOrder {
            domain: None,
            subdomain: Some("shop"),
            offer: &quote,
            ..order
        };
        let _=sensitive(&choice.change(Change::Order(&free))).exchange(Create::request(OFFER,PROJECT,MAIL)?.with(Create::SUBDOMAIN,"shop")?,Method::Post,&format!("{BASE}/hostings"),Some(&format!(r#"{{"offer_id":"{OFFER}","project_id":"{PROJECT}","email":"{MAIL}","subdomain":"shop"}}"#)),&format!(r#"{{"id":"{HOST}","project_id":"{PROJECT}","region":"fr-par","status":"delivering"}}"#));
        Ok(())
    })
}
