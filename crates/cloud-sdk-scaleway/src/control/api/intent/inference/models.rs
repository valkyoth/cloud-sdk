use super::*;
use crate::endpoint::{ReturnedUrl, S3Address};
use crate::identity::BucketName;
use api::{Model, VerifyModelResponse};
use cloud_sdk::transport::{MAX_ENDPOINT_HOST_BYTES, RequestTarget};

fn reference(url: &str, owner: ProjectId<'_>) -> Result<()> {
    bound(url.len(), 2048)?;
    let (authority, path) = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("s3://"))
        .and_then(|v| v.split_once('/'))
        .ok_or(ContractError::Value)?;
    let key = path.strip_suffix('/').unwrap_or(path);
    for segment in key.split('/') {
        valid(ResourceName::new(segment).is_ok())?;
    }
    let bucket = |name| BucketName::new(name).map_err(|_| ContractError::Value);
    if url.starts_with("s3://") {
        bucket(authority)?;
        return Ok(());
    }
    let returned = ReturnedUrl::new(url).map_err(|_| ContractError::Value)?;
    if authority == "huggingface.co" {
        return valid(key.split('/').count() == 2);
    }
    // Require a path-style or virtual-hosted Scaleway object, never an
    // arbitrary host ending in a look-alike suffix. No presigned queries.
    let (address, region) = match authority.strip_prefix("s3.") {
        Some(region) if !region.contains(".s3.") => {
            let (name, _) = key.split_once('/').ok_or(ContractError::Value)?;
            (S3Address::Path(bucket(name)?), region)
        }
        _ => {
            let (name, region) = authority.split_once(".s3.").ok_or(ContractError::Value)?;
            (S3Address::VirtualHosted(bucket(name)?), region)
        }
    };
    let region = Region::parse(
        region
            .strip_suffix(".scw.cloud")
            .ok_or(ContractError::Value)?,
    )
    .map_err(|_| ContractError::Value)?;
    let mut host = [0; MAX_ENDPOINT_HOST_BYTES];
    let origin =
        Destination::s3(owner, region, address, &mut host).map_err(|_| ContractError::Scope)?;
    let target = url
        .strip_prefix("https://")
        .and_then(|v| v.strip_prefix(authority))
        .ok_or(ContractError::Value)?;
    let expected = origin
        .bind(RequestTarget::new(target).map_err(|_| ContractError::Value)?)
        .map_err(|_| ContractError::Value)?;
    returned
        .verify_target(expected)
        .map_err(|_| ContractError::Scope)
}

fn source(s: Subject<'_>, approved: SourceReview<'_>) -> Result<()> {
    exact(approved.project == project(s)?)?;
    valid(approved.maximum_bytes > 0)?;
    let source = object(required(s.fields, "source")?)?;
    let url = required(source, "url")?.text()?;
    exact(url == approved.url)?;
    reference(url, approved.project)?;
    match (field(source, "secret"), approved.secret) {
        (None, None) => Ok(()),
        (Some(Part::Text(actual)), Some(secret)) if core::ptr::eq(*actual, secret) => {
            bound(secret.len(), 8192)?;
            valid(!secret.is_empty() && secret.bytes().all(|v| v.is_ascii_graphic()))
        }
        _ => Err(ContractError::Intent),
    }
}

fn verification(
    verified: &ControlResponse<api::VerifyModel>,
    approved: SourceReview<'_>,
) -> Result<()> {
    let report = verified.data()?;
    let size = report.get(VerifyModelResponse::SIZE_BYTES)?.required()?;
    if size > approved.maximum_bytes {
        return Err(ContractError::Limit);
    }
    for node in report.get(VerifyModelResponse::NODES)?.required()?.iter() {
        let options = node?
            .get(api::ModelSupportedNode::QUANTIZATIONS)?
            .required()?;
        for option in options.iter() {
            if option?
                .get(api::ModelSupportedQuantization::ALLOWED)?
                .required()?
            {
                return Ok(());
            }
        }
    }
    Err(ContractError::Combination)
}

