use cloud_sdk::async_resource::{AsyncResourceId, AsyncTaskError};
use cloud_sdk::transport::DeliveryPhase;
use core::fmt;

use super::WorkflowKey;

/// Local cap on exact ID comparisons and caller-owned outcome slots.
/// Apply any smaller source-defined cap before preparing the request.
pub const MAX_BATCH_ITEMS: usize = 1024;

/// One item's outcome, never inferred from the enclosing HTTP success alone.
#[derive(Clone, Copy, Debug)]
pub enum ItemOutcome<'a> {
    /// Conclusive item-level success.
    Applied,
    /// Explicit item rejection, with optional borrowed details.
    Rejected(Option<AsyncTaskError<'a>>),
    /// Accepted asynchronously. Follow the specific task independently.
    Pending(AsyncResourceId<'a>),
    /// The peer reported an unknown or inconclusive item state.
    Uncertain,
    /// No item result. Only the aggregate delivery evidence is available.
    /// Synthesized at finalization; not accepted as a wire result.
    Missing(DeliveryPhase),
}

/// Malformed or misassociated bulk evidence.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BatchError {
    /// Empty input or more than [`MAX_BATCH_ITEMS`] items.
    InvalidSize,
    /// One outcome slot per requested identity is required.
    StorageTooSmall,
    /// Request identities are not unique.
    DuplicateRequest,
    /// A response belongs to another operation, account, endpoint or invocation.
    WrongWorkflow,
    /// A response contains an unrequested identity.
    UnknownItem,
    /// Multiple outcomes name the same requested item.
    DuplicateOutcome,
    /// Delivery and item evidence are incompatible.
    ContradictoryDelivery,
}

impl fmt::Display for BatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidSize => "invalid Scaleway batch size",
            Self::StorageTooSmall => "insufficient Scaleway batch storage",
            Self::DuplicateRequest => "duplicate Scaleway batch request item",
            Self::WrongWorkflow => "Scaleway batch workflow mismatch",
            Self::UnknownItem => "unknown Scaleway batch response item",
            Self::DuplicateOutcome => "duplicate Scaleway batch response item",
            Self::ContradictoryDelivery => "contradictory Scaleway batch delivery",
        })
    }
}

impl core::error::Error for BatchError {}

/// Caller-buffered correlation in request order. No partial result grants
/// permission to retry the entire request or any individual item.
#[must_use]
pub struct Batch<'a, 's> {
    key: WorkflowKey<'a>,
    requested: &'a [AsyncResourceId<'a>],
    slots: &'s mut [Option<ItemOutcome<'a>>],
    invalid: Option<BatchError>,
}

impl<'a, 's> Batch<'a, 's> {
    /// Validates bounded, unique identities before any result is accepted.
    pub fn new(
        key: WorkflowKey<'a>,
        requested: &'a [AsyncResourceId<'a>],
        slots: &'s mut [Option<ItemOutcome<'a>>],
    ) -> Result<Self, BatchError> {
        if requested.is_empty() || requested.len() > MAX_BATCH_ITEMS {
            return Err(BatchError::InvalidSize);
        }
        let slots = slots
            .get_mut(..requested.len())
            .ok_or(BatchError::StorageTooSmall)?;
        slots.fill(None);
        let mut tail = requested;
        while let Some((id, rest)) = tail.split_first() {
            if rest.contains(id) {
                return Err(BatchError::DuplicateRequest);
            }
            tail = rest;
        }
        Ok(Self {
            key,
            requested,
            slots,
            invalid: None,
        })
    }

    /// Records one explicit result. Ambiguous or unexpected evidence poisons
    /// the entire report, even if a caller ignores this method's error.
    pub fn record(
        &mut self,
        key: WorkflowKey<'_>,
        id: AsyncResourceId<'_>,
        outcome: ItemOutcome<'a>,
    ) -> Result<(), BatchError> {
        let error = if let Some(error) = self.invalid {
            return Err(error);
        } else if key != self.key {
            BatchError::WrongWorkflow
        } else if matches!(outcome, ItemOutcome::Missing(_)) {
            BatchError::ContradictoryDelivery
        } else if let Some(slot) = self
            .requested
            .iter()
            .position(|expected| *expected == id)
            .and_then(|index| self.slots.get_mut(index))
        {
            if slot.is_none() {
                *slot = Some(outcome);
                return Ok(());
            }
            BatchError::DuplicateOutcome
        } else {
            BatchError::UnknownItem
        };
        self.invalid = Some(error);
        Err(error)
    }

    /// Finalizes a checked response. Missing entries remain unresolved.
    pub fn finish(self) -> Result<BatchReport<'a, 's>, BatchError> {
        self.finish_with_delivery(DeliveryPhase::ResponseStarted)
    }

    /// Finalizes an interrupted batch using actual delivery evidence. Unknown
    /// delivery or cancellation must never be treated as NotSent.
    pub fn finish_with_delivery(
        self,
        phase: DeliveryPhase,
    ) -> Result<BatchReport<'a, 's>, BatchError> {
        if let Some(error) = self.invalid {
            return Err(error);
        }
        if phase == DeliveryPhase::NotSent && self.slots.iter().any(Option::is_some) {
            return Err(BatchError::ContradictoryDelivery);
        }
        Ok(BatchReport { batch: self, phase })
    }
}

impl Drop for Batch<'_, '_> {
    fn drop(&mut self) {
        self.slots.fill(None);
    }
}

/// One immutable result per requested identity, including omissions.
#[must_use]
pub struct BatchReport<'a, 's> {
    batch: Batch<'a, 's>,
    phase: DeliveryPhase,
}

impl<'a> BatchReport<'a, '_> {
    /// Iterates all outcomes in request order, regardless of provider order.
    pub fn items(
        &self,
    ) -> impl ExactSizeIterator<Item = (AsyncResourceId<'a>, ItemOutcome<'a>)> + '_ {
        self.batch.requested.iter().copied().zip(
            self.batch
                .slots
                .iter()
                .map(|slot| slot.unwrap_or(ItemOutcome::Missing(self.phase))),
        )
    }

    /// Computes disjoint outcome counts. Unknown and omitted items after a
    /// possible send must be reconciled, never treated as rejected.
    #[must_use]
    pub fn summary(&self) -> BatchSummary {
        let mut summary = BatchSummary::default();
        for (_, outcome) in self.items() {
            let count = match outcome {
                ItemOutcome::Applied => &mut summary.applied,
                ItemOutcome::Rejected(_) => &mut summary.rejected,
                ItemOutcome::Pending(_) => &mut summary.pending,
                ItemOutcome::Missing(DeliveryPhase::NotSent) => &mut summary.not_sent,
                ItemOutcome::Uncertain | ItemOutcome::Missing(_) => &mut summary.uncertain,
            };
            *count = count.saturating_add(1);
        }
        summary
    }
}

/// Disjoint item totals. All counts together equal the requested batch size.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct BatchSummary {
    /// Applied items.
    pub applied: usize,
    /// Explicit item rejections.
    pub rejected: usize,
    /// Outstanding remote tasks.
    pub pending: usize,
    /// Items needing reconciliation.
    pub uncertain: usize,
    /// Proven not-sent items.
    pub not_sent: usize,
}

impl BatchSummary {
    /// True only when every requested item was explicitly successful.
    #[must_use]
    pub const fn all_applied(self) -> bool {
        self.applied > 0
            && self.rejected == 0
            && self.pending == 0
            && self.uncertain == 0
            && self.not_sent == 0
    }
}
