use super::*;
use alloc::{format, vec};
use cloud_sdk::authentication::{
    CredentialAttemptError, CredentialTimestamp, MAX_SIGNING_KEY_ID_BYTES, ScopeField, ScopeValue,
    ScopeViolation,
};
use cloud_sdk::transport::{EndpointIdentity, EndpointScheme};
use cloud_sdk_sanitization::{SecretBoxBytes, SecretBuffer};

mod dispatch;

fn time(seconds: u64) -> CredentialTimestamp {
    CredentialTimestamp::from_seconds(seconds)
}

fn value(text: &str) -> ScopeValue<'_> {
    ScopeValue::new(text).unwrap_or_else(|_| unreachable!("invalid fixture value"))
}

fn endpoint(host: &'static str, port: u16, path: &'static str) -> EndpointIdentity<'static> {
    EndpointIdentity::new(EndpointScheme::Https, host, port, path)
        .unwrap_or_else(|_| unreachable!("invalid fixture endpoint"))
}

fn scope() -> CredentialScope<'static> {
    CredentialScope::new(
        cloud_sdk::service_id!("account"),
        endpoint("api.scaleway.com", 443, "/"),
        value("control-plane"),
    )
    .unwrap_or_else(|_| unreachable!("invalid fixture scope"))
}

fn token() -> XAuthToken {
    let mut source = *b"local-fixture";
    XAuthToken::from_mut_bytes(&mut source)
        .unwrap_or_else(|_| unreachable!("invalid token fixture"))
}

#[test]
fn all_token_families_clear_invalid_input_and_reject_prefixes() {
    for bad in [
        b" ".as_slice(),
        b"sp ace",
        b"trailing ",
        b"\t",
        b"\0",
        b"\x7f",
        b"\xff",
        b"\xc3\xa9",
        b"\r\nX-Test: inject",
        b"Bearer abc",
        b"abc=def",
        b"=",
        b"==",
        b"=abc",
        b"a\\b",
    ] {
        let mut raw = bad.to_vec();
        let mut bearer = bad.to_vec();
        let mut product = bad.to_vec();
        assert_eq!(
            XAuthToken::from_mut_bytes(&mut raw).err(),
            Some(CredentialError::InvalidByte)
        );
        assert_eq!(
            BearerToken::from_mut_bytes(&mut bearer).err(),
            Some(CredentialError::InvalidByte)
        );
        assert_eq!(
            ProductToken::from_secret_buffer(SecretBuffer::new(&mut product)).err(),
            Some(CredentialError::InvalidByte)
        );
        assert!(raw.iter().chain(&bearer).chain(&product).all(|b| *b == 0));
    }
}

#[test]
fn token_limits_are_inclusive_and_already_protected_bytes_are_checked()
-> Result<(), CredentialError> {
    assert_eq!(
        XAuthToken::from_mut_bytes(&mut []).err(),
        Some(CredentialError::Empty)
    );
    let mut max = [b'z'; MAX_TOKEN_BYTES];
    let token = ProductToken::from_mut_bytes(&mut max)?;
    assert!(max.iter().all(|b| *b == 0));
    token.with_token(|bytes| assert_eq!(bytes.len(), MAX_TOKEN_BYTES));
    let mut oversized = [b'z'; MAX_TOKEN_BYTES + 1];
    assert_eq!(
        BearerToken::from_mut_bytes(&mut oversized).err(),
        Some(CredentialError::TooLong)
    );
    assert!(oversized.iter().all(|b| *b == 0));
    let mut raw = *b"abcXYZ09-._~+/==";
    let bearer = BearerToken::from_mut_bytes(&mut raw)?;
    assert!(raw.iter().all(|b| *b == 0));
    bearer.with_token(|bytes| assert_eq!(bytes, b"abcXYZ09-._~+/=="));
    let invalid = SecretBoxBytes::from_slice(b"bad\r\n");
    assert_eq!(
        XAuthToken::from_protected(invalid).err(),
        Some(CredentialError::InvalidByte)
    );
    Ok(())
}

