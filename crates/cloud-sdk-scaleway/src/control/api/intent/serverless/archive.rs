use super::*;
use crate::endpoint::{ReturnedUrl, S3Address};
use cloud_sdk::transport::{MAX_ENDPOINT_HOST_BYTES, RequestTarget};

pub(super) fn check(s: Subject<'_>, op: &str, change: Change<'_>) -> Result<()> {
    let (function, address) = match (op, change) {
        ("GetFunctionUploadURL", Change::Upload(id, bytes, address)) => {
            if !(1..=104_857_600).contains(&bytes) {
                return Err(ContractError::Limit);
            }
            confirm(
                s.get("content_length")
                    .ok_or(ContractError::Missing)?
                    .integer()?
                    == i128::from(bytes),
            )?;
            (id, address)
        }
        ("GetFunctionDownloadURL", Change::Download(id, address)) => (id, address),
        _ => return Err(ContractError::Intent),
    };
    target(s, "function_id", function)?;
    valid(!matches!(address, S3Address::Regional))
}

pub(super) fn response(s: Subject<'_>, data: &Value) -> Result<()> {
    let (address, length) = match *approval(s, Track::FunctionsBeta1)? {
        Change::Upload(_, bytes, address) => (address, Some(bytes)),
        Change::Download(_, address) => (address, None),
        _ => return Err(ContractError::Intent),
    };
    let mut buffer = [0; MAX_ENDPOINT_HOST_BYTES];
    let project = s.account().project().ok_or(ContractError::Scope)?;
    let expected = Destination::s3(project, locality(s)?, address, &mut buffer)
        .map_err(|_| ContractError::Scope)?;
    // The returned URL and query always remain protected data. The only trusted
    // authority is derived from the caller's region, bucket and addressing mode.
    data.required("url")?.with_text(|v| {
        let url = ReturnedUrl::new(v).map_err(|_| ContractError::Value)?;
        let rest = v.strip_prefix("https://").ok_or(ContractError::Value)?;
        let (_, path) = rest.split_at(rest.find('/').ok_or(ContractError::Value)?);
        let target = RequestTarget::new(path).map_err(|_| ContractError::Value)?;
        let bare = path.split('?').next().ok_or(ContractError::Value)?;
        if matches!(address, S3Address::Path(_)) && bare.split('/').nth(2).is_none() {
            return Err(ContractError::Value);
        }
        if bare.ends_with('/')
            || bare.contains("//")
            || bare.contains('%')
            || bare.split('/').any(|p| matches!(p, "." | ".."))
        {
            return Err(ContractError::Value);
        }
        url.verify_target(expected.bind(target).map_err(|_| ContractError::Scope)?)
            .map_err(|_| ContractError::Scope)
    })??;
    if let Some(headers) = result::present(data, "headers")? {
        let mut seen = [false; 5];
        output::visit(headers, |name, values| {
            let names = [
                "content-length",
                "content-type",
                "content-md5",
                "x-amz-content-sha256",
                "x-amz-checksum-sha256",
            ];
            let index = names
                .iter()
                .position(|k| name.eq_ignore_ascii_case(k))
                .ok_or(ContractError::Value)?;
            let flag = seen.get_mut(index).ok_or(ContractError::Limit)?;
            if core::mem::replace(flag, true) {
                return Err(ContractError::Duplicate);
            }
            let [item] = values.array()? else {
                return Err(ContractError::Value);
            };
            item.with_text(|v| {
                text(v, 1024)?;
                valid(v.trim() == v && v.is_ascii())?;
                if name.eq_ignore_ascii_case("content-length") {
                    let bytes = crate::wire::scalar::parse_u64(v)?;
                    valid(bytes <= 104_857_600 && length.is_none_or(|n| n == bytes))
                } else if name.eq_ignore_ascii_case("content-type") {
                    valid(matches!(v, "application/zip" | "application/octet-stream"))
                } else {
                    Ok(())
                }
            })?
        })?;
    }
    Ok(())
}
