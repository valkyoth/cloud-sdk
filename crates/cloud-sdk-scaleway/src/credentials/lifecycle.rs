use alloc::sync::Arc;
use cloud_sdk::authentication::{
    CredentialAttemptGeneration, CredentialAttemptStatus, CredentialDispatchGuard,
    CredentialLifetime, CredentialTimestamp, OwnedCredentialAttempt, OwnedCredentialAttemptState,
};
use core::fmt;

use super::validity::Validity;
use super::{CredentialError, CredentialMaterial, CredentialScope};

#[cfg(feature = "sigv4")]
mod signing;

struct Generation<'a, M> {
    scope: CredentialScope<'a>,
    material: M,
    validity: Validity,
    state: Arc<OwnedCredentialAttemptState>,
    proof: OwnedCredentialAttempt,
}

impl<'a, M> Generation<'a, M> {
    fn new(
        scope: CredentialScope<'a>,
        material: M,
        validity: Validity,
        state: Arc<OwnedCredentialAttemptState>,
    ) -> Result<Arc<Self>, CredentialError> {
        // The proof is immutable and identical for all attempts on this
        // generation. Never begin again from an old snapshot after rotation.
        let proof = state.begin()?;
        Ok(Arc::new(Self {
            scope,
            material,
            validity,
            state,
            proof,
        }))
    }

    fn validate(
        &self,
        request: CredentialScope<'_>,
        now: CredentialTimestamp,
    ) -> Result<(), CredentialError> {
        self.scope.check(request)?;
        self.state.validate(&self.proof)?;
        self.validity.check(now)
    }
}

/// The unique rotation owner of one credential family and immutable scope.
///
/// Share [`CredentialSnapshot`]s, not copies of the input. Dropping this
/// owner does not revoke outstanding snapshots. Revoke explicitly first
/// to close a generation; old storage clears when its last reference drops.
///
/// ```compile_fail
/// use cloud_sdk_scaleway::credentials::{Credentials, XAuthToken};
/// fn duplicate(owner: Credentials<'_, XAuthToken>) { let _ = owner.clone(); }
/// ```
pub struct Credentials<'a, M: CredentialMaterial> {
    current: Arc<Generation<'a, M>>,
}

impl<'a, M: CredentialMaterial> Credentials<'a, M> {
    /// Admits protected material with a caller-clock lifetime or explicit
    /// static mode (`None`). The deadline itself is already expired.
    pub fn new(
        scope: CredentialScope<'a>,
        material: M,
        lifetime: Option<CredentialLifetime>,
        now: CredentialTimestamp,
    ) -> Result<Self, CredentialError> {
        let validity = Validity::new(lifetime, now)?;
        let state = Arc::new(OwnedCredentialAttemptState::new());
        Ok(Self {
            current: Generation::new(scope, material, validity, state)?,
        })
    }

    /// Returns assigned bindings, not authority to use an arbitrary operation.
    #[must_use]
    pub fn scope(&self) -> CredentialScope<'a> {
        self.current.scope
    }

    /// Observes generation and lockout only. This does not check the clock.
    #[must_use]
    pub fn status(&self) -> (CredentialAttemptGeneration, CredentialAttemptStatus) {
        self.current.state.observe()
    }

    /// Returns the caller-clock schedule, or `None` for static credentials.
    #[must_use]
    pub fn lifetime(&self) -> Option<CredentialLifetime> {
        self.current.validity.lifetime
    }

    /// Captures a checked, independently dispatchable reference without
    /// allocating or copying secret bytes. Recheck at actual dispatch.
    pub fn snapshot(
        &self,
        request: CredentialScope<'_>,
        now: CredentialTimestamp,
    ) -> Result<CredentialSnapshot<'a, M>, CredentialError> {
        self.current.validate(request, now)?;
        Ok(CredentialSnapshot {
            generation: Arc::clone(&self.current),
        })
    }

    /// Closes the current generation locally, unless a dispatch is busy.
    /// For a delayed rejection, use [`CredentialSnapshot::revoke`] instead.
    pub fn revoke(&self) -> Result<(), CredentialError> {
        self.current.state.reject(&self.current.proof)?;
        Ok(())
    }

    /// Installs a replacement of the same family, scope and lifetime mode.
    /// Invalid or expired replacements, generation exhaustion or a busy
    /// dispatch leave the owner unchanged and drop the proposed material.
    pub fn rotate(
        &mut self,
        replacement: M,
        lifetime: Option<CredentialLifetime>,
        now: CredentialTimestamp,
    ) -> Result<CredentialAttemptGeneration, CredentialError> {
        let validity = self.current.validity.replacement(lifetime, now)?;
        let state = Arc::clone(&self.current.state);
        let next = state.replace(self.current.proof.generation())?;
        // Only this owner can mint a proof for the new generation. Every
        // earlier snapshot retains its own proof and cannot reject the new one.
        self.current = Generation::new(self.current.scope, replacement, validity, state)?;
        Ok(next)
    }

    /// Installs a replacement acquired outside the SDK only if the originating
    /// snapshot belongs to this owner and still identifies an open, unexpired
    /// generation. A delayed update cannot overwrite a later rotation. After
    /// rejection or expiry, use [`Self::rotate`] explicitly to recover.
    pub fn rotate_if_current(
        &mut self,
        expected: &CredentialSnapshot<'_, M>,
        replacement: M,
        lifetime: Option<CredentialLifetime>,
        now: CredentialTimestamp,
    ) -> Result<CredentialAttemptGeneration, CredentialError> {
        self.current.state.validate(&expected.generation.proof)?;
        self.current.validity.check(now)?;
        self.rotate(replacement, lifetime, now)
    }
}

