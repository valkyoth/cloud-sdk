use super::*;

fn update<'a>(policy: &'a ContainerPolicy<'a>) -> Change<'a> {
    Change::Container(ContainerChange::Update(existing(), policy))
}

#[test]
fn explicit_image_and_exact_rollout_identity() -> Result<()> {
    let request = RedeployContainer::request(WORK)?;
    for (image, reason) in [
        ("other.example.com/user/image:tag", ContractError::Scope),
        ("rg.nl-ams.scw.cloud/user/image:tag", ContractError::Scope),
        (
            "user@rg.fr-par.scw.cloud/user/image:tag",
            ContractError::Scope,
        ),
        ("rg.fr-par.scw.cloud/user/image", ContractError::Value),
        (
            "rg.fr-par.scw.cloud/user/../image:tag",
            ContractError::Value,
        ),
        (
            "rg.fr-par.scw.cloud/user/image:tag?arg",
            ContractError::Value,
        ),
        (
            "rg.fr-par.scw.cloud/user/image@sha256:a",
            ContractError::Value,
        ),
    ] {
        change(&Change::Container(ContainerChange::Rollout(
            existing(),
            image,
        )))
        .rejects(&request, reason);
    }
    let digest = format!(
        "rg.fr-par.scw.cloud/sample/runner@sha256:{}",
        "a".repeat(64)
    );
    let reviewed = Change::Container(ContainerChange::Rollout(existing(), &digest));
    invalid(
        change(&reviewed),
        &request,
        &container(),
        ContractError::Scope,
    );
    let response = container().replace(IMAGE, &digest);
    invalid(
        change(&reviewed),
        &request,
        &response.replace(NS, OTHER),
        ContractError::Scope,
    );
    let _ = change(&reviewed).exchange(
        request,
        Method::Post,
        &format!("{BASE}/containers/{WORK}/redeploy"),
        Some("{}"),
        &response,
    );
    Ok(())
}

#[test]
fn deploying_or_unreviewed_settings_are_not_authority() -> Result<()> {
    let req = DeleteContainer::request(WORK)?;
    for state in [
        Deployment::Pending,
        Deployment::Locked,
        Deployment::Deleting,
        Deployment::Unknown,
    ] {
        let stale = Workload {
            state,
            ..existing()
        };
        change(&Change::Container(ContainerChange::Delete(stale)))
            .rejects(&req, ContractError::Intent);
    }
    let patch = UpdateContainer::request(WORK)?;
    let policy = ContainerPolicy::default();
    let review = update(&policy);
    change(&review).rejects(&patch, ContractError::Missing);
    change(&review).rejects(
        &patch.with(UpdateContainer::ENABLE_DEFAULT_PUBLIC_ENDPOINT, true)?,
        ContractError::Intent,
    );
    let patch =
        UpdateContainer::request(WORK)?.with(UpdateContainer::ENABLE_PRIVATE_ENDPOINT, true)?;
    let network = ContainerPolicy {
        private_endpoint: Some(true),
        ..policy
    };
    change(&update(&network)).rejects(&patch, ContractError::Combination);
    let memory = ContainerPolicy {
        memory_bytes: Some(128),
        ..policy
    };
    change(&update(&memory)).rejects(
        &UpdateContainer::request(WORK)?.with(UpdateContainer::MEMORY_LIMIT_BYTES, 128)?,
        ContractError::Value,
    );
    for port in [0, 65536] {
        change(&review).rejects(
            &UpdateContainer::request(WORK)?.with(UpdateContainer::PORT, port)?,
            ContractError::Value,
        );
    }
    read().rejects(&ListContainers::request()?, ContractError::Missing);
    Ok(())
}

#[test]
fn probes_scaling_and_response_bounds() -> Result<()> {
    let policy = ContainerPolicy::default();
    let review = update(&policy);
    let probe = UpdateContainerRequestProbeHTTPProbe::object()?
        .with(UpdateContainerRequestProbeHTTPProbe::PATH, "/health")?;
    let settings = UpdateContainerRequestProbe::object()?
        .with(UpdateContainerRequestProbe::HTTP, &probe)?
        .with(UpdateContainerRequestProbe::INTERVAL, "2s")?
        .with(UpdateContainerRequestProbe::TIMEOUT, "3s")?;
    change(&review).rejects(
        &UpdateContainer::request(WORK)?.with(UpdateContainer::STARTUP_PROBE, &settings)?,
        ContractError::Value,
    );
    let scale = ContainerScalingOptionInput::object()?
        .with(ContainerScalingOptionInput::CPU_USAGE_THRESHOLD, 101)?;
    change(&review).rejects(
        &UpdateContainer::request(WORK)?.with(UpdateContainer::SCALING_OPTION, &scale)?,
        ContractError::Value,
    );
    let get = GetContainer::request(WORK)?;
    let http = ContainerProbeHTTPProbeInput::object()?
        .with(ContainerProbeHTTPProbeInput::PATH, "/health")?;
    let probe = ContainerProbeInput::object()?.with(ContainerProbeInput::HTTP, &http)?;
    let _ = change(&review).exchange(
        UpdateContainer::request(WORK)?.with(UpdateContainer::LIVENESS_PROBE, &probe)?,
        Method::Patch,
        &format!("{BASE}/containers/{WORK}"),
        Some(r#"{"liveness_probe":{"http":{"path":"/health"}}}"#),
        &container().replace(
            r#""status""#,
            r#""liveness_probe":{"http":{"path":"/health"}},"status""#,
        ),
    );
    for reply in [container().replace("268435456","1"),container().replace("8080","65536"),
        container().replace(r#""status""#,r#""liveness_probe":{"http":{"path":"/health"},"interval":"2s","timeout":"3s"},"status""#),
        container().replace(r#""status""#,r#""private_endpoint":"https://service.example.com/path","status""#)]{
        invalid(read(),&get,&reply,ContractError::Value);
    }
    let response = namespace().replace(
        r#""status""#,
        r#""registry_endpoint":"rg.nl-ams.scw.cloud/sample","status""#,
    );
    invalid(
        read(),
        &beta_api::GetNamespace::request(NS)?,
        &response,
        ContractError::Scope,
    );
    Ok(())
}

use crate::control::containers::v1beta1::api as beta_api;
