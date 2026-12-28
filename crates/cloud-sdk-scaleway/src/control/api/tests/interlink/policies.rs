use super::*;

// The two operations have the same semantic inputs but different field order.
macro_rules! policy_lifecycle {
    ($service:ident, $root:ident, $v6:literal, $prefix:literal, $body:literal) => {{
        use super::$service::*;
        let path = format!("{}/routing-policies", $root);
        let policy = format!(
            r#"{{{},"is_ipv6":{},"prefix_filter_in":["{}"],"prefix_filter_out":[]}}"#,
            identity(POLICY),
            $v6,
            $prefix
        );
        let _ = approved(&review::<CreateRoutingPolicy>(None).filters($v6, Some(&[$prefix]), None))
            .exchange(
                CreateRoutingPolicy::request(PROJECT, "edge", $v6)?
                    .with(CreateRoutingPolicy::PREFIX_FILTER_IN, &[$prefix])?,
                Method::Post,
                &path,
                Some(&format!($body, PROJECT)),
                &policy,
            );
        let _ = cx().exchange(
            ListRoutingPolicies::request()?
                .with(ListRoutingPolicies::PROJECT_ID, PROJECT)?
                .with(ListRoutingPolicies::IPV6, $v6)?,
            Method::Get,
            &format!("{path}?project_id={PROJECT}&ipv6={}", $v6),
            None,
            &page("routing_policies", &policy),
        );
        let path = format!("{path}/{POLICY}");
        let _ = cx().exchange(
            GetRoutingPolicy::request(POLICY)?,
            Method::Get,
            &path,
            None,
            &policy,
        );
        let _ = approved(
            &review::<UpdateRoutingPolicy>(Some(POLICY))
                .continuity()
                .filters($v6, Some(&[]), None),
        )
        .exchange(
            UpdateRoutingPolicy::request(POLICY)?
                .with(UpdateRoutingPolicy::PREFIX_FILTER_IN, &[])?,
            Method::Patch,
            &path,
            Some(r#"{"prefix_filter_in":[]}"#),
            &policy.replace(concat!("\"", $prefix, "\""), ""),
        );
        let _ = approved(&review::<DeleteRoutingPolicy>(Some(POLICY)).continuity()).exchange(
            DeleteRoutingPolicy::request(POLICY)?,
            Method::Delete,
            &path,
            None,
            "",
        );
    }};
}

#[test]
fn interlink_policy_lifecycle() -> Result<()> {
    policy_lifecycle!(
        link,
        INTERLINK,
        false,
        "10.0.0.0/8",
        r#"{{"project_id":"{}","name":"edge","prefix_filter_in":["10.0.0.0/8"],"is_ipv6":false}}"#
    );
    Ok(())
}

#[test]
fn vpn_policy_lifecycle() -> Result<()> {
    policy_lifecycle!(
        vpn,
        VPN,
        true,
        "2001:db8::/32",
        r#"{{"project_id":"{}","name":"edge","is_ipv6":true,"prefix_filter_in":["2001:db8::/32"]}}"#
    );
    Ok(())
}

#[test]
fn no_cross_product_authority_or_silent_widening() -> Result<()> {
    use link::CreateRoutingPolicy as Create;
    for (ranges, err) in [
        (&["10.1.1.1/8"][..], ContractError::Value),
        (&["::/0"], ContractError::Value),
        (&["0.0.0.0/0"], ContractError::Intent),
        (&["0.0.0.0/1", "128.0.0.0/1"], ContractError::Intent),
        (&["10.0.0.0/8", "10.0.0.0/8"], ContractError::Duplicate),
    ] {
        approved(&review::<Create>(None).filters(false, None, Some(ranges))).rejects(
            &Create::request(PROJECT, "edge", false)?.with(Create::PREFIX_FILTER_OUT, ranges)?,
            err,
        );
    }
    let create = Create::request(PROJECT, "edge", false)?
        .with(Create::PREFIX_FILTER_OUT, &["10.0.0.0/8"])?;
    approved(&review::<vpn::CreateRoutingPolicy>(None).filters(false, None, Some(&["10.0.0.0/8"])))
        .rejects(&create, ContractError::Intent);
    approved(&review::<Create>(None).filters(false, Some(&["10.0.0.0/8"]), None))
        .rejects(&create, ContractError::Intent);
    approved(&review::<Create>(None).filters(false, None, Some(&["172.16.0.0/16"])))
        .rejects(&create, ContractError::Scope);
    approved(&review::<vpn::CreateRoutingPolicy>(None).filters(true, None, Some(&["::/0"])))
        .rejects(
            &vpn::CreateRoutingPolicy::request(PROJECT, "edge", true)?
                .with(vpn::CreateRoutingPolicy::PREFIX_FILTER_OUT, &["::/0"])?,
            ContractError::Intent,
        );
    let list = link::ListRoutingPolicies::request()?
        .with(link::ListRoutingPolicies::PROJECT_ID, PROJECT)?;
    let policy = format!(
        r#"{{{},"is_ipv6":false,"prefix_filter_in":["10.1.0.1/16"],"prefix_filter_out":[]}}"#,
        identity(POLICY)
    );
    cx().rejects_body(
        &list,
        &format!("{INTERLINK}/routing-policies?project_id={PROJECT}"),
        &page("routing_policies", &policy),
    );
    Ok(())
}
