use super::*;
use crate::{identity::ResourceName, wire::scalar::encode_u64};

// Neither URL model echoes the function, project or requested upload size.
// Capture these only after the control response has passed its full contract.
pub(in crate::control::api) struct Binding {
    identities: SecretBoxBytes,
    region: Region,
    content_length: Option<u64>,
}

pub(in crate::control::api) fn binding<O: Operation>(
    subject: Subject<'_>,
) -> super::super::Result<Option<Binding>> {
    let content_length = match O::ID {
        GetFunctionUploadURL::ID => {
            let length = subject
                .query("content_length")
                .ok_or(ContractError::Missing)?;
            Some(u64::try_from(length.integer()?).map_err(|_| ContractError::Limit)?)
        }
        GetFunctionDownloadURL::ID => None,
        _ => return Ok(None),
    };
    let Locality::Regional(region) = subject.destination.locality() else {
        return Err(ContractError::Scope);
    };
    let project = subject.account().project().ok_or(ContractError::Scope)?;
    let function = subject
        .path("function_id")
        .ok_or(ContractError::Missing)?
        .text()?;
    let function = ResourceId::new(function).map_err(|_| ContractError::Scope)?;
    // Both are validated canonical UUIDs, not arbitrary paths or strings.
    let mut identities =
        SecretBoxBytes::try_zeroed(72, 72).map_err(|_| ContractError::Allocation)?;
    identities.with_secret_mut(|ids| {
        let (owner, id) = ids.split_at_mut(36);
        owner.copy_from_slice(project.as_str().as_bytes());
        id.copy_from_slice(function.as_str().as_bytes());
    });
    Ok(Some(Binding {
        identities,
        region,
        content_length,
    }))
}

impl Binding {
    fn matches(&self, project: ProjectId<'_>, function: ResourceId<'_>) -> bool {
        self.identities.with_secret(|ids| {
            let (owner, id) = ids.split_at(36);
            owner == project.as_str().as_bytes() && id == function.as_str().as_bytes()
        })
    }
}

pub(super) fn path(function: ResourceId<'_>, path: &str) -> Result<(), ArchiveError> {
    for component in path.split('/').skip(1) {
        ResourceName::new(component).map_err(|_| ArchiveError::Binding)?;
    }
    // The documented upload key names the function. Other keys are opaque,
    // never evidence of authority; require exact review even for this form.
    if let Some(id) = path
        .rsplit('/')
        .next()
        .and_then(|leaf| leaf.strip_prefix("function-"))
        .and_then(|name| name.strip_suffix(".zip"))
        && id.len() == 36
        && id != function.as_str()
    {
        return Err(ArchiveError::Binding);
    }
    Ok(())
}

impl ArchiveReview<'_> {
    pub(super) fn check(
        &self,
        binding: Option<&Binding>,
        kind: StreamKind,
        url: Presence<Observed<'_>>,
        headers: Presence<Entries<'_, Item<Array<Text>>>>,
    ) -> Result<(), ArchiveError> {
        let binding = binding.ok_or(ArchiveError::Binding)?;
        let project = self
            .destination
            .account()
            .project()
            .ok_or(ArchiveError::Binding)?;
        if kind != self.policy.kind()
            || !binding.matches(project, self.function)
            || self.destination.locality() != Locality::Regional(binding.region)
            || binding.content_length != (kind == StreamKind::FiniteUpload).then_some(self.bytes)
        {
            return Err(ArchiveError::Binding);
        }
        let url = url.required().map_err(|_| ArchiveError::Binding)?;
        let exact = self.target.with_secret(|bytes| {
            let text = core::str::from_utf8(bytes).map_err(|_| ArchiveError::Binding)?;
            let target = RequestTarget::new(text).map_err(|_| ArchiveError::Binding)?;
            let expected = self
                .destination
                .bind(target)
                .map_err(|_| ArchiveError::Binding)?;
            url.inspect(|value| {
                ReturnedUrl::new(value)
                    .and_then(|u| u.verify_target(expected))
                    .is_ok()
            })
            .map_err(|_| ArchiveError::Binding)
        })?;
        if !exact {
            return Err(ArchiveError::Binding);
        }
        self.headers(headers).map_err(|_| ArchiveError::Headers)
    }

    fn headers(
        &self,
        headers: Presence<Entries<'_, Item<Array<Text>>>>,
    ) -> super::super::Result<()> {
        let entries = match headers {
            Presence::Value(entries) => entries,
            Presence::Absent => return Ok(()),
            Presence::Null => return Err(ContractError::Value),
        };
        let length = encode_u64(self.bytes)?;
        let mut length_seen = false;
        let mut type_seen = false;
        entries.visit(|name, values| {
            if self.policy.kind() != StreamKind::FiniteUpload {
                return Err(ContractError::Value);
            }
            // Host and length are synthesized by the neutral adapter. Never
            // forward an arbitrary response header, even if it is signed.
            let (seen, expected) = if name.eq_ignore_ascii_case("content-length") {
                (&mut length_seen, length.as_str())
            } else if name.eq_ignore_ascii_case("content-type") {
                (&mut type_seen, OCTET)
            } else {
                return Err(ContractError::Value);
            };
            let values = values.ok_or(ContractError::Value)?;
            if core::mem::replace(seen, true) || values.len() != 1 {
                return Err(ContractError::Duplicate);
            }
            let value = values.iter().next().ok_or(ContractError::Missing)??;
            if !value.inspect(|v| v == expected)? {
                return Err(ContractError::Value);
            }
            Ok(())
        })
    }
}
