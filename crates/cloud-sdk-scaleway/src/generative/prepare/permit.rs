use super::*;

/// A single-use confirmed plan.
#[must_use]
pub struct Plan<'a> {
    pub(super) inner: workflow::ConfirmedPlan<'a>,
    pub(in crate::generative) context: Context<'a>,
}
impl Plan<'_> {
    /// Mint exactly one permit. Time is checked again at reservation and send.
    pub fn authorize(&mut self, now: PermitTimestamp) -> Result<Permit<'_>, Error> {
        Ok(Permit {
            inner: self.inner.authorize(now).map_err(Error::Permit)?,
            context: self.context,
        })
    }
}

/// Retain this owner across cancellation and reconciliation.
#[must_use]
pub struct Permit<'a> {
    inner: workflow::Permit<'a>,
    pub(in crate::generative) context: Context<'a>,
}
impl<'a> Permit<'a> {
    /// Reserve the exact original bytes before constructing a future.
    pub fn begin(&mut self, now: PermitTimestamp) -> Result<Call<'_, 'a>, Error> {
        Ok(Call {
            context: self.context,
            authority: Authority::Approved(self.inner.begin(now).map_err(Error::Permit)?),
        })
    }
    /// HTTP delivery state, independent of successful application-level decoding.
    #[must_use]
    pub const fn delivery(&self) -> workflow::Delivery {
        self.inner.delivery()
    }
    /// Reconcile a possible effect after independent observation.
    pub fn reconciliation(&mut self) -> Result<workflow::Reconciliation<'_, 'a>, Error> {
        self.inner.reconciliation().map_err(Error::Permit)
    }
}

// Reading needs the inline, bounded raw response policy. Avoid a fallible
// heap allocation just to hold the larger variant for one dispatch.
#[allow(clippy::large_enum_variant)]
pub(in crate::generative) enum Authority<'p, 'a> {
    Read(workflow::ReadRequest<'a>),
    Approved(workflow::Attempt<'p, 'a>),
}

/// A single authorized call, inseparable from its originally selected decoder.
#[must_use]
pub struct Call<'p, 'a> {
    pub(in crate::generative) context: Context<'a>,
    pub(in crate::generative) authority: Authority<'p, 'a>,
}
