use super::intent::Subject;
use super::schema::{Collection, Pages, Paging, Reply, Total};
use super::*;
use crate::control::execute::{MAX_BODY_BYTES, Metadata, Response};
use crate::progress::{PageObservation, PageScope, ProgressError};
use crate::wire::json;
use cloud_sdk_sanitization::SecretBoxBytes;
use core::marker::PhantomData;

/// A schema-, scope- and HTTP-checked response. A success can still describe a
/// pending task: always inspect the operation's state and per-item outcomes.
#[must_use]
pub struct ControlResponse<O: Operation> {
    pub(super) archive: Option<archives::Binding>,
    data: Option<Value>,
    raw: Option<SecretBoxBytes>,
    metadata: Metadata,
    page: Option<Page>,
    marker: PhantomData<O>,
}

impl<O: Operation> fmt::Debug for ControlResponse<O> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("ControlResponse([redacted])")
    }
}

impl<O: Operation> ControlResponse<O> {
    pub(super) fn continuation(&self) -> Result<Option<&Value>> {
        let data = self.data.as_ref().ok_or(ContractError::Missing)?;
        Ok(data
            .get("next_page_token")?
            .filter(|v| v.kind() != json::Kind::Null))
    }

    /// Access the typed JSON object. Empty and raw successes have none.
    pub fn data(&self) -> Result<View<'_, O::Output>> {
        View::new(self.data.as_ref().ok_or(ContractError::Missing)?)
    }

    /// The actual HTTP status and retained rate/total evidence.
    #[must_use]
    pub const fn metadata(&self) -> Metadata {
        self.metadata
    }

    /// Traversal evidence when the operation has countable pages.
    #[must_use]
    pub const fn page(&self) -> Option<Page> {
        self.page
    }
}

impl ControlResponse<instance::v1::api::GetServerUserData> {
    /// Examine the original bytes without assuming UTF-8 or JSON. The SDK
    /// clears its copy on drop. Never log the bytes; clear any copies you make.
    ///
    /// ```compile_fail
    /// # use cloud_sdk_scaleway::control::{ControlResponse, instance::v1::api::GetServerUserData};
    /// fn retain(response: &ControlResponse<GetServerUserData>) -> Option<&[u8]> {
    ///     response.with_user_data(|bytes| bytes).ok()
    /// }
    /// ```
    pub fn with_user_data<T>(&self, inspect: impl FnOnce(&[u8]) -> T) -> Result<T> {
        Ok(self
            .raw
            .as_ref()
            .ok_or(ContractError::Missing)?
            .with_secret(inspect))
    }
}

/// Validated observations for exactly one page. No URL is followed.
#[derive(Clone, Copy, Debug)]
pub struct Page {
    operation: OperationId,
    count: usize,
    bytes: u64,
    body_total: Option<u64>,
    header_total: Option<u64>,
}

impl Page {
    /// Actual item count, not the requested page size.
    #[must_use]
    pub const fn count(self) -> usize {
        self.count
    }

    /// Validated count, if reported by this traversal style.
    #[must_use]
    pub fn total(self) -> Option<u64> {
        self.body_total.or(self.header_total)
    }

    /// Combine with the traversal's original filter, locality and account identity.
    /// The caller must ensure the selection still represents that exact request.
    pub fn observation(
        self,
        scope: PageScope<'_>,
    ) -> core::result::Result<PageObservation<'_>, ProgressError> {
        if self.operation != scope.operation() {
            return Err(ProgressError::ScopeMismatch);
        }
        PageObservation::from_checked(
            scope,
            self.count,
            self.bytes,
            self.body_total,
            self.header_total,
        )
    }
}

