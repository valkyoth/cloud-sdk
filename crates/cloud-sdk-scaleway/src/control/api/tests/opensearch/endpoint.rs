use super::*;
use db::{
    CreateEndpoint as Add, DeleteEndpoint as Remove, EndpointSpec as Spec,
    EndpointSpecPrivateNetworkDetails as Private, EndpointSpecPublicDetails as Public,
    GetDeployment as Get,
};

fn selection() -> OpenSearchService<'static> {
    OpenSearchService {
        account: project(),
        region: Region::FrPar,
        deployment: DEP,
        endpoint: EP,
        access: PUBLIC,
        name: "api",
        port: 9200,
        url: URL,
    }
}

#[test]
fn private_add_and_empty_success_deletion_bind_the_parent() -> Result<()> {
    let source = get(&active())?;
    let current = source.data()?;
    let add = review::<Add>(Some(DEP))
        .current(&current)
        .change(Change::AddEndpoint(PRIVATE));
    let private = Private::object()?.with(Private::PRIVATE_NETWORK_ID, NET)?;
    let spec = Spec::object()?.with(Spec::PRIVATE_NETWORK, &private)?;
    let body = format!(
        r#"{{"deployment_id":"{DEP}","endpoint_spec":{{"private_network":{{"private_network_id":"{NET}"}}}}}}"#
    );
    let response = cx(&add).exchange(
        Add::request(DEP, &spec)?,
        Method::Post,
        &format!("{BASE}/endpoints"),
        Some(&body),
        &endpoint(OTHER, false),
    );
    assert!(
        response
            .data()?
            .get(db::Endpoint::ID)?
            .required()?
            .inspect(|v| v == OTHER)?
    );
    let both = format!("{},{}", endpoint(OTHER, false), endpoint(EP, true));
    let result = get(&deployment("ready", &both))?;
    let observed = result.data()?;
    observed.check_opensearch_service(OpenSearchService {
        endpoint: OTHER,
        access: PRIVATE,
        ..selection()
    })?;
    let action = Change::RemoveEndpoint {
        id: EP,
        access: PUBLIC,
    };
    let remove = review::<Remove>(Some(DEP))
        .current(&observed)
        .change(action);
    let _ = cx(&remove).exchange(
        Remove::request(EP)?,
        Method::Delete,
        &format!("{BASE}/endpoints/{EP}"),
        None,
        "",
    );
    cx(&remove).rejects(&Remove::request(OTHER)?, Denied);
    cx(&remove.current(&current)).rejects(&Remove::request(EP)?, Denied);
    let wrong = review::<Remove>(Some(OTHER))
        .current(&observed)
        .change(action);
    cx(&wrong).rejects(&Remove::request(EP)?, Scope);
    Ok(())
}

