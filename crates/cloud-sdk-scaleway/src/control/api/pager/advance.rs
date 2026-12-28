use super::*;
use crate::progress::{NextCursor, PageObservation};
use alloc::vec::Vec;
use cloud_sdk::pagination::CursorDigest;
use cloud_sdk_sanitization::SecretBuffer;
use sha2::{Digest, Sha256};

impl<'a> Driver<'a> {
    pub(super) fn next(
        &mut self,
        scope: PageScope<'_>,
    ) -> core::result::Result<Option<Pending<'_, 'a>>, ProgressError> {
        Ok(match self {
            Self::Numbered(pager) => pager.next_request(scope)?.map(Pending::Numbered),
            Self::Cursor(pager) => pager.next_request(scope)?.map(Pending::Cursor),
        })
    }
}

impl Pending<'_, '_> {
    pub(super) fn remaining(&self) -> usize {
        let bytes = match self {
            Self::Numbered(p) => p.remaining_bytes(),
            Self::Cursor(p) => p.remaining_bytes(),
        };
        usize::try_from(bytes).unwrap_or(usize::MAX)
    }

    pub(super) fn accept<O: Operation, E>(
        self,
        scope: PageScope<'_>,
        limits: PageLimits,
        response: &ControlResponse<O>,
    ) -> core::result::Result<(), PageError<E>> {
        let invalid = || PageError::After(ProgressError::InvalidCursor);
        let observation = response
            .page()
            .ok_or(PageError::After(ProgressError::PageRange))?
            .observation(scope)
            .map_err(PageError::After)?;
        match self {
            Self::Numbered(pending) => pending.accept(observation).map_err(PageError::After)?,
            Self::Cursor(pending) => match response.continuation().map_err(|_| invalid())? {
                None => pending
                    .accept(observation, None, None)
                    .map_err(PageError::After)?,
                Some(value) => value
                    .with_text(|token| advance(pending, scope, limits, observation, token))
                    .map_err(|_| invalid())??,
            },
        };
        Ok(())
    }
}

fn advance<E>(
    pending: CursorRequest<'_, '_, '_>,
    scope: PageScope<'_>,
    limits: PageLimits,
    observation: PageObservation<'_>,
    token: &str,
) -> core::result::Result<PageProgress, PageError<E>> {
    if token.is_empty() {
        return pending
            .accept(observation, None, None)
            .map_err(PageError::After);
    }
    if token.len() > limits.max_cursor_bytes() {
        return Err(PageError::After(ProgressError::InvalidCursor));
    }
    // Reserve both regions before copying any protected text. No growth
    // occurs while a cursor is present, even on a rejected observation.
    let len = token.len().checked_mul(2).ok_or(PageError::Allocation)?;
    let mut buffer = Vec::new();
    buffer
        .try_reserve_exact(len)
        .map_err(|_| PageError::Allocation)?;
    buffer.resize(len, 0u8);
    let mut storage = SecretBuffer::new(&mut buffer);
    let (source, scratch) = storage
        .as_mut_slice()
        .split_at_mut_checked(token.len())
        .ok_or(PageError::Allocation)?;
    source.copy_from_slice(token.as_bytes());
    let next = NextCursor::transfer_from(scope, source, scratch, limits, |bytes| {
        CursorDigest::new(Sha256::digest(bytes).into())
    })
    .map_err(PageError::After)?;
    pending
        .accept(observation, Some(next), None)
        .map_err(PageError::After)
}
