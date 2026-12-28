use super::*;

#[test]
fn scoped_listing_and_asynchronous_delete() -> Result<()> {
    let list = ListDeployments::request()?
        .with(ListDeployments::PAGE, 2)?
        .with(ListDeployments::PAGE_SIZE, 1)?
        .with(ListDeployments::PROJECT_ID, PROJECT)?
        .with(ListDeployments::NAME, "demo-1")?
        .with(ListDeployments::TAGS, &["demo", "tier 2"])?
        .with(ListDeployments::ORDER_BY, "name_asc")?;
    let result = read().exchange(list, Method::Get,
        &format!("{BASE}/deployments?page=2&page_size=1&order_by=name_asc&project_id={PROJECT}&name=demo-1&tags=demo&tags=tier%202"),
        None, &format!(r#"{{"deployments":[{}],"total_count":2}}"#, deployment()));
    assert_eq!(result.page().map(Page::count), Some(1));
    let current = get_deployment(&deployment())?;
    let removed = approved(&Review::Delete(&current)).exchange(
        DeleteDeployment::request(POOL)?,
        Method::Delete,
        &format!("{BASE}/deployments/{POOL}"),
        None,
        &deployment().replace("ready", "deleting"),
    );
    assert!(
        removed
            .data()?
            .get(Deployment::STATUS)?
            .required()?
            .inspect(|v| v == "deleting")?
    );
    Ok(())
}

fn create<'a>(
    endpoints: &'a [&'a Record<'a, EndpointSpec>],
    precision: &'a Record<'a, DeploymentQuantizationInput>,
) -> Result<Record<'a, CreateDeployment>> {
    CreateDeployment::request("demo-1", PROJECT, MODEL, "L4", 2, 2, endpoints)?
        .with(CreateDeployment::QUANTIZATION, precision)?
        .with(CreateDeployment::TAGS, &["demo", "tier 2"])?
        .with(CreateDeployment::ACCEPT_EULA, true)
}