#[test]
fn publicly_exposing_a_deployment_is_a_distinct_review() -> Result<()> {
    let source = get(&deployment("ready", &endpoint(OTHER, false)))?;
    let current = source.data()?;
    let choice = review::<Add>(Some(DEP))
        .current(&current)
        .change(Change::AddEndpoint(PUBLIC));
    let public = Public::object()?;
    let spec = Spec::object()?.with(Spec::PUBLIC, &public)?;
    let _ = cx(&choice).exchange(
        Add::request(DEP, &spec)?,
        Method::Post,
        &format!("{BASE}/endpoints"),
        Some(&format!(
            r#"{{"deployment_id":"{DEP}","endpoint_spec":{{"public":{{}}}}}}"#
        )),
        &endpoint(EP, true),
    );
    cx(&choice).rejects(&Add::request(OTHER, &spec)?, Scope);
    cx(&choice.change(Change::AddEndpoint(PRIVATE)))
        .rejects(&Add::request(DEP, &spec)?, Combination);
    cx(&choice).rejects(&Add::request(DEP, &Spec::object()?)?, Combination);
    cx(&choice).rejects(
        &Add::request(DEP, &Spec::object()?.with_null(Spec::PUBLIC)?)?,
        Combination,
    );
    let private = Private::object()?.with(Private::PRIVATE_NETWORK_ID, NET)?;
    let both = Spec::object()?
        .with(Spec::PUBLIC, &public)?
        .with(Spec::PRIVATE_NETWORK, &private)?;
    cx(&choice).rejects(&Add::request(DEP, &both)?, Combination);
    let private = Spec::object()?.with(Spec::PRIVATE_NETWORK, &private)?;
    cx(&choice.change(Change::AddEndpoint(PRIVATE)))
        .rejects(&Add::request(DEP, &private)?, Duplicate);
    for (network, region, dhcp, error) in [
        (NET, Region::FrPar, false, Denied),
        (NET, Region::NlAms, true, Scope),
        (OTHER, Region::FrPar, true, Denied),
        ("bad", Region::FrPar, true, Value),
    ] {
        let access = OpenSearchAccess::Private {
            network,
            region,
            dhcp,
        };
        cx(&choice.change(Change::AddEndpoint(access)))
            .rejects(&Add::request(DEP, &private)?, error);
    }
    bad(
        cx(&choice),
        Add::request(DEP, &spec)?,
        &endpoint(OTHER, false),
        Scope,
    );
    let wrong = endpoint(EP, true).replacen('{', &format!(r#"{{"deployment_id":"{OTHER}","#), 1);
    bad(cx(&choice), Add::request(DEP, &spec)?, &wrong, Scope);
    bad(
        cx(&choice),
        Add::request(DEP, &spec)?,
        &endpoint(OTHER, true),
        Scope,
    );
    Ok(())
}

#[test]
fn service_comparison_never_inherits_a_returned_origin() -> Result<()> {
    let source = get(&active())?;
    let current = source.data()?;
    current.check_opensearch_service(selection())?;
    for expected in [
        OpenSearchService {
            url: "https://another.example.test:9200",
            ..selection()
        },
        OpenSearchService {
            name: "dashboards",
            ..selection()
        },
        OpenSearchService {
            port: 443,
            ..selection()
        },
        OpenSearchService {
            endpoint: OTHER,
            ..selection()
        },
        OpenSearchService {
            deployment: OTHER,
            ..selection()
        },
        OpenSearchService {
            region: Region::NlAms,
            ..selection()
        },
        OpenSearchService {
            account: org(),
            ..selection()
        },
    ] {
        assert_eq!(current.check_opensearch_service(expected), Err(Scope));
    }
    let pending = get(&active().replace("ready", "creating"))?;
    assert_eq!(
        pending.data()?.check_opensearch_service(selection()),
        Err(Denied)
    );
    let old = format!(
        r#"{{"id":"{EP}","region":"fr-par","public":{{}},"dns_record":"engine.example.test"}}"#
    );
    let response = get(&deployment("ready", &old))?;
    assert_eq!(response.data()?.opensearch_state()?, TaskState::Unknown);
    assert_eq!(
        response.data()?.check_opensearch_service(selection()),
        Err(Denied)
    );
    Ok(())
}

#[test]
fn inconsistent_endpoint_data_and_untrusted_urls_are_rejected() -> Result<()> {
    let choice = review::<Get>(Some(DEP));
    let case = cx(&choice);
    let item = endpoint(EP, true);
    for url in [
        "http://engine.example.test:9200",
        "https://user@engine.example.test:9200",
        "https://engine.example.test:9200/?query",
        "https://engine.example.test:9200/#fragment",
        "https://engine.example.test:09200",
        "https://engine.example.test:70000",
    ] {
        bad(case, Get::request(DEP)?, &active().replace(URL, url), Value);
    }
    for (reply, error) in [
        (item.replace(":9200,", ":65536,"), Value),
        (item.replace(":9200,", ":0,"), Value),
        (item.replace(":9200,", ":443,"), Scope),
        (item.replace("fr-par", "nl-ams"), Scope),
        (
            item.replace(&format!("endpoints/{EP}"), &format!("endpoints/{OTHER}")),
            Scope,
        ),
        (
            item.replace(r#""public":{}"#, r#""public":null"#),
            Combination,
        ),
        (
            item.replace(r#""public":{}"#, r#""public":{},"private_network":{}"#),
            Combination,
        ),
        (format!("{item},{item}"), Duplicate),
        (format!("{item},{}", endpoint(OTHER, true)), Duplicate),
        (format!("{item},{item},{item}"), Limit),
        (endpoint(OTHER, false).replace(NET, "malformed"), Value),
        (item.replacen('{', r#"{"dns_record":"bad/path","#, 1), Value),
    ] {
        bad(
            case,
            Get::request(DEP)?,
            &deployment("ready", &reply),
            error,
        );
    }
    Ok(())
}

#[test]
fn metadata_cannot_publish_or_move_private_endpoints() -> Result<()> {
    use db::UpdateDeployment as Patch;
    let source = get(&deployment("ready", &endpoint(EP, false)))?;
    let current = source.data()?;
    let choice = review::<Patch>(Some(DEP))
        .current(&current)
        .change(Change::Edit {
            name: Some("new"),
            tags: None,
        });
    let request = || Patch::request(DEP)?.with(Patch::NAME, "new");
    for item in [
        endpoint(EP, true),
        endpoint(EP, false).replace(NET, OTHER),
        endpoint(OTHER, false),
        String::new(),
    ] {
        bad(
            cx(&choice),
            request()?,
            &deployment("ready", &item).replace("logs", "new"),
            Scope,
        );
    }
    let unchanged = deployment("ready", &endpoint(EP, false)).replace("logs", "new");
    let _ = cx(&choice).exchange(
        request()?,
        Method::Patch,
        &format!("{BASE}/deployments/{DEP}"),
        Some(r#"{"name":"new"}"#),
        &unchanged,
    );
    for unknown in [
        active().replace("2.0", "preview"),
        active().replace("sbs_5k", "unknown_type"),
    ] {
        let response = get(&unknown)?;
        let view = response.data()?;
        assert_eq!(view.opensearch_state()?, TaskState::Unknown);
        assert_eq!(view.check_opensearch_service(selection()), Err(Denied));
        cx(&choice.current(&view)).rejects(&request()?, Denied);
    }
    Ok(())
}
