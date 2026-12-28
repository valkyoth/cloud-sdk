//! Evidence is borrowed, never logged, and never an execution capability.
use super::*;
use api::{GetDeployment, GetModel, GetModelEula, ListNodeTypes, VerifyModel};
use limits_api::{ListConsumptionLimits, SetConsumptionLimitsRequestSetConsumptionLimits};

/// Independently approved remote read by the service, not a local download.
///
/// Use the very same borrowed slice for a source credential and its generated
/// field. Do not supply the control token. Keep the owner protected and clear
/// it after use. Validate provenance, access and billing before each call.
#[derive(Clone, Copy)]
pub struct SourceReview<'a> {
    /// Project to which this source belongs, including for verification.
    pub project: ProjectId<'a>,
    /// Exact preapproved repository or object reference, without credentials.
    pub url: &'a str,
    /// Optional credential dedicated to this model source.
    pub secret: Option<&'a str>,
    /// Upper bound on the verified size in bytes; not an HTTP download limit.
    pub maximum_bytes: u64,
}

/// Exact network and IAM decision. None selects a **public** endpoint.
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Exposure<'a> {
    /// Independently checked Private Network in the same project and region.
    pub private_network: Option<ResourceId<'a>>,
    /// Explicitly allow unauthenticated access on this network.
    pub disable_auth: bool,
}

/// Acceptance of a particular model's terms, not all terms for the project.
///
/// The EULA payload has no model ID. The caller must attest that the reviewed
/// response came from this model's GetModelEula call and still applies.
#[derive(Clone, Copy)]
pub struct Acceptance<'a> {
    /// Exact model whose terms have been accepted.
    pub model: ResourceId<'a>,
    /// Previously retrieved and reviewed terms.
    pub terms: &'a ControlResponse<GetModelEula>,
}

/// Exact effective capacity and compatibility decision, separate from cost
/// approval. Stale stock, pricing, support or terms require a fresh review.
#[derive(Clone, Copy)]
pub struct Capacity<'a> {
    /// Fresh ready model for the target configuration.
    pub model: &'a ControlResponse<GetModel>,
    /// Page containing the exact regional offer.
    pub offers: &'a ControlResponse<ListNodeTypes>,
    /// Exact hardware selection.
    pub node_type: &'a str,
    /// Fixed target size, not the current count while scaling.
    pub replicas: u32,
    /// Effective explicit quantization. None selects native model precision.
    pub quantization_bits: Option<u32>,
    /// Permit a beta hardware offer.
    pub allow_beta: bool,
    /// Permit a low-stock hardware offer.
    pub allow_low_stock: bool,
    /// Required only for licensed models. On update, confirms prior acceptance:
    /// the PATCH contract has no acceptance field.
    pub accepted: Option<Acceptance<'a>>,
}

/// Evidence for a single dedicated inference or consumption-management action.
///
/// Observations must be fresh. No observation is a reservation, an atomic
/// precondition, or a substitute for reviewing the exact prepared request.
#[derive(Default, Clone, Copy)]
pub enum InferenceReview<'a> {
    /// No approval.
    #[default]
    None,
    /// Permit verification of this particular source.
    Verify(SourceReview<'a>),
    /// Import exactly this verified source as a new model.
    Import {
        /// Approved source and credential.
        source: SourceReview<'a>,
        /// Approved model library name.
        name: &'a str,
        /// Attest this response was obtained for exactly this source.
        /// The API does not echo the URL or a content digest.
        verified: &'a ControlResponse<VerifyModel>,
    },
    /// Read terms for this specific licensed model.
    ReadTerms(&'a ControlResponse<GetModel>),
    /// Confirm the model is unused after independently checking dependencies.
    DeleteUnusedModel(&'a ControlResponse<GetModel>),
    /// Create a new fixed-size pool and exactly the listed exposures.
    Create {
        /// New deployment name.
        name: &'a str,
        /// Target model and commercial selection.
        capacity: Capacity<'a>,
        /// Each approved network and auth choice, in request order.
        endpoints: &'a [Exposure<'a>],
    },
    /// Update the deployment without changing its hardware or endpoints.
    Update {
        /// Independently checked deployment.
        current: &'a ControlResponse<GetDeployment>,
        /// Resulting capacity, including any model or precision change.
        capacity: Capacity<'a>,
    },
    /// Destroy the identified deployment and its endpoints.
    Delete(&'a ControlResponse<GetDeployment>),
    /// Read the private endpoints' CA for this deployment.
    Certificate(&'a ControlResponse<GetDeployment>),
    /// Expose a deployment on an additional network.
    AddEndpoint {
        /// Independently checked deployment.
        current: &'a ControlResponse<GetDeployment>,
        /// Exact additional network and auth decision.
        exposure: Exposure<'a>,
    },
    /// Change IAM protection for exactly one existing endpoint.
    Authentication {
        /// Independently checked deployment.
        current: &'a ControlResponse<GetDeployment>,
        /// Exact endpoint on the deployment.
        endpoint: ResourceId<'a>,
        /// Resulting IAM decision.
        disable_auth: bool,
    },
    /// Remove one of several endpoints.
    RemoveEndpoint {
        /// Independently checked deployment.
        current: &'a ControlResponse<GetDeployment>,
        /// Exact endpoint to destroy.
        endpoint: ResourceId<'a>,
    },
    /// Change particular processing-unit budgets for one project and model.
    Limits {
        /// Fresh page containing the previous quotas and budgets.
        current: &'a ControlResponse<ListConsumptionLimits>,
        /// Independently selected project; an organization page can contain
        /// the same model for several projects.
        project: ProjectId<'a>,
        /// Model name from the limits catalog, not a deployment UUID.
        model: &'a str,
        /// Independently reviewed immutable records, including any disabling
        /// or increases. Pass the same records to the generated constructor.
        changes: &'a [&'a Record<'a, SetConsumptionLimitsRequestSetConsumptionLimits>],
    },
}

impl<'a> Intent<'a> {
    /// Replace the previous product approval with one management decision.
    pub const fn inference(mut self, review: &'a InferenceReview<'a>) -> Self {
        self.approval = Approval::Inference(review);
        self
    }
}
