use super::*;
use cloud_sdk::authentication::ScopeValue;
use cloud_sdk::pagination::{PageNumber, PaginationLimits, SnapshotId};
use cloud_sdk::rate_limit::{
    DelayDecisionError, DelaySeconds, QuotaReset, RetryAfter, WallClockTimestamp,
};
use cloud_sdk::transport::{
    EndpointIdentity, EndpointScheme, HeaderError, HeaderSensitivity, ResponseHeaders,
};
use cloud_sdk::{operation_id, service_id};

mod cursor;
mod gate;
mod metadata;
mod numbered;

fn fixture<T, E>(result: Result<T, E>) -> T {
    result.unwrap_or_else(|_| unreachable!("invalid fixture"))
}

fn pending<T>(request: Option<T>) -> T {
    request.unwrap_or_else(|| unreachable!("premature end of traversal"))
}

fn value(text: &'static str) -> ScopeValue<'static> {
    fixture(ScopeValue::new(text))
}

fn rate_scope() -> RateScope<'static> {
    RateScope::new(service_id!("account"), value("fixture-account"))
}

fn origin() -> EndpointIdentity<'static> {
    fixture(EndpointIdentity::new(
        EndpointScheme::Https,
        "api.scaleway.com",
        443,
        "/",
    ))
}

fn scope() -> PageScope<'static> {
    fixture(PageScope::new(
        rate_scope(),
        operation_id!("list_projects"),
        origin(),
        value("ordered"),
    ))
}

fn foreign() -> PageScope<'static> {
    fixture(PageScope::new(
        RateScope::new(service_id!("account"), value("other-account")),
        operation_id!("list_projects"),
        origin(),
        value("ordered"),
    ))
}

fn limits(pages: u32, items: u64, bytes: u64) -> PageLimits {
    fixture(PageLimits::new(
        fixture(PaginationLimits::new(pages, items, 64)),
        bytes,
    ))
}

fn page(entries: usize, bytes: u64, count: Option<u64>) -> PageObservation<'static> {
    fixture(PageObservation::new(
        scope(),
        entries,
        bytes,
        count,
        &ResponseHeaders::new(&mut []),
    ))
}

fn push(headers: &mut ResponseHeaders<'_>, name: &str, value: &[u8]) {
    fixture(headers.try_push(name, value, HeaderSensitivity::Public));
}

#[test]
fn mismatched_scope_is_rejected_without_using_a_request() -> Result<(), ProgressError> {
    let trusted = scope();
    let policy = limits(1, 2, 10);
    let mut pager = NumberedPager::new(
        trusted,
        SizeParameter::PageSize,
        PageSize::standard(2)?,
        TotalSource::Body,
        policy,
    )?;
    let operation = operation_id!("list_projects");
    let alternate = fixture(EndpointIdentity::new(
        EndpointScheme::Https,
        "api.scaleway.com",
        8443,
        "/",
    ));
    let insecure = fixture(EndpointIdentity::new(
        EndpointScheme::Http,
        "api.scaleway.com",
        443,
        "/",
    ));
    let selection = value("ordered");
    assert_eq!(
        PageScope::new(rate_scope(), operation, insecure, selection),
        Err(ProgressError::ScopeMismatch)
    );
    for candidate in [
        foreign(),
        PageScope::new(rate_scope(), operation, alternate, selection)?,
        PageScope::new(rate_scope(), operation, origin(), value("reversed"))?,
        PageScope::new(
            rate_scope(),
            operation_id!("list_keys"),
            origin(),
            selection,
        )?,
        PageScope::new(
            rate_scope().with_partition(value("other")),
            operation,
            origin(),
            selection,
        )?,
    ] {
        assert_eq!(
            pager.next_request(candidate).err(),
            Some(ProgressError::ScopeMismatch)
        );
    }
    assert_eq!(trusted.rate_scope(), rate_scope());
    let request = pending(pager.next_request(trusted)?);
    assert_eq!(request.accept(page(0, 10, Some(0)))?.pages, 1);
    assert!(pager.progress().complete);
    Ok(())
}

#[test]
fn mismatched_response_scope_cancels_the_pending_request() -> Result<(), ProgressError> {
    let mut pager = NumberedPager::new(
        scope(),
        SizeParameter::PageSize,
        PageSize::standard(2)?,
        TotalSource::Body,
        limits(2, 4, 20),
    )?;
    let foreign_page =
        PageObservation::new(foreign(), 1, 10, Some(1), &ResponseHeaders::new(&mut []))?;
    assert_eq!(
        pending(pager.next_request(scope())?).accept(foreign_page),
        Err(ProgressError::ScopeMismatch)
    );
    assert_eq!(pager.progress(), PageProgress::default());
    assert_eq!(
        pager.next_request(scope()).err(),
        Some(ProgressError::Cancelled)
    );
    Ok(())
}
