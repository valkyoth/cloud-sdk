use super::*;

/// Reviewed principal of an IAM policy. No cross-kind UUID substitution.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PolicyPrincipal<'a> {
    /// One user in the organization.
    User(ResourceId<'a>),
    /// One application in the organization.
    Application(ResourceId<'a>),
    /// A group, including future membership changes.
    Group(ResourceId<'a>),
    /// Explicitly detach or create without a principal.
    Unassigned,
}

/// Scope checked against the selected organization and the exact rule.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RuleScope<'a> {
    /// Entire reviewed organization, potentially including future projects.
    Organization,
    /// A nonempty ordered selection of projects independently verified to belong to it.
    Projects(&'a [ProjectId<'a>]),
}

/// Independent approval of one rule, not inferred from a prepared request.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PolicyRule<'a> {
    /// Exact, ordered permission set names from a fresh inventory.
    pub permissions: &'a [&'a str],
    /// Scope compatible with all the permission sets.
    pub scope: RuleScope<'a>,
    /// Deny rather than grant these permissions.
    pub deny: bool,
    /// Exact provider condition, or an explicitly unconditional rule.
    pub condition: Option<&'a str>,
}

/// Explicit key lifetime decision. Use an independently sampled trusted clock.
#[derive(Clone, Copy)]
pub enum KeyLifetime {
    /// Request expiration at the reviewed future instant.
    Expires {
        /// Time of this review.
        now: Timestamp,
        /// Requested expiry, strictly later than `now`.
        at: Timestamp,
    },
    /// Create without an explicit expiry. Organization limits may still apply.
    ProviderDefault,
}

/// A tested login route explicitly left enabled in a login-method patch.
#[derive(Clone, Copy)]
pub enum LoginMethod {
    /// Password login.
    Password,
    /// OAuth2 login.
    OAuth2,
    /// Login using an authentication code.
    MagicCode,
    /// An independently validated SAML login.
    Saml,
}

/// One security operation reviewed against fresh, independent state.
///
/// These decisions do not carry credentials and do not implement `Debug`.
/// A permit still binds the entire request, not just these additional facts.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub enum IamSecurity<'a> {
    /// Query the server's decisions; not a grant or an authorization cache.
    CheckPermissions,
    /// Create this exact policy with the specified principal and grants.
    CreatePolicy(&'a str, PolicyPrincipal<'a>, &'a [PolicyRule<'a>]),
    /// Edit this policy. `None` preserves the principal, unlike `Unassigned`.
    UpdatePolicy(ResourceId<'a>, Option<PolicyPrincipal<'a>>),
    /// Clone this reviewed source policy.
    ClonePolicy(ResourceId<'a>),
    /// Revoke this policy.
    DeletePolicy(ResourceId<'a>),
    /// Overwrite all rules on this policy with the nonempty reviewed slice.
    ReplaceRules(ResourceId<'a>, &'a [PolicyRule<'a>]),
    /// Remove all rules on this policy, including any denies.
    ClearRules(ResourceId<'a>),
    /// Create an API key for this bearer, optional default project and lifetime.
    CreateApiKey(IamPrincipal<'a>, Option<ProjectId<'a>>, KeyLifetime),
    /// Edit this access-key identifier. Supply the new default project and/or
    /// expiry only for fields being changed. Expiry cannot be cleared.
    UpdateApiKey(&'a str, Option<ProjectId<'a>>, Option<KeyLifetime>),
    /// Irreversibly revoke this key after checking replacement access.
    DeleteApiKey(&'a str),
    /// Revoke the JWT with this exact identifier, never a raw bearer token.
    DeleteJwt(ResourceId<'a>),
    /// Change the organization's login alias.
    SetAlias(&'a str),
    /// Change login methods, explicitly preserving this working route.
    LoginMethods(LoginMethod),
    /// Change security settings, explicitly acknowledging any relaxations.
    SecuritySettings {
        /// Allow password renewal to be disabled.
        disable_renewal: bool,
        /// Allow the maximum key lifetime to be removed.
        unlimited_keys: bool,
    },
    /// Parse this exact untrusted metadata file without establishing trust.
    ParseMetadata(&'a [u8]),
    /// Enable SAML with a separately verified fallback login.
    EnableSaml,
    /// Replace the specified entity ID and/or HTTPS sign-on URL on this provider.
    UpdateSaml(ResourceId<'a>, Option<&'a str>, Option<&'a str>),
    /// Remove this SAML provider.
    DeleteSaml(ResourceId<'a>),
    /// Add a certificate to this SAML provider; review type and exact content.
    AddCertificate(ResourceId<'a>, &'a str, &'a str),
    /// Remove this exact certificate after verifying a valid replacement.
    DeleteCertificate(ResourceId<'a>),
    /// Enable provisioning after reviewing automatic membership changes.
    EnableScim,
    /// Disable this provisioning integration.
    DeleteScim(ResourceId<'a>),
    /// Create a new one-time token on this provisioning integration.
    CreateScimToken(ResourceId<'a>),
    /// Revoke this exact token ID, not the bearer token itself.
    DeleteScimToken(ResourceId<'a>),
}

impl<'a> Intent<'a> {
    /// Confirm one operation reviewed for this exact organization.
    pub const fn iam_security(mut self, org: OrganizationId<'a>, review: IamSecurity<'a>) -> Self {
        self.approval = Approval::IamSecurity(org, review, false);
        self
    }

    /// Confirm that an independent administrator and login/recovery route
    /// have been tested and will survive this configuration change.
    /// Call after `iam_security`. Replacing the decision resets this confirmation.
    pub fn iam_recovery(mut self, org: OrganizationId<'a>) -> Self {
        self.approval = match self.approval {
            Approval::IamSecurity(expected, review, _) if expected == org => {
                Approval::IamSecurity(expected, review, true)
            }
            _ => Approval::None,
        };
        self
    }
}