/// A cloneable attempt bound to exactly one owner, generation and scope.
///
/// Clones share protected storage and revocation. A stale snapshot never
/// follows the owner to its new credential. Snapshots can be inspected
/// concurrently, but the neutral guard permits only one in-flight dispatch.
///
/// A threaded consumer can share snapshots without a lock over network I/O:
///
/// ```
/// use cloud_sdk::authentication::{CredentialAttemptError, CredentialTimestamp, ScopeValue};
/// use cloud_sdk::transport::{EndpointIdentity, EndpointScheme};
/// use cloud_sdk_scaleway::credentials::{CredentialError, CredentialScope, Credentials, XAuthToken};
/// # fn main() -> Result<(), Box<dyn core::error::Error>> {
/// let now = CredentialTimestamp::from_seconds(1);
/// let origin = EndpointIdentity::new(EndpointScheme::Https, "api.scaleway.com", 443, "/")?;
/// let scope = CredentialScope::new(
///     cloud_sdk::service_id!("account"), origin, ScopeValue::new("control-plane")?,
/// )?;
/// let mut input = *b"local-fixture";
/// let owner = Credentials::new(scope, XAuthToken::from_mut_bytes(&mut input)?, None, now)?;
/// let held = owner.snapshot(scope, now)?;
/// let dispatch = held.reserve_dispatch(scope, now)?;
/// std::thread::scope(|threads| {
///     for _ in 0..4 {
///         threads.spawn(|| {
///             let other = owner.snapshot(scope, now).unwrap_or_else(|_| unreachable!());
///             assert_eq!(other.reserve_dispatch(scope, now).err(),
///                 Some(CredentialError::Attempt(CredentialAttemptError::DispatchBusy)));
///         });
///     }
/// });
/// dispatch.complete();
/// let revoked = held.clone();
/// std::thread::spawn(move || revoked.revoke()).join().unwrap_or_else(|_| unreachable!())?;
/// assert_eq!(held.reserve_dispatch(scope, now).err(),
///     Some(CredentialError::Attempt(CredentialAttemptError::GenerationRejected)));
/// # Ok(())
/// # }
/// ```
pub struct CredentialSnapshot<'a, M: CredentialMaterial> {
    generation: Arc<Generation<'a, M>>,
}

impl<M: CredentialMaterial> Clone for CredentialSnapshot<'_, M> {
    fn clone(&self) -> Self {
        Self {
            generation: Arc::clone(&self.generation),
        }
    }
}

impl<M: CredentialMaterial> CredentialSnapshot<'_, M> {
    /// Returns the captured generation, not a transferable authorization.
    #[must_use]
    pub fn generation(&self) -> CredentialAttemptGeneration {
        self.generation.proof.generation()
    }

    /// Closes only this generation. Duplicate revocations are idempotent.
    /// Returns a busy error during dispatch; the guard then owns classification.
    pub fn revoke(&self) -> Result<(), CredentialError> {
        self.generation.state.reject(&self.generation.proof)?;
        Ok(())
    }

    /// Validate an established stream without claiming another dispatch.
    #[cfg(feature = "cockpit")]
    pub(crate) fn recheck(
        &self,
        scope: CredentialScope<'_>,
        now: CredentialTimestamp,
    ) -> Result<(), CredentialError> {
        self.generation.validate(scope, now)
    }

    /// Rechecks the actual prepared scope, generation and time, then claims
    /// exclusive admission. Hold the returned guard through classification,
    /// including across suspension in an async client.
    pub fn reserve_dispatch(
        &self,
        request: CredentialScope<'_>,
        now: CredentialTimestamp,
    ) -> Result<CredentialDispatch<'_, M>, CredentialError> {
        let version = &self.generation;
        version.validate(request, now)?;
        let guard = version.state.reserve_dispatch(&version.proof)?;
        Ok(CredentialDispatch {
            #[cfg(feature = "sigv4")]
            scope: version.scope,
            guard,
            validity: &version.validity,
            material: Some(&version.material),
        })
    }
}

