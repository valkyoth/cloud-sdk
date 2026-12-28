use super::*;
use crate::{
    endpoint::{Destination, GenerativePath},
    generative::{ListBatch, rate_scope},
    identity::ProjectId,
    progress::{
        CursorKind, CursorRequest, NextCursor, PageLimits, PageObservation, PageProgress, PageScope,
    },
};
use cloud_sdk::{
    authentication::ScopeValue, operation::OperationId, pagination::CursorDigest,
    transport::ResponseHeaders,
};

record!(BatchList,"One response to a batch listing.",
    object:ListKind=>"object",data:Vec<Batch> =>"data",
    first_id:Option<Text> =>"first_id",last_id:Option<Text> =>"last_id",has_more:bool=>"has_more");

/// C12 scope for `CursorKind::After` and `TotalSource::Absent`.
pub fn batch_scope(project: ProjectId<'_>, mode: GenerativePath) -> Result<PageScope<'_>, Error> {
    let dst = Destination::generative(project, mode).map_err(|_| Error::Binding)?;
    let selection = match mode {
        GenerativePath::Project => "project",
        GenerativePath::DefaultProject => "default",
    };
    PageScope::new(
        rate_scope(project)?,
        OperationId::new("list_batch").map_err(|_| Error::Binding)?,
        dst.identity(),
        ScopeValue::new(selection).map_err(|_| Error::Binding)?,
    )
    .map_err(Error::Progress)
}

/// A checked page retaining its request selection for cursor admission.
#[derive(Debug)]
pub struct BatchPage {
    list: BatchList,
    project: Text,
    mode: GenerativePath,
    after: Option<Text>,
    limit: Option<u8>,
    bytes: u64,
}

impl BatchPage {
    /// Inspect rows without replacing a continuation or changing its scope.
    #[must_use]
    pub const fn list(&self) -> &BatchList {
        &self.list
    }

    /// Consume the C12 reservation for this exact page. Produce a reviewed
    /// collision-resistant digest over the sole accepted next ID, if present.
    pub fn accept(
        &self,
        cursor: CursorRequest<'_, '_, '_>,
        limits: PageLimits,
        digest: impl FnOnce(&[u8]) -> CursorDigest,
    ) -> Result<PageProgress, Error> {
        if cursor.kind() != CursorKind::After
            || self.limit.map(u32::from) != Some(cursor.size())
            || !cursor.with_cursor(|current| match (&self.after, current) {
                (None, None) => true,
                (Some(after), Some(current)) => after.inspect(|s| s.as_bytes() == current),
                _ => false,
            })
        {
            return Err(Error::Binding);
        }
        self.project.inspect(|project| {
            let scope = batch_scope(
                ProjectId::new(project).map_err(|_| Error::Binding)?,
                self.mode,
            )?;
            // Dispatch rejects all continuation and count headers for this profile.
            let page = PageObservation::new(
                scope,
                self.list.data.len(),
                self.bytes,
                None,
                &ResponseHeaders::new(&mut []),
            )
            .map_err(Error::Progress)?;
            let mut scratch = [0; 36];
            let next = if self.list.has_more {
                let id = self.list.last_id.as_ref().ok_or(Error::Schema)?;
                let mut bytes = [0; 36];
                id.inspect(|s| bytes.copy_from_slice(s.as_bytes()));
                Some(
                    NextCursor::transfer_from(scope, &mut bytes, &mut scratch, limits, digest)
                        .map_err(Error::Progress)?,
                )
            } else {
                None
            };
            cursor
                .accept(page, next, Some(self.list.has_more))
                .map_err(Error::Progress)
        })
    }
}

fn corresponds(returned: Option<&Text>, item: Option<&Batch>) -> bool {
    match (returned, item) {
        (Some(id), Some(item)) => id.inspect(|value| item.id.matches(value)),
        (None, None) => true,
        _ => false,
    }
}

pub(super) fn list(
    value: &Value,
    context: Context<'_>,
    request: ListBatch<'_>,
    bytes: usize,
) -> Result<BatchPage, Error> {
    let length = value.required("data")?.array()?.len();
    if length > usize::from(request.limit.unwrap_or(20)) {
        return Err(Error::Limit);
    }
    let list = BatchList::parse(value)?;
    if (list.has_more && length == 0)
        || !corresponds(list.first_id.as_ref(), list.data.first())
        || !corresponds(list.last_id.as_ref(), list.data.last())
    {
        return Err(Error::Schema);
    }
    for (i, item) in list.data.iter().enumerate() {
        item.validate()?;
        if request.after.is_some_and(|id| item.id.matches(id.as_str()))
            || list
                .data
                .iter()
                .take(i)
                .any(|p| item.id.inspect(|id| p.id.matches(id)))
        {
            return Err(Error::Schema);
        }
    }
    let project = context
        .bound
        .destination()
        .account()
        .project()
        .ok_or(Error::Binding)?;
    Ok(BatchPage {
        list,
        project: Text::copy_from(project.as_str())?,
        mode: context.mode,
        after: request
            .after
            .map(|id| Text::copy_from(id.as_str()))
            .transpose()?,
        limit: request.limit,
        bytes: u64::try_from(bytes).map_err(|_| Error::Limit)?,
    })
}
