use super::*;
use dns::{
    AutoConfigDomainDnsInput as Config, GetDomainDnsRecords as Get, SyncDomainDnsRecords as Sync,
    SyncDomainDnsRecordsRequestRecord as RecordRow,
};

const TARGET: HostingDomain<'static> = HostingDomain {
    name: DOMAIN,
    website: None,
};
const WEB: HostingDns = HostingDns::Selected {
    nameservers: false,
    web: true,
    mail: false,
};
const A: &str = r#"{"name":"www","type":"a","value":"192.0.2.1","ttl":600,"priority":null,"status":"valid","raw_data":"www 600 IN A 192.0.2.1"}"#;
const NS: &str = r#"{"hostname":"ns.example.test","is_default":true,"status":"valid"}"#;

fn snapshot(items: &str) -> String {
    format!(
        r#"{{"records":[{items}],"name_servers":[{NS}],"status":"valid","dns_config":["auto_config_web_records"],"auto_config_domain_dns":{{"web_records":true}}}}"#
    )
}

#[test]
fn dns_path_binds_hosting_even_without_an_id_on_the_wire() -> Result<()> {
    let source = get(&active())?;
    let current = source.data()?;
    let choice = manage::<Get>(&current, Service::Records(TARGET));
    let case = sensitive(&choice);
    let req = || Get::request(DOMAIN);
    let items = format!(
        r#"{A},{{"name":"www.store.example.test.","type":"a","value":"192.0.2.2","ttl":90,"status":"valid"}},{{"name":"@","type":"mx","value":"mx.example.test.","priority":10,"ttl":60,"status":"valid"}},{{"name":"mail","type":"cname","value":"mx.example.test","ttl":10,"status":"valid"}},{{"name":"@","type":"aaaa","value":"2001:db8::1","ttl":600,"status":"valid"}},{{"name":"store.example.test","type":"ns","value":"ns.example.test","ttl":3600,"status":"valid"}},{{"name":"selector._domainkey","type":"txt","value":"public text","ttl":600,"status":"valid"}}"#
    );
    let path = format!("{BASE}/domains/{DOMAIN}/dns-records");
    let result = case.exchange(req()?, Method::Get, &path, None, &snapshot(&items));
    assert_eq!(
        result
            .data()?
            .get(dns::DnsRecords::RECORDS)?
            .required()?
            .len(),
        7
    );
    let invalid = snapshot(A).replace("valid", "invalid");
    let _ = case.exchange(req()?, Method::Get, &path, None, &invalid);
    cx(&choice).rejects(&req()?, Denied);
    case.rejects(&Get::request("other.test")?, Denied);
    sensitive(&review::<Get>(None).service(Service::Records(TARGET))).rejects(&req()?, Scope);
    let foreign = HostingDomain {
        name: "other.test",
        website: None,
    };
    sensitive(&choice.service(Service::Records(foreign)))
        .rejects(&Get::request("other.test")?, Scope);
    let invalid =
        get(&active().replace("domain_status\":\"valid", "domain_status\":\"validating"))?;
    sensitive(&choice.current(&invalid.data()?, USER)).rejects(&req()?, Scope);
    let ipv6 = r#"{"name":"@","type":"aaaa","value":"2001:0db8::1","ttl":600,"status":"valid"}"#;
    let alias =
        r#"{"name":"www","type":"cname","value":"dns.example.test","ttl":100,"status":"valid"}"#;
    for (body, error) in [
        (snapshot(&format!("{items},{ipv6}")), Duplicate),
        (snapshot(&format!("{A},{alias}")), Combination),
        (
            snapshot(A).replace(
                NS,
                &format!("{NS},{}", NS.replace("ns.example.test", "ns.example.test.")),
            ),
            Duplicate,
        ),
        (snapshot(&A.replace("www", "outside.example.test.")), Scope),
        (snapshot(&A.replace("192.0.2.1", "invalid")), Value),
        (snapshot(&A.replace("null", "10")), Combination),
        (snapshot(&A.replace("valid", "invalid")), Combination),
        (snapshot(&A.replace("600", "4294967295")), Value),
        (
            snapshot(&format!(
                "{A},{}",
                A.replace("www", "www.store.example.test.")
            )),
            Duplicate,
        ),
        (snapshot(A).replace(NS, &format!("{NS},{NS}")), Duplicate),
        (
            snapshot(A).replace("auto_config_web_records", "auto_config_mail_records"),
            Combination,
        ),
        (
            snapshot(A).replacen('{', &format!(r#"{{"hosting_id":"{OTHER}","#), 1),
            Scope,
        ),
        (
            snapshot(A).replacen('{', r#"{"domain":"elsewhere.test","#, 1),
            Scope,
        ),
        (
            snapshot(A).replace("www 600 IN A 192.0.2.1", &"a".repeat(4097)),
            Limit,
        ),
    ] {
        bad(case, req()?, &body, error);
    }
    Ok(())
}

#[test]
fn sync_requires_explicit_scope_and_ownership_not_availability() -> Result<()> {
    let source = get(&active())?;
    let current = source.data()?;
    for owned in [false, true] {
        domains::with_zone(DOMAIN, owned, |zone| {
            let sync = HostingSync {
                zone,
                website: None,
                configuration: WEB,
                custom: &[],
            };
            let choice = manage::<Sync>(&current, Service::Sync(&sync));
            let case = sensitive(&choice);
            let config = Config::object()?.with(Config::WEB_RECORDS, true)?;
            let req = || Sync::request(DOMAIN)?.with(Sync::AUTO_CONFIG_DOMAIN_DNS, &config);
            if !owned {
                case.rejects(&req()?, Denied);
                return Ok(());
            }
            let path = format!("{BASE}/domains/{DOMAIN}/sync-domain-dns-records");
            let reply = snapshot(A);
            let _ = case.exchange(
                req()?,
                Method::Post,
                &path,
                Some(r#"{"auto_config_domain_dns":{"web_records":true}}"#),
                &reply,
            );
            let _ = case.exchange(Sync::request(DOMAIN)?.with(Sync::UPDATE_WEB_RECORDS,true)?
                .with(Sync::UPDATE_NAMESERVERS,false)?.with(Sync::UPDATE_ALL_RECORDS,false)?
                .with(Sync::UPDATE_MAIL_RECORDS,false)?, Method::Post,&path,
                Some(r#"{"update_web_records":true,"update_mail_records":false,"update_all_records":false,"update_nameservers":false}"#),&reply);
            let all = HostingSync {
                configuration: HostingDns::All,
                ..sync
            };
            let _ = sensitive(&choice.service(Service::Sync(&all))).exchange(
                Sync::request(DOMAIN)?.with(Sync::UPDATE_ALL_RECORDS, true)?,
                Method::Post,
                &path,
                Some(r#"{"update_all_records":true}"#),
                &reply.replace("web_records", "all_records"),
            );
            let manual = HostingSync {
                configuration: HostingDns::Manual,
                ..sync
            };
            let none = Config::object()?.with(Config::NONE, true)?;
            let _ = sensitive(&choice.service(Service::Sync(&manual))).exchange(
                Sync::request(DOMAIN)?.with(Sync::AUTO_CONFIG_DOMAIN_DNS, &none)?,
                Method::Post,
                &path,
                Some(r#"{"auto_config_domain_dns":{"none":true}}"#),
                &reply.replace("web_records", "none"),
            );
            cx(&choice).rejects(&req()?, Denied);
            case.rejects(&Sync::request(DOMAIN)?, Missing);
            case.rejects(
                &Sync::request(DOMAIN)?.with(Sync::UPDATE_ALL_RECORDS, true)?,
                Denied,
            );
            case.rejects(&req()?.with(Sync::UPDATE_MAIL_RECORDS, false)?, Combination);
            case.rejects(
                &Sync::request(DOMAIN)?
                    .with(Sync::UPDATE_NAMESERVERS, true)?
                    .with(Sync::UPDATE_ALL_RECORDS, true)?,
                Combination,
            );
            case.rejects(
                &Sync::request(DOMAIN)?.with(Sync::AUTO_CONFIG_DOMAIN_DNS, &Config::object()?)?,
                Missing,
            );
            let wrong = Config::object()?
                .with(Config::MAIL_RECORDS, true)?
                .with(Config::NONE, true)?;
            case.rejects(
                &Sync::request(DOMAIN)?.with(Sync::AUTO_CONFIG_DOMAIN_DNS, &wrong)?,
                Combination,
            );
            case.rejects(
                &Sync::request("other.test")?.with(Sync::AUTO_CONFIG_DOMAIN_DNS, &config)?,
                Denied,
            );
            bad(
                case,
                req()?,
                &reply.replace("web_records", "all_records"),
                Scope,
            );
            let protected = get(&active().replace("protected\":false", "protected\":true"))?;
            sensitive(&choice.current(&protected.data()?, USER)).rejects(&req()?, Denied);
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn custom_sync_is_a_bounded_selection_not_arbitrary_zone_writes() -> Result<()> {
    let source = get(&active())?;
    let current = source.data()?;
    domains::with_zone(DOMAIN, true, |zone| {
        let sync = HostingSync {
            zone,
            website: None,
            configuration: WEB,
            custom: &[("www", "a")],
        };
        let choice = manage::<Sync>(&current, Service::Sync(&sync));
        let item = RecordRow::object()?
            .with(RecordRow::NAME, "www")?
            .with(RecordRow::TYPE_, "a")?;
        let rows = [&item];
        let req = || Sync::request(DOMAIN)?.with(Sync::CUSTOM_RECORDS, &rows);
        let _ = sensitive(&choice).exchange(
            req()?,
            Method::Post,
            &format!("{BASE}/domains/{DOMAIN}/sync-domain-dns-records"),
            Some(r#"{"custom_records":[{"name":"www","type":"a"}]}"#),
            &snapshot(A),
        );
        bad(
            sensitive(&choice),
            req()?,
            &snapshot(&A.replace("www", "other")),
            Scope,
        );
        bad(
            sensitive(&choice),
            req()?,
            &snapshot(A).replace("web_records", "all_records"),
            Scope,
        );
        sensitive(&choice).rejects(&req()?.with(Sync::UPDATE_ALL_RECORDS, true)?, Combination);
        sensitive(&choice).rejects(
            &Sync::request(DOMAIN)?.with(Sync::CUSTOM_RECORDS, &[&item; 129])?,
            Limit,
        );
        let empty = RecordRow::object()?;
        sensitive(&choice).rejects(
            &Sync::request(DOMAIN)?.with(Sync::CUSTOM_RECORDS, &[&empty])?,
            Missing,
        );
        for (name, kind, error) in [
            ("www.store.example.test.", "a", Duplicate),
            ("www", "cname", Combination),
            ("www.other.test.", "a", Scope),
            ("*.store.example.test", "txt", Value),
            ("mode", "unknown_type", Denied),
        ] {
            let custom = [("www", "a"), (name, kind)];
            let selection = HostingSync {
                custom: &custom,
                ..sync
            };
            let row = RecordRow::object()?
                .with(RecordRow::NAME, name)?
                .with(RecordRow::TYPE_, kind)?;
            let rows = [&item, &row];
            sensitive(&choice.service(Service::Sync(&selection))).rejects(
                &Sync::request(DOMAIN)?.with(Sync::CUSTOM_RECORDS, &rows)?,
                error,
            );
        }
        Ok(())
    })
}
