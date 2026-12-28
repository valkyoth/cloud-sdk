use super::*;

fn rule(port: u32, protocol: &'static str) -> Result<Record<'static, SetPatRulesRequestRule>> {
    SetPatRulesRequestRule::object()?
        .with(SetPatRulesRequestRule::PRIVATE_PORT, 443)?
        .with(SetPatRulesRequestRule::PRIVATE_IP, "10.0.0.9")?
        .with(SetPatRulesRequestRule::PUBLIC_PORT, port)?
        .with(SetPatRulesRequestRule::PROTOCOL, protocol)
}

#[test]
fn bastion_add_replace_and_remove_cidr() -> Result<()> {
    let path = format!("{ROOT}/gateways/{G}/bastion-allowed-ips");
    let _ = approved(review::<AddBastionAllowedIPs>(Some(G)).bastion(false)).exchange(
        AddBastionAllowedIPs::request(G, "192.0.2.0/24")?,
        Method::Post,
        &path,
        Some(r#"{"ip_range":"192.0.2.0/24"}"#),
        r#"{"ip_ranges":["192.0.2.0/24"]}"#,
    );
    let _ = approved(
        review::<SetBastionAllowedIPs>(Some(G))
            .replace_all()
            .bastion(false),
    )
    .exchange(
        SetBastionAllowedIPs::request(G, &["192.0.2.0/24", "198.51.100.2/32"])?,
        Method::Put,
        &path,
        Some(r#"{"ip_ranges":["192.0.2.0/24","198.51.100.2/32"]}"#),
        r#"{"ip_ranges":["198.51.100.2/32","192.0.2.0/24"]}"#,
    );
    let _ = approved(review::<DeleteBastionAllowedIPs>(Some(G))).exchange(
        DeleteBastionAllowedIPs::request(G, "192.0.2.0/24")?,
        Method::Delete,
        &format!("{path}/192.0.2.0/24"),
        None,
        "",
    );
    Ok(())
}

#[test]
fn pat_rule_crud_and_bulk_replacement() -> Result<()> {
    let path = format!("{ROOT}/pat-rules");
    let fields =
        r#""public_port":8443,"private_ip":"10.0.0.9","private_port":443,"protocol":"tcp""#;
    let item = format!(r#"{{"id":"{RULE}","gateway_id":"{G}","zone":"fr-par-1",{fields}}}"#);
    let _ = approved(review::<ListPatRules>(Some(G))).exchange(
        ListPatRules::request()?
            .with(ListPatRules::GATEWAY_IDS, &[G])?
            .with(ListPatRules::PRIVATE_IPS, &["10.0.0.9"])?
            .with(ListPatRules::PROTOCOL, "tcp")?,
        Method::Get,
        &format!("{path}?gateway_ids={G}&private_ips=10.0.0.9&protocol=tcp"),
        None,
        &format!(r#"{{"pat_rules":[{item}],"total_count":1}}"#),
    );
    let _ = approved(review::<CreatePatRule>(Some(G)).pat_listener(Some(61000))).exchange(
        CreatePatRule::request(G, 8443, "10.0.0.9", 443, "tcp")?,
        Method::Post,
        &path,
        Some(&format!(r#"{{"gateway_id":"{G}",{fields}}}"#)),
        &item,
    );

    let bulk = approved(
        review::<SetPatRules>(Some(G))
            .replace_all()
            .pat_listener(None),
    );
    let tcp = rule(8443, "tcp")?;
    let _ = bulk.exchange(
        SetPatRules::request(G, &[&tcp])?,
        Method::Put,
        &path,
        Some(&format!(
            r#"{{"gateway_id":"{G}","pat_rules":[{{{fields}}}]}}"#
        )),
        &format!(r#"{{"pat_rules":[{item}]}}"#),
    );
    let _ = bulk.exchange(
        SetPatRules::request(G, &[])?,
        Method::Put,
        &path,
        Some(&format!(r#"{{"gateway_id":"{G}","pat_rules":[]}}"#)),
        r#"{"pat_rules":[]}"#,
    );
    let path = format!("{path}/{RULE}");
    let _ = approved(review::<GetPatRule>(Some(RULE))).exchange(
        GetPatRule::request(RULE)?,
        Method::Get,
        &path,
        None,
        &item,
    );
    let _ = approved(review::<UpdatePatRule>(Some(RULE)).pat_listener(None)).exchange(
        UpdatePatRule::request(RULE)?.with(UpdatePatRule::PRIVATE_PORT, 443)?,
        Method::Patch,
        &path,
        Some(r#"{"private_port":443}"#),
        &item,
    );
    let _ = approved(review::<DeletePatRule>(Some(RULE))).exchange(
        DeletePatRule::request(RULE)?,
        Method::Delete,
        &path,
        None,
        "",
    );
    Ok(())
}

#[test]
fn pat_checks_precede_authority_even_for_replacements() -> Result<()> {
    let cx = approved(
        review::<SetPatRules>(Some(G))
            .replace_all()
            .pat_listener(Some(2222)),
    );
    for (p, proto, err) in [
        (0, "udp", ContractError::Value),
        (65536, "tcp", ContractError::Value),
        (2222, "tcp", ContractError::Combination),
        (80, "unknown_protocol", ContractError::Value),
    ] {
        let row = rule(p, proto)?;
        cx.rejects(&SetPatRules::request(G, &[&row])?, err);
    }
    let half = rule(80, "tcp")?;
    let all = rule(80, "both")?;
    cx.rejects(
        &SetPatRules::request(G, &[&half, &all])?,
        ContractError::Combination,
    );
    let incomplete = SetPatRulesRequestRule::object()?;
    cx.rejects(
        &SetPatRules::request(G, &[&incomplete])?,
        ContractError::Missing,
    );
    approved(review::<SetPatRules>(Some(G)).pat_listener(None))
        .rejects(&SetPatRules::request(G, &[])?, ContractError::Intent);
    for address in [
        "0.0.0.0",
        "127.0.0.1",
        "2001:db8::1",
        "not-an-ip",
        "203.0.113.1",
    ] {
        approved(review::<CreatePatRule>(Some(G)).pat_listener(None)).rejects(
            &CreatePatRule::request(G, 80, address, 65535, "both")?,
            ContractError::Value,
        );
    }
    Ok(())
}