/// Exclusive admission for one request. Dropping without classification
/// rejects this generation, including when a future is cancelled.
#[must_use]
pub struct CredentialDispatch<'a, M: CredentialMaterial> {
    #[cfg(feature = "sigv4")]
    scope: CredentialScope<'a>,
    guard: CredentialDispatchGuard<'a>,
    validity: &'a Validity,
    material: Option<&'a M>,
}

impl<M: CredentialMaterial> CredentialDispatch<'_, M> {
    /// Presents opaque, typed material once, immediately before use. An
    /// adapter inside this crate can use its scoped token or key callback.
    /// Public consumers cannot read the bytes or return a borrowed credential.
    ///
    /// ```compile_fail
    /// use cloud_sdk::authentication::CredentialTimestamp;
    /// use cloud_sdk_scaleway::credentials::{CredentialDispatch, XAuthToken};
    /// fn escape(d: &mut CredentialDispatch<'_, XAuthToken>, now: CredentialTimestamp) {
    ///     let borrowed = d.with_material(now, |token| token);
    /// }
    /// ```
    ///
    /// ```compile_fail
    /// use cloud_sdk::authentication::CredentialTimestamp;
    /// use cloud_sdk_scaleway::credentials::{CredentialDispatch, XAuthToken};
    /// fn read(d: &mut CredentialDispatch<'_, XAuthToken>, now: CredentialTimestamp) {
    ///     let _ = d.with_material(now, |token| token.with_token(|bytes| bytes.len()));
    /// }
    /// ```
    pub fn with_material<R>(
        &mut self,
        now: CredentialTimestamp,
        prepare: impl FnOnce(&M) -> R,
    ) -> Result<R, CredentialError> {
        let material = self
            .material
            .take()
            .ok_or(CredentialError::AlreadyPrepared)?;
        self.validity.check(now)?;
        Ok(prepare(material))
    }

    /// Releases an explicitly classified non-authentication failure, success,
    /// or known not-sent attempt. This does not retry the operation.
    pub fn complete(self) {
        self.guard.complete();
    }

    /// Records authentication rejection while still exclusively admitted.
    pub fn reject(self) -> Result<(), CredentialError> {
        self.guard.reject()?;
        self.guard.complete();
        Ok(())
    }
}

impl<M: CredentialMaterial> fmt::Debug for Credentials<'_, M> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Credentials([redacted])")
    }
}

impl<M: CredentialMaterial> fmt::Debug for CredentialSnapshot<'_, M> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CredentialSnapshot([redacted])")
    }
}

impl<M: CredentialMaterial> fmt::Debug for CredentialDispatch<'_, M> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CredentialDispatch([redacted])")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::credentials::XAuthToken;
    use cloud_sdk::authentication::ScopeValue;
    use cloud_sdk::transport::{EndpointIdentity, EndpointScheme};

    #[test]
    fn retired_generation_lives_until_last_snapshot_drop() -> Result<(), CredentialError> {
        let endpoint = EndpointIdentity::new(EndpointScheme::Https, "api.scaleway.com", 443, "/")
            .unwrap_or_else(|_| unreachable!("invalid fixture origin"));
        let audience = ScopeValue::new("control-plane")
            .unwrap_or_else(|_| unreachable!("invalid fixture audience"));
        let scope = CredentialScope::new(cloud_sdk::service_id!("account"), endpoint, audience)?;
        let now = CredentialTimestamp::from_seconds(0);
        let mut source = *b"old-fixture";
        let mut owner =
            Credentials::new(scope, XAuthToken::from_mut_bytes(&mut source)?, None, now)?;
        let retired = Arc::downgrade(&owner.current);
        let snapshot = owner.snapshot(scope, now)?;
        let last = snapshot.clone();
        assert_eq!(retired.strong_count(), 3);
        let mut replacement = *b"new-fixture";
        owner.rotate(XAuthToken::from_mut_bytes(&mut replacement)?, None, now)?;
        assert_eq!(retired.strong_count(), 2);
        let current = Arc::downgrade(&owner.current);
        drop(snapshot);
        drop(owner);
        assert!(current.upgrade().is_none());
        assert_eq!(retired.strong_count(), 1);
        drop(last);
        assert!(retired.upgrade().is_none());
        Ok(())
    }
}
