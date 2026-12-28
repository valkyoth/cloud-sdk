use super::{Action, Effect, Error, Fields, Node, Permissions, Protected, Scope, response};
use crate::wire::{
    Encoded,
    aws_query::{CONTENT_TYPE, Service},
    xml::Field,
};
use cloud_sdk::Method;
use core::fmt;

/// One explicit, scope-bound local decision. This neither authenticates the
/// caller nor replaces a neutral execution permit. No implicit retries.
#[derive(Debug)]
pub struct Intent {
    scope: Scope,
    action: Action,
}

impl Intent {
    /// Require the declared effect to match the exact action.
    pub fn new(scope: Scope, action: Action, effect: Effect) -> Result<Self, Error> {
        if action.effect() != effect {
            return Err(Error::Intent);
        }
        Ok(Self { scope, action })
    }
}

/// The complete, correlated result of one operation. For batch operations
/// inspect each entry; a successful envelope may contain failures.
#[derive(Debug)]
pub struct Response<T> {
    /// Provider request ID, for explicit diagnostics and reconciliation.
    pub request_id: Protected,
    /// Operation-specific result.
    pub value: T,
}

pub(crate) mod sealed {
    pub trait Sealed {}
}

/// A provider-defined operation. No user-supplied action or raw body is
/// accepted. Bring this trait into scope to use `.prepare(intent, storage)`.
pub trait Operation: sealed::Sealed + Sized {
    /// Typed checked output.
    type Output;
    /// The fixed action and permission descriptor.
    const ACTION: Action;

    /// Admit and atomically encode the request into caller-owned storage.
    fn prepare(self, intent: Intent, storage: &mut [u8]) -> Result<Prepared<'_, Self>, Error>;
}

type Decode<T> = fn(&T, Scope, Node<'_, '_>) -> Result<<T as Operation>::Output, Error>;

/// A sealed, immutable AWS Query request. The transport must use HTTPS and
/// bind the credential family, project, signing region and service before
/// releasing the body. Dropping this clears the full caller buffer.
pub struct Prepared<'a, T: Operation> {
    request: T,
    scope: Scope,
    body: Encoded<'a>,
    wait: Option<u8>,
    shape: Option<&'static [Field<'static>]>,
    decode: Decode<T>,
}

impl<'a, T: Operation> Prepared<'a, T> {
    pub(crate) fn build(
        request: T,
        intent: Intent,
        storage: &'a mut [u8],
        fill: for<'r> fn(&'r T, &mut Fields<'r>) -> Result<(), Error>,
        shape: Option<&'static [Field<'static>]>,
        decode: Decode<T>,
    ) -> Result<Self, Error> {
        if intent.action != T::ACTION {
            return Err(Error::Intent);
        }
        if !intent.action.has_supported_input() {
            return Err(Error::Unsupported);
        }
        let scope = intent.scope;
        let mut fields = Fields::new(scope, T::ACTION);
        fill(&request, &mut fields)?;
        let wait = fields.wait;
        let body = fields.encode(storage)?;
        Ok(Self {
            request,
            scope,
            body,
            wait,
            shape,
            decode,
        })
    }

    /// The only permitted HTTP method.
    #[must_use]
    pub const fn method(&self) -> Method {
        Method::Post
    }

    /// Fixed origin-form target; a QueueUrl is always a body parameter.
    #[must_use]
    pub const fn target(&self) -> &'static str {
        "/"
    }

    /// Bound project and region, to be checked against the credential.
    #[must_use]
    pub const fn scope(&self) -> Scope {
        self.scope
    }

    /// Exact action metadata.
    #[must_use]
    pub const fn action(&self) -> Action {
        T::ACTION
    }

    /// Check independently sourced product-credential metadata before signing.
    /// This does not inspect key material, authenticate or grant a transport permit.
    pub fn check_credential(
        &self,
        scope: Scope,
        service: Service,
        permissions: Permissions,
    ) -> Result<(), Error> {
        self.scope.check(scope)?;
        if service != T::ACTION.service() {
            return Err(Error::Scope);
        }
        if !permissions.permits(T::ACTION) {
            return Err(Error::Permission);
        }
        Ok(())
    }

    /// SigV4 service name, never derived from a returned URL.
    #[must_use]
    pub const fn signing_service(&self) -> &'static str {
        match T::ACTION.service() {
            Service::Sqs => "sqs",
            Service::Sns => "sns",
        }
    }

    /// Only permitted HTTPS authority.
    #[must_use]
    pub const fn authority(&self) -> &'static str {
        self.scope.region().authority(T::ACTION.service())
    }

    /// Required request Content-Type.
    #[must_use]
    pub const fn content_type(&self) -> &'static str {
        CONTENT_TYPE
    }

    /// Explicit long-poll duration, if set. The transport must separately
    /// enforce an appropriate bounded deadline, including for queue defaults.
    #[must_use]
    pub const fn wait_time_seconds(&self) -> Option<u8> {
        self.wait
    }

    /// Immutable, exact bytes for signing and transport only. Treat as
    /// sensitive and do not log, cache or replay them.
    #[must_use]
    pub fn body(&self) -> &[u8] {
        self.body.as_bytes()
    }

    /// Validate one complete response after transport checks. This consumes
    /// the request and its buffer guard even on malformed or partial output.
    pub fn decode(
        self,
        status: u16,
        content_type: &str,
        bytes: &[u8],
    ) -> Result<Response<T::Output>, Error> {
        self.checked_response(status, content_type, bytes)
    }

    pub(super) fn checked_response(
        &self,
        status: u16,
        content_type: &str,
        bytes: &[u8],
    ) -> Result<Response<T::Output>, Error> {
        response::checked(T::ACTION, self.shape, status, content_type, bytes, |node| {
            (self.decode)(&self.request, self.scope, node)
        })
    }
}

impl<T: Operation> fmt::Debug for Prepared<'_, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Prepared")
            .field("action", &T::ACTION)
            .finish_non_exhaustive()
    }
}

macro_rules! operation {
    ($ty:ty, $action:ident, $output:ty, $fields:expr, $decode:expr) => {
        impl $crate::messaging::sealed::Sealed for $ty {}
        impl $crate::messaging::Operation for $ty {
            type Output = $output;
            const ACTION: $crate::messaging::Action = $crate::messaging::Action::$action;

            fn prepare(
                self,
                intent: $crate::messaging::Intent,
                storage: &mut [u8],
            ) -> Result<$crate::messaging::Prepared<'_, Self>, $crate::messaging::Error> {
                const SHAPE: Option<&[$crate::wire::xml::Field<'static>]> = $fields;
                $crate::messaging::Prepared::build(
                    self,
                    intent,
                    storage,
                    Self::fields,
                    SHAPE,
                    $decode,
                )
            }
        }
    };
    ($ty:ty, $action:ident, $output:ty, $fields:expr) => {
        $crate::messaging::operation!($ty, $action, $output, Some($fields), Self::parse);
    };
    ($ty:ty, $action:ident) => {
        $crate::messaging::operation!($ty, $action, (), None, |_, _, _| Ok(()));
    };
}

pub(crate) use operation;