#[test]
fn provision_reviewed_capacity_then_scale_and_clear_tags() -> Result<()> {
    let checked = get_model(&model())?;
    let license = terms(&checked)?;
    let catalog = offers(offer())?;
    let plan = capacity(&checked, &catalog, &license);
    let public = Public::object()?;
    let network = Private::object()?.with(Private::PRIVATE_NETWORK_ID, NETWORK)?;
    let first = EndpointSpec::object()?.with(EndpointSpec::PUBLIC_NETWORK, &public)?;
    let second = EndpointSpec::object()?
        .with(EndpointSpec::PRIVATE_NETWORK, &network)?
        .with(EndpointSpec::DISABLE_AUTH, true)?;
    let bits = DeploymentQuantizationInput::object(8)?;
    let choices = exposures();
    let review = Review::Create {
        name: "demo-1",
        capacity: plan,
        endpoints: &choices,
    };
    let body = format!(
        r#"{{"name":"demo-1","project_id":"{PROJECT}","model_id":"{MODEL}","accept_eula":true,"node_type_name":"L4","tags":["demo","tier 2"],"min_size":2,"max_size":2,"endpoints":[{{"public_network":{{}}}},{{"private_network":{{"private_network_id":"{NETWORK}"}},"disable_auth":true}}],"quantization":{{"bits":8}}}}"#
    );
    let pending = deployment()
        .replace("ready", "creating")
        .replace(r#""size":2"#, r#""size":0"#);
    let result = approved(&review).exchange(
        create(&[&first, &second], &bits)?,
        Method::Post,
        &format!("{BASE}/deployments"),
        Some(&body),
        &pending,
    );
    assert_eq!(result.data()?.get(Deployment::SIZE)?.required()?, 0);
    let current = get_deployment(&deployment())?;
    let choice = Review::Update {
        current: &current,
        capacity: Capacity {
            replicas: 3,
            ..plan
        },
    };
    let request = UpdateDeployment::request(POOL)?
        .with(UpdateDeployment::MAX_SIZE, 3)?
        .with(UpdateDeployment::MIN_SIZE, 3)?
        .with(UpdateDeployment::TAGS, &[])?
        .with(UpdateDeployment::NAME, "demo-2")?;
    let changed = deployment()
        .replace("ready", "scaling")
        .replace("demo-1", "demo-2")
        .replace(r#""demo","tier 2""#, "")
        .replace(r#"_size":2"#, r#"_size":3"#);
    let result = approved(&choice).exchange(
        request,
        Method::Patch,
        &format!("{BASE}/deployments/{POOL}"),
        Some(r#"{"name":"demo-2","tags":[],"min_size":3,"max_size":3}"#),
        &changed,
    );
    assert_eq!(result.data()?.get(Deployment::MAX_SIZE)?.required()?, 3);
    approved(&choice).rejects(
        &UpdateDeployment::request(OTHER)?.with(UpdateDeployment::MAX_SIZE, 3)?,
        ContractError::Scope,
    );
    Ok(())
}

#[test]
fn model_switch_requires_the_target_model_and_precision() -> Result<()> {
    let current = get_deployment(&deployment())?;
    let replacement = model()
        .replace(MODEL, OTHER)
        .replace("lab/test-1", "demo/two")
        .replace(r#""has_eula":true"#, r#""has_eula":false"#);
    let next = read().exchange(
        GetModel::request(OTHER)?,
        Method::Get,
        &format!("{BASE}/models/{OTHER}"),
        None,
        &replacement,
    );
    let nodes = offers(offer())?;
    let choice = Review::Update {
        current: &current,
        capacity: Capacity {
            model: &next,
            offers: &nodes,
            node_type: "L4",
            replicas: 2,
            quantization_bits: Some(16),
            allow_beta: false,
            allow_low_stock: false,
            accepted: None,
        },
    };
    let cx = approved(&choice);
    let native = DeploymentQuantizationInput::object(16)?;
    let switch = UpdateDeployment::request(POOL)?
        .with(UpdateDeployment::MODEL_ID, OTHER)?
        .with(UpdateDeployment::QUANTIZATION, &native)?;
    let updated = deployment()
        .replace(MODEL, OTHER)
        .replace("lab/test-1", "demo/two")
        .replace("ready", "deploying")
        .replace(r#""bits":8"#, r#""bits":16"#);
    for incorrect in [
        updated.replace(OTHER, MODEL),
        updated.replace("demo/two", "lab/test-1"),
        updated.replace("16", "8"),
        updated.replace(NETWORK, OTHER),
        updated.replace("public.example", "other.example"),
        updated.replace("true", "false"),
        updated.replace("demo-1", "other"),
        updated.replace("tier 2", "changed"),
    ] {
        malformed(cx, &switch, &incorrect);
    }
    cx.rejects(
        &UpdateDeployment::request(POOL)?.with(UpdateDeployment::MODEL_ID, "not-an-id")?,
        ContractError::Value,
    );
    cx.rejects(
        &UpdateDeployment::request(POOL)?.with(UpdateDeployment::NAME, "new")?,
        ContractError::Scope,
    );
    let body = format!(r#"{{"model_id":"{OTHER}","quantization":{{"bits":16}}}}"#);
    let result = cx.exchange(
        switch,
        Method::Patch,
        &format!("{BASE}/deployments/{POOL}"),
        Some(&body),
        &updated,
    );
    assert!(
        result
            .data()?
            .get(Deployment::MODEL_ID)?
            .required()?
            .inspect(|id| id == OTHER)?
    );
    Ok(())
}

#[test]
fn no_independent_terms_no_unsupported_size_precision_or_offer() -> Result<()> {
    let checked = get_model(&model())?;
    let license = terms(&checked)?;
    let catalog = offers(offer())?;
    let plan = capacity(&checked, &catalog, &license);
    let public = Public::object()?;
    let first = EndpointSpec::object()?.with(EndpointSpec::PUBLIC_NETWORK, &public)?;
    let specs = [&first];
    let choices = exposures();
    let endpoints = choices.first_chunk::<1>().ok_or(ContractError::Missing)?;
    let choice = Review::Create {
        name: "demo-1",
        capacity: plan,
        endpoints,
    };
    let cx = approved(&choice);
    let bits = DeploymentQuantizationInput::object(8)?;
    let request = create(&specs, &bits)?;
    let parameters =
        |min, max| CreateDeployment::request("demo-1", PROJECT, MODEL, "L4", min, max, &specs);
    read().rejects(&request, ContractError::Intent);
    cx.rejects(&parameters(0, 0)?, ContractError::Value);
    cx.rejects(&parameters(2, 3)?, ContractError::Combination);
    cx.rejects(&parameters(1, 1)?, ContractError::Intent);
    cx.rejects(
        &parameters(2, 2)?.with(CreateDeployment::QUANTIZATION, &bits)?,
        ContractError::Intent,
    );
    cx.rejects(
        &CreateDeployment::request("demo-1", PROJECT, MODEL, "L4", 2, 2, &[])?,
        ContractError::Value,
    );
    let bad = DeploymentQuantizationInput::object(4)?;
    cx.rejects(&create(&specs, &bad)?, ContractError::Intent);
    let blocked = Capacity {
        quantization_bits: Some(4),
        ..plan
    };
    approved(&Review::Create {
        name: "demo-1",
        capacity: blocked,
        endpoints,
    })
    .rejects(&create(&specs, &bad)?, ContractError::Intent);
    let low = offers(&offer().replace("available", "low_stock"))?;
    let beta = offers(&offer().replace(r#""beta":false"#, r#""beta":true"#))?;
    let out = offers(&offer().replace("available", "out_of_stock"))?;
    let preparing = get_model(&model().replace("ready", "downloading"))?;
    for (capacity, error) in [
        (
            Capacity {
                accepted: None,
                ..plan
            },
            ContractError::Intent,
        ),
        (
            Capacity {
                accepted: Some(Acceptance {
                    model: rid(OTHER),
                    terms: &license,
                }),
                ..plan
            },
            ContractError::Scope,
        ),
        (
            Capacity {
                node_type: "H100",
                ..plan
            },
            ContractError::Scope,
        ),
        (
            Capacity {
                model: &preparing,
                ..plan
            },
            ContractError::Intent,
        ),
        (
            Capacity {
                offers: &low,
                ..plan
            },
            ContractError::Intent,
        ),
        (
            Capacity {
                offers: &beta,
                ..plan
            },
            ContractError::Intent,
        ),
        (
            Capacity {
                offers: &out,
                allow_low_stock: true,
                ..plan
            },
            ContractError::Intent,
        ),
    ] {
        approved(&Review::Create {
            name: "demo-1",
            capacity,
            endpoints,
        })
        .rejects(&request, error);
    }
    malformed(cx, &request, &deployment());
    malformed(cx, &request, &one_endpoint().replace("false", "true"));
    malformed(cx, &request, &one_endpoint().replace(MODEL, OTHER));
    Ok(())
}

#[test]
fn no_pending_writes_or_changes_outside_capacity_review() -> Result<()> {
    let checked = get_model(&model())?;
    let license = terms(&checked)?;
    let catalog = offers(offer())?;
    let plan = capacity(&checked, &catalog, &license);
    for state in [
        "scaling",
        "locked",
        "deleting",
        "deleted",
        "creating",
        "deploying",
        "unknown_status",
    ] {
        let current = get_deployment(&deployment().replace("ready", state))?;
        approved(&Review::Update {
            current: &current,
            capacity: plan,
        })
        .rejects(
            &UpdateDeployment::request(POOL)?.with(UpdateDeployment::NAME, "new")?,
            ContractError::Intent,
        );
        approved(&Review::Delete(&current))
            .rejects(&DeleteDeployment::request(POOL)?, ContractError::Intent);
    }
    let current = get_deployment(&deployment())?;
    let edit = Review::Update {
        current: &current,
        capacity: plan,
    };
    let cx = approved(&edit);
    cx.rejects(&UpdateDeployment::request(POOL)?, ContractError::Missing);
    cx.rejects(
        &UpdateDeployment::request(POOL)?.with_null(UpdateDeployment::MODEL_ID)?,
        ContractError::Value,
    );
    cx.rejects(
        &UpdateDeployment::request(POOL)?.with(UpdateDeployment::MIN_SIZE, 1)?,
        ContractError::Combination,
    );
    cx.rejects(
        &UpdateDeployment::request(POOL)?.with(UpdateDeployment::TAGS, &["one", "one"])?,
        ContractError::Duplicate,
    );
    cx.rejects(
        &UpdateDeployment::request(POOL)?.with(UpdateDeployment::TAGS, &["one\n"])?,
        ContractError::Value,
    );
    cx.rejects(&DeleteDeployment::request(POOL)?, ContractError::Intent);
    let destroy = Review::Delete(&current);
    let request = DeleteDeployment::request(POOL)?;
    let cx = approved(&destroy);
    cx.rejects(&DeleteDeployment::request(OTHER)?, ContractError::Scope);
    malformed(cx, &request, &deployment());
    malformed(
        cx,
        &request,
        &deployment()
            .replace("ready", "deleted")
            .replace(MODEL, OTHER),
    );
    for broken in [
        deployment().replace(r#""max_size":2"#, r#""max_size":3"#),
        deployment().replace(r#""size":2"#, r#""size":1"#),
        deployment().replace("ready", "running"),
        deployment().replace(POOL, OTHER),
        deployment().replace("fr-par", "nl-ams"),
        deployment().replace("fr-par/deployments", "fr-par/models"),
        deployment().replace(r#""bits":8"#, r#""bits":0"#),
        deployment().replace(r#""status":"ready""#, r#""status":"ready","created_at":"2026-01-02T00:00:00Z","updated_at":"2026-01-01T00:00:00Z""#),
    ] {
        malformed(read(), &GetDeployment::request(POOL)?, &broken);
    }
    Ok(())
}

#[test]
fn scaling_has_a_separate_spend_review_and_remote_precondition() -> Result<()> {
    let checked = get_model(&model())?;
    let license = terms(&checked)?;
    let catalog = offers(offer())?;
    let observed = get_deployment(&deployment())?;
    let choice = Review::Update {
        current: &observed,
        capacity: Capacity {
            replicas: 3,
            ..capacity(&checked, &catalog, &license)
        },
    };
    let cx = approved(&choice);
    let change = UpdateDeployment::request(POOL)?
        .with(UpdateDeployment::MIN_SIZE, 3)?
        .with(UpdateDeployment::MAX_SIZE, 3)?;
    let client = cx.client::<UpdateDeployment>(&[]);
    let prepared = client.prepare(&change, cx.intent)?;
    let mut storage = PlanStorage::new();
    for wrong in [Risk::Read, Risk::BillableMutation, Risk::Destructive] {
        assert!(prepared.review(decision(wrong), &mut storage).is_err());
    }
    for state in [
        RemoteState::NoChange,
        RemoteState::Unsatisfied,
        RemoteState::Unchecked,
    ] {
        let mut confirmation = decision(UpdateDeployment::RISK);
        let Decision::Confirm { remote, .. } = &mut confirmation else {
            return Err(ContractError::Intent);
        };
        *remote = state;
        assert!(prepared.review(confirmation, &mut storage).is_err());
    }
    assert!(client.transport.is_complete());
    malformed(cx, &change, &deployment());
    Ok(())
}