pub(super) fn decode<O: Operation>(
    subject: Subject<'_>,
    response: Response<'_>,
) -> Result<ControlResponse<O>> {
    let metadata = response.metadata();
    let spec = &O::SPEC;
    // Two Instance product listings attach advisory Link headers to
    // ordinary numbered pages. Never parse, expose or follow that text.
    let catalog_link = matches!(
        O::ID,
        instance::v1::api::ListServersTypes::ID | instance::v1::api::ListVolumesTypes::ID
    );
    if spec.pages.is_some()
        && response.checked().with_headers(|h| {
            h.get("location").is_some() || (!catalog_link && h.get("link").is_some())
        })
    {
        return Err(ContractError::Value);
    }
    response.into_checked().decode_owned(|observed| {
        let bytes = observed.body();
        let mut raw = None;
        let data = match spec.reply {
            Reply::Empty204 | Reply::Empty2xx if bytes.is_empty() => None,
            Reply::Binary200 => {
                if spec.key != "instance/v1/Api/GetServerUserData" {
                    return Err(ContractError::Route);
                }
                if bytes.len() > MAX_BODY_BYTES {
                    return Err(ContractError::Limit);
                }
                raw = Some(
                    SecretBoxBytes::try_from_slice(bytes, MAX_BODY_BYTES)
                        .map_err(|_| ContractError::Allocation)?,
                );
                None
            }
            Reply::Json200 | Reply::Json201 | Reply::Json2xx => {
                let value = json::decode(bytes, MAX_BODY_BYTES)?;
                validation::response::<O>(&value)?;
                subject.check_result(spec, &value)?;
                Some(value)
            }
            _ => return Err(ContractError::Value),
        };
        let page = match spec.pages {
            Some(profile) => pagination(
                profile,
                spec.operation,
                subject,
                metadata,
                bytes.len(),
                data.as_ref().ok_or(ContractError::Missing)?,
            )?,
            None => None,
        };
        Ok(ControlResponse {
            archive: archives::binding::<O>(subject)?,
            data,
            raw,
            metadata,
            page,
            marker: PhantomData,
        })
    })
}

fn pagination(
    profile: Pages,
    operation: OperationId,
    subject: Subject<'_>,
    metadata: Metadata,
    bytes: usize,
    value: &Value,
) -> Result<Option<Page>> {
    let collection = value.required(profile.name)?;
    let count = match profile.kind {
        Collection::Array => collection.array()?.len(),
        Collection::Map => {
            let mut n = 0usize;
            output::visit(collection, |_, _| {
                n = n.checked_add(1).ok_or(ContractError::Limit)?;
                Ok(())
            })?;
            n
        }
        Collection::File => return Ok(None),
    };
    let requested = match profile.style {
        Paging::PageSize | Paging::PageToken => subject.query("page_size"),
        Paging::PerPage => subject.query("per_page"),
    };
    let max = requested
        .map(Part::integer)
        .transpose()?
        .unwrap_or(i128::from(profile.maximum));
    if i128::try_from(count).map_err(|_| ContractError::Limit)? > max {
        return Err(ContractError::Limit);
    }
    let body_total = value
        .get("total_count")?
        .map(validation::unsigned)
        .transpose()?;
    let header_total = metadata.total_count;
    let total = body_total.or(header_total);
    if let (Some(a), Some(b)) = (body_total, header_total)
        && a != b
    {
        return Err(ContractError::Value);
    }
    match profile.total {
        Total::Body if body_total.is_none() => return Err(ContractError::Missing),
        Total::Header if header_total.is_none() => return Err(ContractError::Missing),
        Total::Absent if total.is_some() => return Err(ContractError::Value),
        _ => {}
    }
    if profile.style == Paging::PageToken
        && let Some(cursor) = value
            .get("next_page_token")?
            .filter(|v| v.kind() != json::Kind::Null)
    {
        cursor.with_text(|token| {
            if !token.is_empty()
                && (count == 0
                    || token.contains(char::is_control)
                    || subject.query("page_token").map(Part::text).transpose()? == Some(token))
            {
                return Err(ContractError::Value);
            }
            Ok(())
        })??;
    }
    if total.is_some_and(|n| u64::try_from(count).map_or(true, |c| c > n)) {
        return Err(ContractError::Value);
    }
    Ok(Some(Page {
        operation,
        count,
        bytes: u64::try_from(bytes).map_err(|_| ContractError::Limit)?,
        body_total,
        header_total,
    }))
}
