use super::*;
use k::GenerateKeyMaterialImportParametersResponse as Parameters;
use k::ImportKeyMaterialRequestEncryptedKeyMaterial as Wrapped;

/// The three documented wrapping choices. No encryption is performed here.
#[derive(Clone, Copy)]
pub enum Wrapping {
    /// RSA OAEP 2048 SHA-256.
    Oaep2048,
    /// RSA OAEP 3072 SHA-256.
    Oaep3072,
    /// RSA OAEP 4096 SHA-256.
    Oaep4096,
}
impl Wrapping {
    /// Wire name for parameter generation.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Oaep2048 => Algorithm::Oaep2048.name(),
            Self::Oaep3072 => Algorithm::Oaep3072.name(),
            Self::Oaep4096 => Algorithm::Oaep4096.name(),
        }
    }
    fn length(self) -> usize {
        match self {
            Self::Oaep2048 => 256,
            Self::Oaep3072 => 384,
            Self::Oaep4096 => 512,
        }
    }
}

/// Keep this independent binding with the private parameter result. The
/// provider echoes the key ID but not the requested wrapping algorithm.
#[derive(Clone, Copy)]
pub struct ImportPlan<'a> {
    /// Reviewed project.
    pub project: ProjectId<'a>,
    /// Reviewed key region.
    pub region: Region,
    /// Pending key UUID.
    pub key: ResourceId<'a>,
    /// Current rotation count.
    pub rotations: u32,
    /// Exact algorithm used outside the SDK.
    pub wrapping: Wrapping,
}
impl ImportPlan<'_> {
    pub(super) fn check(self, s: Subject<'_>, key: Snapshot<'_>) -> Result<()> {
        scope(s.account().project() == Some(self.project) && locality(s)? == self.region)?;
        confirm(key.id == self.key && key.rotations == self.rotations)
    }
}

/// Scoped parameter storage. Neither the token nor its guard is exposed.
/// Both scratch arrays are cleared on drop, including failed conversion.
pub struct ImportToken<'a> {
    plan: ImportPlan<'a>,
    public: SecretBuffer<'a>,
    public_len: usize,
    token: SecretBuffer<'a>,
    token_len: usize,
}

impl ImportToken<'_> {
    /// Pass the returned opaque public bytes and reviewed algorithm to a trusted
    /// wrapping integration. Validate the public key independently before use.
    pub fn with_public_key<T>(&self, read: impl FnOnce(Wrapping, &[u8]) -> T) -> Result<T> {
        Ok(read(
            self.plan.wrapping,
            self.public
                .as_slice()
                .get(..self.public_len)
                .ok_or(ContractError::Limit)?,
        ))
    }
    fn bytes(&self) -> Result<&[u8]> {
        self.token
            .as_slice()
            .get(..self.token_len)
            .ok_or(ContractError::Limit)
    }
}

impl ControlResponse<k::GenerateKeyMaterialImportParameters> {
    /// Consume the checked result using the same plan submitted for this call.
    /// Provide up to 16 KiB for each field. Drop the token after one attempt.
    pub fn into_import_token<'a>(
        self,
        plan: ImportPlan<'a>,
        public: &'a mut [u8],
        token: &'a mut [u8],
    ) -> Result<ImportToken<'a>> {
        let mut public = SecretBuffer::new(public);
        let mut token = SecretBuffer::new(token);
        let view = self.data()?;
        scope(
            view.get(Parameters::KEY_ID)?
                .required()?
                .inspect(|s| s == plan.key.as_str())?,
        )?;
        let public_len =
            protected::decode(view.get(Parameters::PUBLIC_KEY)?.required()?, &mut public)?.len();
        let token_len =
            protected::decode(view.get(Parameters::IMPORT_TOKEN)?.required()?, &mut token)?.len();
        Ok(ImportToken {
            plan,
            public,
            public_len,
            token,
            token_len,
        })
    }
}

/// Bind the exact protected ciphertext and optional salt to a parameter result.
#[derive(Clone, Copy)]
pub struct Import<'a> {
    /// Checked parameter handoff.
    pub token: &'a ImportToken<'a>,
    /// Already wrapped material.
    pub wrapped: &'a SecretBuffer<'a>,
    /// Optional protected salt.
    pub salt: Option<&'a SecretBuffer<'a>>,
}

impl<'a> Import<'a> {
    /// Construct the nested record without exposing a token getter. Supply
    /// `salt` separately on the outer request when present.
    pub fn record(self) -> Result<Record<'a, Wrapped>> {
        Wrapped::object()?
            .with(Wrapped::DATA, self.wrapped.as_slice())?
            .with(Wrapped::IMPORT_TOKEN, self.token.bytes()?)
    }

    pub(super) fn check(self, s: Subject<'_>, key: Snapshot<'_>) -> Result<()> {
        self.token.plan.check(s, key)?;
        valid(s.get("key_material").is_none())?;
        let body = nested(s, "encrypted_key_material")?.ok_or(ContractError::Missing)?;
        let Some(Part::Bytes(raw)) = body.get("import_token") else {
            return Err(ContractError::Missing);
        };
        confirm(core::ptr::eq(*raw, self.token.bytes()?))?;
        protected::input(body, "data", Some(self.wrapped), 512)?;
        valid(self.wrapped.as_slice().len() == self.token.plan.wrapping.length())?;
        protected::input(s, "salt", self.salt, 1024)
    }
}

pub(super) fn parameters(s: Subject<'_>, data: &Value) -> Result<()> {
    strict::<Parameters>(data)?;
    returned(s, data, "key_id")?;
    protected::encoded(data, "public_key", 16_384)?;
    protected::encoded(data, "import_token", 16_384)?;
    Ok(())
}
