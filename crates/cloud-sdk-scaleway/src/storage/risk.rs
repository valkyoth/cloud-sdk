//! Enumerate allowed effects by reviewed operation, independently of request
//! construction. No method/name heuristic or user-supplied policy descriptor.

use super::{Action, Budget, Error, Intent, Request, Result};
use crate::workflow::{Approval, Confirmation, OperationPolicy, RemoteState, Risk, WorkflowScope};
use cloud_sdk::operation::{
    CostIntent, OperationId, OperationImpact, OperationMetadata, PermitContext, RequestIdPolicy,
    RequestSemantics, RetryEligibility,
};

impl Action {
    fn accepts(self, effect: Intent) -> bool {
        use Action::*;
        use Intent::*;
        match self {
            ListBuckets
            | GetBucketAcl
            | GetBucketCors
            | GetBucketEncryption
            | GetBucketLifecycleConfiguration
            | GetBucketLocation
            | GetBucketPolicy
            | GetBucketPolicyStatus
            | GetBucketTagging
            | GetBucketVersioning
            | GetBucketWebsite
            | HeadBucket
            | ListObjects
            | ListObjectsV2
            | ListObjectVersions
            | GetObject
            | GetObjectAcl
            | GetObjectLegalHold
            | GetObjectLockConfiguration
            | GetObjectRetention
            | GetObjectTagging
            | HeadObject
            | ListMultipartUploads
            | OptionsObject => effect == Read,
            PutObject | CopyObject | UploadPart | UploadPartCopy | CompleteMultipartUpload => {
                matches!(effect, Write | Destroy)
            }
            CreateBucket => matches!(effect, Write | Irreversible),
            CreateMultipartUpload | RestoreObject | PutBucketTagging | PutObjectTagging => {
                effect == Write
            }
            DeleteBucket
            | DeleteBucketLifecycle
            | DeleteBucketTagging
            | PutBucketLifecycleConfiguration
            | AbortMultipartUpload
            | DeleteObjects
            | DeleteObjectTagging
            | PostObject => effect == Destroy,
            DeleteObject => matches!(effect, Destroy | BypassGovernance),
            PutBucketVersioning => matches!(effect, Irreversible | Destroy),
            DeleteBucketEncryption | DeleteBucketPolicy => effect == RemoveProtection,
            DeleteBucketCors | DeleteBucketWebsite | PutBucketCors | PutBucketEncryption => {
                effect == Security
            }
            PutBucketAcl | PutObjectAcl | PutBucketPolicy => matches!(effect, Security | Publish),
            PutBucketWebsite => effect == Publish,
            PutObjectLockConfiguration => effect == Irreversible,
            PutObjectLegalHold => matches!(effect, Security | RemoveProtection),
            PutObjectRetention => matches!(effect, Security | Irreversible | BypassGovernance),
        }
    }

    /// Does this exact operation and effect require an affirmative caller
    /// observation before approval? Unsupported pairs are rejected.
    pub fn requires_observation(self, effect: Intent) -> Result<bool> {
        if !self.accepts(effect) {
            return Err(Error::Consent);
        }
        Ok(!matches!(effect, Intent::Read | Intent::Write)
            || matches!(self, Self::PutBucketTagging | Self::PutObjectTagging))
    }

    pub(super) fn policy(self, effect: Intent) -> Result<OperationPolicy> {
        let observe = self.requires_observation(effect)?;
        let impact = match effect {
            // The core safe-method set excludes OPTIONS. Treat preflight
            // conservatively as a single-attempt, cost-bearing request.
            Intent::Read if self != Self::OptionsObject => OperationImpact::ReadOnly,
            Intent::Read | Intent::Write => OperationImpact::Mutation,
            _ => OperationImpact::Destructive,
        };
        let semantics = if impact == OperationImpact::ReadOnly {
            RequestSemantics::Safe
        } else {
            RequestSemantics::NonIdempotent
        };
        let metadata = OperationMetadata::new(
            impact,
            semantics,
            RetryEligibility::Never,
            CostIntent::MayIncurCost,
            RequestIdPolicy::Discard,
        )
        .map_err(|_| Error::Input)?;
        let operation = OperationId::new(self.operation()).map_err(|_| Error::Input)?;
        let policy = OperationPolicy::new(
            cloud_sdk::service_id!("s3"),
            operation,
            self.method(),
            metadata,
        );
        Ok(if observe {
            policy.require_remote_check()
        } else {
            policy
        })
    }
}

impl<T> Request<'_, T> {
    /// C13 risk classification for this typed request, including possible cost.
    pub fn risk(&self) -> Result<Risk> {
        self.action()
            .policy(self.data.intent)
            .map(OperationPolicy::risk)
    }

    pub(super) fn review(
        &self,
        action: Action,
        effect: Intent,
        budget: Budget,
        remote: RemoteState,
    ) -> Result<()> {
        let policy = action.policy(effect)?;
        let entries = self.data.entries()?;
        let errors = super::execute::xml_media()?;
        let prepared = self.data.snapshot(&entries, &errors)?;
        let approval = match effect {
            Intent::Read if action != Action::OptionsObject => Approval::BillableRead(budget.cost),
            Intent::Read | Intent::Write => Approval::BillableMutation(budget.cost),
            _ => Approval::BillableDestructive(budget.cost),
        };
        let scope = WorkflowScope::from_destination(self.storage().destination)
            .map_err(|_| Error::Scope)?;
        let context =
            PermitContext::new(action.contract_sha256().as_bytes()).map_err(|_| Error::Consent)?;
        let confirmation = Confirmation::new(scope, context, budget.validity, approval, remote);
        // C13 validates preconditions and the whole typed request before any
        // credential access. The finite/raw executor issues one neutral cost
        // permit over the final profile, not a second buffered transport attempt.
        policy
            .bind(prepared)
            .and_then(|op| op.confirm(confirmation))
            .map(|_| ())
            .map_err(|_| Error::Consent)
    }
}