#[test]
fn either_invalid_half_clears_both_inputs() {
    for (access, secret, error) in [
        (b"".as_slice(), b"field".as_slice(), CredentialError::Empty),
        (b"id", b"", CredentialError::Empty),
        (b"id/key", b"field", CredentialError::InvalidByte),
        (b"id,other", b"field", CredentialError::InvalidByte),
        (b"id", b"field\0", CredentialError::InvalidByte),
        (b"id", b"f\x80", CredentialError::InvalidByte),
        (
            &[b'a'; MAX_SIGNING_KEY_ID_BYTES + 1],
            b"field",
            CredentialError::TooLong,
        ),
        (
            b"id",
            &[b's'; MAX_SECRET_KEY_BYTES + 1],
            CredentialError::TooLong,
        ),
    ] {
        let mut access = access.to_vec();
        let mut secret = secret.to_vec();
        assert_eq!(
            AccessKeyPair::from_mut_bytes(&mut access, &mut secret).err(),
            Some(error)
        );
        assert!(access.iter().chain(&secret).all(|b| *b == 0));
    }
}

#[test]
fn guarded_pair_handoff_moves_both_protected_values_together() -> Result<(), CredentialError> {
    let mut access = [b'a'; MAX_SIGNING_KEY_ID_BYTES];
    let mut secret = [b's'; MAX_SECRET_KEY_BYTES];
    let pair = AccessKeyPair::from_secret_buffers(
        SecretBuffer::new(&mut access),
        SecretBuffer::new(&mut secret),
    )?;
    assert!(access.iter().chain(&secret).all(|b| *b == 0));
    pair.with_keys(|id, key| {
        assert_eq!(id, &[b'a'; MAX_SIGNING_KEY_ID_BYTES]);
        assert_eq!(key, &[b's'; MAX_SECRET_KEY_BYTES]);
    });
    let mut access = *b"local-id";
    let mut secret = *b"local/key+=";
    let id = OneTimeSecret::from_mut_bytes(&mut access)?;
    let key = OneTimeSecret::from_mut_bytes(&mut secret)?;
    let pair = id.deliver(|id| key.deliver(|key| AccessKeyPair::from_protected(id, key)))?;
    pair.with_keys(|id, key| assert!(id == b"local-id" && key == b"local/key+="));
    assert_eq!(format!("{pair:?}"), "AccessKeyPair([redacted])");
    Ok(())
}

#[test]
fn one_time_outputs_move_without_copy_and_may_be_binary() -> Result<(), CredentialError> {
    let original = SecretBoxBytes::from_slice(b"local-fixture");
    let address = original.with_secret(<[u8]>::as_ptr);
    let issued = OneTimeSecret::from_protected(original)?;
    assert_eq!(format!("{issued:?}"), "OneTimeSecret([redacted])");
    let token = issued.deliver(XAuthToken::from_protected)?;
    assert_eq!(address, token.with_token(<[u8]>::as_ptr));
    let mut binary = [0xff, 0, 0x7f];
    let output = OneTimeSecret::from_mut_bytes(&mut binary)?;
    assert_eq!(binary, [0; 3]);
    output.deliver(|protected| protected.with_secret(|b| assert_eq!(b, &[0xff, 0, 0x7f])));
    let mut large = vec![1; MAX_ONE_TIME_SECRET_BYTES + 1];
    assert_eq!(
        OneTimeSecret::from_mut_bytes(&mut large).err(),
        Some(CredentialError::TooLong)
    );
    assert!(large.iter().all(|b| *b == 0));
    assert_eq!(
        OneTimeSecret::from_mut_bytes(&mut []).err(),
        Some(CredentialError::Empty)
    );
    Ok(())
}

#[test]
fn diagnostics_are_payload_free() -> Result<(), CredentialError> {
    let mut first = *b"local-fixture";
    let mut second = first;
    let bearer = BearerToken::from_mut_bytes(&mut first)?;
    let product = ProductToken::from_mut_bytes(&mut second)?;
    assert_eq!(format!("{:?}", token()), "XAuthToken([redacted])");
    assert_eq!(format!("{bearer:?}"), "BearerToken([redacted])");
    assert_eq!(format!("{product:?}"), "ProductToken([redacted])");
    let mut bad = *b"local-fixture\n";
    let Err(error) = XAuthToken::from_mut_bytes(&mut bad) else {
        unreachable!("invalid fixture accepted");
    };
    assert!(!format!("{error} {error:?}").contains("local-fixture"));
    Ok(())
}

