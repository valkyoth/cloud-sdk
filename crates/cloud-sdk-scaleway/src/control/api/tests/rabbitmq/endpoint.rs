use super::*;
use mq::{
    CreateEndpoint as Add, DeleteEndpoint as Remove, EndpointSpec as Spec,
    EndpointSpecPrivateNetworkDetails as Private, EndpointSpecPublicDetails as Public,
    GetDeployment as Get,
};

fn selection() -> RabbitMqService<'static> {
    RabbitMqService {
        account: project(),
        region: Region::FrPar,
        deployment: DEP,
        endpoint: EP,
        access: PUBLIC,
        name: "amqps",
        port: 5671,
        url: URL,
    }
}

#[test]
fn private_add_and_empty_success_deletion_bind_the_parent() -> Result<()> {
    let source = get(&active())?;
    let current = source.data()?;
    let add = review::<Add>(Some(DEP))
        .current(&current)
        .change(Change::AddEndpoint(private_access()));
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
            .get(mq::Endpoint::ID)?
            .required()?
            .inspect(|v| v == OTHER)?
    );
    let both = format!("{},{}", endpoint(OTHER, false), endpoint(EP, true));
    let result = get(&deployment("ready", &both))?;
    let observed = result.data()?;
    observed.check_rabbitmq_service(RabbitMqService {
        endpoint: OTHER,
        access: private_access(),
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
    cx(&choice.change(Change::AddEndpoint(private_access())))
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
    cx(&choice.change(Change::AddEndpoint(private_access())))
        .rejects(&Add::request(DEP, &private)?, Duplicate);
    for (network, region, dhcp, error) in [
        (NET, Region::FrPar, false, Denied),
        (NET, Region::NlAms, true, Scope),
        (OTHER, Region::FrPar, true, Denied),
        ("bad", Region::FrPar, true, Value),
    ] {
        let access = RabbitMqAccess::Private {
            network,
            project: ok(ProjectId::new(PROJECT)),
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
    current.check_rabbitmq_service(selection())?;
    for expected in [
        RabbitMqService {
            url: "https://another.example.test:5671",
            ..selection()
        },
        RabbitMqService {
            name: "dashboards",
            ..selection()
        },
        RabbitMqService {
            port: 443,
            ..selection()
        },
        RabbitMqService {
            endpoint: OTHER,
            ..selection()
        },
        RabbitMqService {
            deployment: OTHER,
            ..selection()
        },
        RabbitMqService {
            region: Region::NlAms,
            ..selection()
        },
        RabbitMqService {
            account: org(),
            ..selection()
        },
    ] {
        assert_eq!(current.check_rabbitmq_service(expected), Err(Scope));
    }
    let pending = get(&active().replace("ready", "creating"))?;
    assert_eq!(
        pending.data()?.check_rabbitmq_service(selection()),
        Err(Denied)
    );
    let old = format!(
        r#"{{"id":"{EP}","region":"fr-par","public":{{}},"dns_record":"broker.example.test"}}"#
    );
    let response = get(&deployment("ready", &old))?;
    assert_eq!(response.data()?.rabbitmq_state()?, TaskState::Unknown);
    assert_eq!(
        response.data()?.check_rabbitmq_service(selection()),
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
        "ftp://broker.example.test:5671",
        "amqps://broker.example.test:5671/other",
        "amqps://broker.example.test:5671/%2F",
        "amqps://user:pass@broker.example.test:5671",
        "amqps://127.0.0.1:5671",
        "amqps://broker.example.test:+5671",
        "https://user@broker.example.test:5671",
        "amqps://broker.example.test:5671/?query",
        "amqps://broker.example.test:5671/#fragment",
        "https://broker.example.test:05671",
        "https://broker.example.test:70000",
    ] {
        bad(case, Get::request(DEP)?, &active().replace(URL, url), Value);
    }
    for (reply, error) in [
        (item.replace(":5671,", ":65536,"), Value),
        (item.replace(":5671,", ":0,"), Value),
        (item.replace(":5671,", ":443,"), Scope),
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
    use mq::UpdateDeployment as Patch;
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
            &deployment("ready", &item).replace("jobs", "new"),
            Scope,
        );
    }
    let unchanged = deployment("ready", &endpoint(EP, false)).replace("jobs", "new");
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
        assert_eq!(view.rabbitmq_state()?, TaskState::Unknown);
        assert_eq!(view.check_rabbitmq_service(selection()), Err(Denied));
        cx(&choice.current(&view)).rejects(&request()?, Denied);
    }
    Ok(())
}

#[test]
fn management_and_plaintext_metadata_never_replace_a_tls_broker() -> Result<()> {
    let extra =
        |url: &str, port: u16| format!(r#"{{"name":"management","port":{port},"url":"{url}"}}"#);
    let response = |url: &str, port: u16| {
        get(&active().replacen("}]", &format!("}},{}]", extra(url, port)), 1))
    };
    let trusted = "https://dashboard.example.test:15671/";
    let services = response(trusted, 15671)?;
    let target = RabbitMqService {
        name: "management",
        url: trusted,
        port: 15671,
        ..selection()
    };
    services.data()?.check_rabbitmq_service(target)?;
    services.data()?.check_rabbitmq_service(selection())?;
    for (url, port) in [
        ("http://dashboard.example.test:15672", 15672),
        ("amqp://broker.example.test:5672", 5672),
    ] {
        let insecure = response(url, port)?;
        assert_eq!(
            insecure.data()?.check_rabbitmq_service(RabbitMqService {
                url,
                port,
                ..target
            }),
            Err(Scope)
        );
        let no_tls = get(&active()
            .replace(URL, url)
            .replace("\"port\":5671", &format!(r#""port":{port}"#)))?;
        assert_eq!(no_tls.data()?.rabbitmq_state()?, TaskState::Unknown);
    }
    let no_port = get(&active().replace(URL, "amqps://broker.example.test"))?;
    no_port.data()?.check_rabbitmq_service(RabbitMqService {
        url: "amqps://broker.example.test",
        ..selection()
    })?;
    assert_eq!(
        no_port.data()?.check_rabbitmq_service(selection()),
        Err(Scope)
    );
    Ok(())
}

#[test]
fn private_access_requires_an_independent_project() -> Result<()> {
    let source = get(&active())?;
    let current = source.data()?;
    let access = RabbitMqAccess::Private {
        network: NET,
        region: Region::FrPar,
        project: ok(ProjectId::new(OTHER)),
        dhcp: true,
    };
    let choice = review::<Add>(Some(DEP))
        .current(&current)
        .change(Change::AddEndpoint(access));
    let private = Private::object()?.with(Private::PRIVATE_NETWORK_ID, NET)?;
    let spec = Spec::object()?.with(Spec::PRIVATE_NETWORK, &private)?;
    cx(&choice).rejects(&Add::request(DEP, &spec)?, Scope);
    let source = get(&deployment("ready", &endpoint(EP, false)))?;
    assert_eq!(
        source.data()?.check_rabbitmq_service(RabbitMqService {
            access,
            ..selection()
        }),
        Err(Scope)
    );
    Ok(())
}
