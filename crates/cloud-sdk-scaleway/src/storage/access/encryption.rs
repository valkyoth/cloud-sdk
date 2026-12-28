use super::*;
use crate::identity::{ProjectId, Region, ResourceId};

/// A caller-admitted KMS key. Its UUID alone cannot establish its Project
/// or region. Supply those from independent Key Manager configuration.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Key<'a> {
    /// Admitted project.
    pub project: ProjectId<'a>,
    /// Admitted region.
    pub region: Region,
    /// Exact key UUID, never key material or a remote URL.
    pub id: ResourceId<'a>,
}

/// Server-managed encryption selection. Never falls back to plaintext.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Encryption<'a> {
    /// Native object encryption, SSE-ONE.
    Native,
    /// Key Manager encryption with an explicit bucket-key choice.
    Kms {
        /// Independently admitted key.
        key: Key<'a>,
        /// Whether to use a bucket key.
        bucket_key: bool,
    },
}

/// Observed configuration. A returned key ID is not a trusted Key binding.
#[derive(Debug, Eq, PartialEq)]
pub enum EncryptionStatus {
    /// Native object encryption.
    Native,
    /// Key Manager, with an observed key identifier and bucket key setting.
    Kms {
        /// Returned ID. Check it independently before selecting a key.
        id: Text,
        /// Bucket key switch.
        bucket_key: bool,
    },
}

const CONFIG: F<'_> = F::record(
    "ServerSideEncryptionConfiguration",
    &[F::record(
        "Rule",
        &[
            F::record(
                "ApplyServerSideEncryptionByDefault",
                &[F::text("SSEAlgorithm"), opt("KMSMasterKeyID")],
            ),
            opt("BucketKeyEnabled"),
        ],
    )],
);

impl Encryption<'_> {
    fn verify(self, c: Storage<'_>) -> Result<()> {
        if let Self::Kms { key, .. } = self
            && (key.region != c.region || key.project != c.project)
        {
            return Err(Error::Scope);
        }
        Ok(())
    }

    pub(in crate::storage) fn apply(self, d: &mut Data<'_>) -> Result<()> {
        self.verify(d.client)?;
        match self {
            Self::Native => d.header("x-amz-server-side-encryption", "AES256"),
            Self::Kms { key, bucket_key } => {
                d.retain(&[
                    "x-amz-server-side-encryption-aws-kms-key-id",
                    "x-amz-server-side-encryption-bucket-key-enabled",
                ])?;
                d.header("x-amz-server-side-encryption", "aws:kms")?;
                d.header(
                    "x-amz-server-side-encryption-aws-kms-key-id",
                    key.id.as_str(),
                )?;
                d.header(
                    "x-amz-server-side-encryption-bucket-key-enabled",
                    if bucket_key { "true" } else { "false" },
                )
            }
        }
    }
}

impl<'a> Storage<'a> {
    /// Inspect the single default encryption rule.
    pub fn get_bucket_encryption(self) -> Result<Request<'a, EncryptionStatus>> {
        self.plan(Action::GetBucketEncryption, Intent::Read, None, OK, 8192)?
            .finish(|_, r| {
                xml::document(r.body(), CONFIG, |root| {
                    let rule = xml::child(root, "Rule")?;
                    let setting = xml::child(rule, "ApplyServerSideEncryptionByDefault")?;
                    let kind = xml::required(setting, "SSEAlgorithm")?;
                    let id = xml::optional(setting, "KMSMasterKeyID")?;
                    let bucket_key = xml::optional(rule, "BucketKeyEnabled")?
                        .map(|v| mutate::boolean(v.as_str()))
                        .transpose()?
                        .unwrap_or(false);
                    match (kind.as_str(), id) {
                        ("AES256", None) if !bucket_key => Ok(EncryptionStatus::Native),
                        ("aws:kms", Some(id)) => {
                            ResourceId::new(id.as_str()).map_err(|_| Error::Response)?;
                            Ok(EncryptionStatus::Kms { id, bucket_key })
                        }
                        _ => Err(Error::Response),
                    }
                })
            })
    }

    /// Set default SSE-ONE or SSE-KMS on new objects only.
    pub fn put_bucket_encryption(self, settings: Encryption<'_>) -> Result<Request<'a, ()>> {
        settings.verify(self)?;
        let mut d = self.plan(Action::PutBucketEncryption, Intent::Security, None, OK, 0)?;
        let mut doc = Document::new("ServerSideEncryptionConfiguration")?;
        doc.start("Rule")?;
        doc.start("ApplyServerSideEncryptionByDefault")?;
        let enabled = match settings {
            Encryption::Native => {
                doc.leaf("SSEAlgorithm", "AES256")?;
                false
            }
            Encryption::Kms { key, bucket_key } => {
                doc.leaf("SSEAlgorithm", "aws:kms")?;
                doc.leaf("KMSMasterKeyID", key.id.as_str())?;
                bucket_key
            }
        };
        doc.end()?;
        doc.leaf("BucketKeyEnabled", if enabled { "true" } else { "false" })?;
        doc.end()?;
        d.document("application/xml", doc.finish(CONFIG)?)?;
        d.empty()
    }

    /// Remove the default rule with explicit protection-removal consent.
    pub fn delete_bucket_encryption(self) -> Result<Request<'a, ()>> {
        self.plan(
            Action::DeleteBucketEncryption,
            Intent::RemoveProtection,
            None,
            DELETED,
            0,
        )?
        .empty()
    }
}