#[cfg(feature = "serde")]
#[test]
fn serde_does_not_add_a_serialization_path() {
    // Type inference becomes ambiguous if a second impl applies.
    trait NotSerializable<Marker> {
        fn check() {}
    }
    impl<T> NotSerializable<()> for T {}
    impl<T: serde::Serialize> NotSerializable<u8> for T {}
    <XAuthToken as NotSerializable<_>>::check();
    <BearerToken as NotSerializable<_>>::check();
    <ProductToken as NotSerializable<_>>::check();
    <AccessKeyPair as NotSerializable<_>>::check();
    <OneTimeSecret as NotSerializable<_>>::check();
    <Credentials<'_, XAuthToken> as NotSerializable<_>>::check();
    <CredentialSnapshot<'_, XAuthToken> as NotSerializable<_>>::check();
    <CredentialDispatch<'_, XAuthToken> as NotSerializable<_>>::check();
}

#[test]
fn all_scope_dimensions_are_exact_before_snapshot_and_dispatch() -> Result<(), CredentialError> {
    let service = cloud_sdk::service_id!("account");
    let origin = endpoint("api.scaleway.com", 443, "/");
    let audience = value("control-plane");
    let base = scope();
    let owner = Credentials::new(base, token(), None, time(0))?;
    let snapshot = owner.snapshot(base, time(0))?;
    for (field, request) in [
        (
            ScopeField::Service,
            CredentialScope::new(cloud_sdk::service_id!("iam"), origin, audience)?,
        ),
        (
            ScopeField::Endpoint,
            CredentialScope::new(service, endpoint("api.scaleway.ai", 443, "/"), audience)?,
        ),
        (
            ScopeField::Endpoint,
            CredentialScope::new(service, endpoint("api.scaleway.com", 8443, "/"), audience)?,
        ),
        (
            ScopeField::Endpoint,
            CredentialScope::new(
                service,
                endpoint("api.scaleway.com", 443, "/other"),
                audience,
            )?,
        ),
        (
            ScopeField::Audience,
            CredentialScope::new(service, origin, value("data-plane"))?,
        ),
        (
            ScopeField::Tenant,
            base.with_project(value("project-fixture")),
        ),
        (
            ScopeField::Account,
            base.with_organization(value("org-fixture")),
        ),
    ] {
        let Err(CredentialError::Scope(error)) = owner.snapshot(request, time(0)) else {
            unreachable!("scope mismatch was not rejected");
        };
        assert_eq!(error.field(), field);
        assert_eq!(
            snapshot.reserve_dispatch(request, time(0)).err(),
            Some(CredentialError::Scope(error))
        );
        assert!(!format!("{request:?} {error} {error:?}").contains("fixture"));
    }

    let bound = base
        .with_project(value("project-fixture"))
        .with_organization(value("org-fixture"));
    let owner = Credentials::new(bound, token(), None, time(0))?;
    for (request, violation) in [
        (base, ScopeViolation::SuppliedForbidden),
        (
            bound.with_project(value("other-project")),
            ScopeViolation::Mismatch,
        ),
        (
            bound.with_organization(value("other-org")),
            ScopeViolation::Mismatch,
        ),
    ] {
        let Err(CredentialError::Scope(error)) = owner.snapshot(request, time(0)) else {
            unreachable!("tenant mismatch was not rejected");
        };
        assert_eq!(error.violation(), violation);
    }
    let http = EndpointIdentity::new(EndpointScheme::Http, "api.scaleway.com", 443, "/")
        .unwrap_or_else(|_| unreachable!("invalid fixture identity"));
    assert_eq!(
        CredentialScope::new(service, http, audience),
        Err(CredentialError::InsecureEndpoint)
    );
    owner
        .snapshot(bound, time(0))?
        .reserve_dispatch(bound, time(0))?
        .complete();
    Ok(())
}