pub(super) fn current<'a>(
    s: Subject<'_>,
    model: &'a ControlResponse<GetModel>,
) -> Result<View<'a, Model>> {
    let observed = model.data()?;
    same(
        observed.get(Model::PROJECT_ID)?.required()?,
        project(s)?.as_str(),
    )?;
    same(observed.get(Model::REGION)?.required()?, "fr-par")?;
    if let Some(id) = s.get("model_id") {
        same(observed.get(Model::ID)?.required()?, id.text()?)?;
    }
    Ok(observed)
}

pub(super) fn request(s: Subject<'_>, op: &str, choice: Review<'_>) -> Result<()> {
    match (op, choice) {
        (api::VerifyModel::ID, Review::Verify(approved)) => source(s, approved),
        (
            api::CreateModel::ID,
            Review::Import {
                source: approved,
                name,
                verified,
            },
        ) => {
            exact(name == text(s, "name")?)?;
            valid(!name.split('/').any(|v| matches!(v, "" | "." | "..")))?;
            source(s, approved)?;
            verification(verified, approved)
        }
        (api::GetModelEula::ID, Review::ReadTerms(model)) => {
            consent(current(s, model)?.get(Model::HAS_EULA)?.required()?)
        }
        (api::DeleteModel::ID, Review::DeleteUnusedModel(model)) => {
            let item = current(s, model)?;
            consent(
                item.get(Model::STATUS)?
                    .required()?
                    .inspect(|v| matches!(v, "ready" | "error"))?,
            )
        }
        _ => Err(ContractError::Intent),
    }
}

pub(super) fn validate(s: Subject<'_>, data: &Value) -> Result<()> {
    resource(s, data, "models")?;
    data.required("has_eula")?;
    let status = data.required("status")?;
    valid(status.with_text(|v| {
        matches!(
            v,
            "unknown_status" | "preparing" | "downloading" | "ready" | "error"
        )
    })?)?;
    if let Some(description) = data.get("description")? {
        description.with_text(|v| bound(v.len(), 65_536))??;
    }
    if status.with_text(|v| v == "ready")? {
        valid(validation::unsigned(data.required("size_bytes")?)? > 0)?;
        valid(data.required("parameter_size_bits")?.unsigned()? > 0)?;
    }
    if let Some(groups) = data.get("nodes_support")? {
        let groups = groups.array()?;
        bound(groups.len(), 64)?;
        for group in groups {
            catalog::support(group.required("nodes")?.array()?)?;
        }
    }
    Ok(())
}

pub(super) fn response(s: Subject<'_>, op: &str, data: &Value) -> Result<()> {
    match op {
        GetModel::ID => {
            validate(s, data)?;
            equal(data.required("id")?, text(s, "model_id")?)
        }
        api::CreateModel::ID => {
            validate(s, data)?;
            equal(data.required("name")?, text(s, "name")?)?;
            let Review::Import {
                source, verified, ..
            } = review(s.intent)?
            else {
                return Err(ContractError::Intent);
            };
            let size = verified
                .data()?
                .get(VerifyModelResponse::SIZE_BYTES)?
                .required()?;
            if let Some(bytes) = data.get("size_bytes")? {
                let bytes = validation::unsigned(bytes)?;
                exact(bytes == 0 || bytes == size && bytes <= source.maximum_bytes)?;
            }
            Ok(())
        }
        api::VerifyModel::ID => {
            let Review::Verify(approved) = review(s.intent)? else {
                return Err(ContractError::Intent);
            };
            let size = validation::unsigned(data.required("size_bytes")?)?;
            valid(size > 0)?;
            if size > approved.maximum_bytes {
                return Err(ContractError::Limit);
            }
            catalog::support(data.required("nodes")?.array()?)
        }
        api::GetModelEula::ID => data.required("content")?.with_text(|v| {
            bound(v.len(), 1_048_576)?;
            valid(
                !v.trim().is_empty()
                    && !v
                        .chars()
                        .any(|c| c.is_control() && !matches!(c, '\t' | '\r' | '\n')),
            )
        })?,
        _ => Err(ContractError::Route),
    }
}
