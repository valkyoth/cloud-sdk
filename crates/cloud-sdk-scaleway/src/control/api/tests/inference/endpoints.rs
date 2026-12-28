use super::*;

#[test]
fn remove_exactly_one_of_several_addresses() -> Result<()> {
    let current = get_deployment(&deployment())?;
    let reply = approved(&Review::RemoveEndpoint {
        current: &current,
        endpoint: rid(PRIVATE),
    })
    .exchange(
        DeleteEndpoint::request(PRIVATE)?,
        Method::Delete,
        &format!("{BASE}/endpoints/{PRIVATE}"),
        None,
        "",
    );
    assert!(reply.data().is_err());
    Ok(())
}

// Synthetic DER framing, not a certificate or trust anchor.
const PEM: &str = "LS0tLS1CRUdJTiBDRVJUSUZJQ0FURS0tLS0tCk1FQXdQZ0FBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUEKLS0tLS1FTkQgQ0VSVElGSUNBVEUtLS0tLQo=";

fn file(content: &str) -> String {
    format!(
        r#"{{"name":"deployment.pem","content_type":"application/x-pem-file","content":"{content}"}}"#
    )
}

#[test]
fn provision_private_network_then_restore_iam_and_read_ca() -> Result<()> {
    let before = get_deployment(&one_endpoint())?;
    let network = Private::object()?.with(Private::PRIVATE_NETWORK_ID, NETWORK)?;
    let spec = EndpointSpec::object()?
        .with(EndpointSpec::PRIVATE_NETWORK, &network)?
        .with(EndpointSpec::DISABLE_AUTH, true)?;
    let choice = Review::AddEndpoint {
        current: &before,
        exposure: exposures()[1],
    };
    let request = CreateEndpoint::request(POOL, &spec)?;
    let body = format!(
        r#"{{"deployment_id":"{POOL}","endpoint":{{"private_network":{{"private_network_id":"{NETWORK}"}},"disable_auth":true}}}}"#
    );
    let response = approved(&choice).exchange(
        request,
        Method::Post,
        &format!("{BASE}/endpoints"),
        Some(&body),
        &private(),
    );
    assert!(
        response
            .data()?
            .get(inf::Endpoint::DISABLE_AUTH)?
            .required()?
    );
    let current = get_deployment(&deployment())?;
    let restore = Review::Authentication {
        current: &current,
        endpoint: rid(PRIVATE),
        disable_auth: false,
    };
    let reply = approved(&restore).exchange(
        UpdateEndpoint::request(PRIVATE, false)?,
        Method::Patch,
        &format!("{BASE}/endpoints/{PRIVATE}"),
        Some(r#"{"disable_auth":false}"#),
        &private().replace("true", "false"),
    );
    assert!(!reply.data()?.get(inf::Endpoint::DISABLE_AUTH)?.required()?);
    let refreshed = get_deployment(&deployment().replace("true", "false"))?;
    let ca = approved(&Review::Certificate(&refreshed)).exchange(
        GetDeploymentCertificate::request(POOL)?,
        Method::Get,
        &format!("{BASE}/deployments/{POOL}/certificate"),
        None,
        &file(PEM),
    );
    assert!(
        ca.data()?
            .get(inf::File::NAME)?
            .required()?
            .inspect(|v| v == "deployment.pem")?
    );
    Ok(())
}

#[test]
fn private_ca_requires_existing_network_and_valid_framing() -> Result<()> {
    let current = get_deployment(&deployment())?;
    let public_only = get_deployment(&one_endpoint())?;
    let request = GetDeploymentCertificate::request(POOL)?;
    read().rejects(&request, ContractError::Intent);
    approved(&Review::Certificate(&public_only)).rejects(&request, ContractError::Combination);
    let review = Review::Certificate(&current);
    let cx = approved(&review);
    cx.rejects(
        &GetDeploymentCertificate::request(OTHER)?,
        ContractError::Scope,
    );
    for broken in [
        file(""),
        file("not-base64"),
        file("LS0tLS1CRUdJTiBQUklWQVRFIEtFWS0tLS0t"),
        file(
            "LS0tLS1CRUdJTiBDRVJUSUZJQ0FURS0tLS0tCk1FQXdBUT09Ci0tLS0tRU5EIENFUlRJRklDQVRFLS0tLS0K",
        ),
        file(PEM).replace("deployment.pem", "../deployment.pem"),
        file(PEM).replace("application/x-pem-file", "text/html"),
        file(&"AAAA".repeat(16_385)),
    ] {
        malformed(cx, &request, &broken);
    }
    Ok(())
}

#[test]
fn explicit_network_and_auth_required_for_changes() -> Result<()> {
    let current = get_deployment(&one_endpoint())?;
    let network = Private::object()?.with(Private::PRIVATE_NETWORK_ID, NETWORK)?;
    let choice = Review::AddEndpoint {
        current: &current,
        exposure: exposures()[1],
    };
    let cx = approved(&choice);
    let details = Public::object()?;
    let first = EndpointSpec::object()?.with(EndpointSpec::PUBLIC_NETWORK, &details)?;
    let second = EndpointSpec::object()?.with(EndpointSpec::PRIVATE_NETWORK, &network)?;
    let both = EndpointSpec::object()?
        .with(EndpointSpec::PRIVATE_NETWORK, &network)?
        .with(EndpointSpec::PUBLIC_NETWORK, &details)?;
    cx.rejects(
        &CreateEndpoint::request(POOL, &both)?,
        ContractError::Combination,
    );
    cx.rejects(
        &CreateEndpoint::request(POOL, &first)?,
        ContractError::Intent,
    );
    cx.rejects(
        &CreateEndpoint::request(POOL, &second)?,
        ContractError::Intent,
    );
    cx.rejects(
        &CreateEndpoint::request(POOL, &EndpointSpec::object()?)?,
        ContractError::Combination,
    );
    let empty = Private::object()?;
    let incomplete = EndpointSpec::object()?.with(EndpointSpec::PRIVATE_NETWORK, &empty)?;
    cx.rejects(
        &CreateEndpoint::request(POOL, &incomplete)?,
        ContractError::Missing,
    );
    let duplicate = Review::AddEndpoint {
        current: &current,
        exposure: exposures()[0],
    };
    approved(&duplicate).rejects(
        &CreateEndpoint::request(POOL, &first)?,
        ContractError::Duplicate,
    );
    let private_spec = second.with(EndpointSpec::DISABLE_AUTH, true)?;
    cx.rejects(
        &CreateEndpoint::request(OTHER, &private_spec)?,
        ContractError::Scope,
    );
    let request = CreateEndpoint::request(POOL, &private_spec)?;
    for broken in [
        private().replace(PRIVATE, PUBLIC),
        private().replace(NETWORK, OTHER),
        private().replace("true", "false"),
        private().replace("https://", "http://"),
        private().replace("example.invalid", "example.invalid/?access=opaque"),
        private().replace("https://", "https://user@"),
        private().replace("https://private.example.invalid", ""),
    ] {
        malformed(cx, &request, &broken);
    }
    for broken in [
        deployment().replace(PRIVATE, PUBLIC),
        deployment().replace(&private(), &public().replace(PUBLIC, OTHER)),
        deployment().replace(r#""public_network":{},"#, ""),
        deployment().replace(&format!("{},{}", private(), public()), ""),
        deployment().replace(
            "https://public.example.invalid/v1",
            "https://private.example.invalid",
        ),
    ] {
        malformed(read(), &GetDeployment::request(POOL)?, &broken);
    }
    Ok(())
}

#[test]
fn prior_network_and_endpoint_identity_are_not_interchangeable() -> Result<()> {
    let current = get_deployment(&deployment())?;
    let public_only = get_deployment(&one_endpoint())?;
    let one = Review::RemoveEndpoint {
        current: &public_only,
        endpoint: rid(PUBLIC),
    };
    approved(&one).rejects(
        &DeleteEndpoint::request(PUBLIC)?,
        ContractError::Combination,
    );
    approved(&one).rejects(&DeleteEndpoint::request(PRIVATE)?, ContractError::Scope);
    let absent = Review::RemoveEndpoint {
        current: &public_only,
        endpoint: rid(PRIVATE),
    };
    approved(&absent).rejects(&DeleteEndpoint::request(PRIVATE)?, ContractError::Scope);

    let change = Review::Authentication {
        current: &current,
        endpoint: rid(PRIVATE),
        disable_auth: false,
    };
    let cx = approved(&change);
    cx.rejects(
        &UpdateEndpoint::request(PRIVATE, true)?,
        ContractError::Intent,
    );
    cx.rejects(
        &UpdateEndpoint::request(PUBLIC, false)?,
        ContractError::Scope,
    );
    cx.rejects(&DeleteEndpoint::request(PRIVATE)?, ContractError::Intent);
    let request = UpdateEndpoint::request(PRIVATE, false)?;
    let changed = private().replace("true", "false");
    for broken in [
        private(),
        public(),
        changed.replace(NETWORK, OTHER),
        changed.replace(PRIVATE, OTHER),
        changed.replace("private.example", "other.example"),
    ] {
        malformed(cx, &request, &broken);
    }
    Ok(())
}
