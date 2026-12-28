use super::*;
use crate::storage::bucket::Tag;
use object::{Properties, StorageClass, write};

/// Content options fixed at upload creation. Conditional writes belong only
/// on CompleteMultipartUpload, never on creation or individual parts.
#[derive(Clone, Copy, Default)]
pub struct Initiate<'a> {
    /// Object content headers.
    pub properties: Properties<'a>,
    /// Optional storage class.
    pub class: Option<StorageClass>,
    /// Final object tags.
    pub tags: &'a [Tag],
}

/// Durable workflow state. Pending states also cover cancellation and lost replies.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum State {
    /// Ready for exactly the next part, completion or explicit abort.
    Open,
    /// The next part may have been stored.
    PartPending,
    /// Completion may have succeeded. Never infer success from absence.
    CompletionPending,
    /// The upload may have been aborted.
    AbortPending,
    /// Completion response and local history verified.
    Completed,
    /// Explicit abort acknowledged.
    Aborted,
}

#[derive(Debug, Eq, PartialEq)]
pub(super) struct Binding {
    pub project: Text,
    pub host: Text,
    pub bucket: Text,
    pub owner: Option<Text>,
}

impl Binding {
    pub fn new(client: Storage<'_>) -> Result<Self> {
        Ok(Self {
            project: Text::copy(client.project.as_str())?,
            bucket: Text::copy(client.bucket().ok_or(Error::Scope)?.as_str())?,
            host: Text::copy(client.endpoint().host())?,
            owner: client.owner.map(Text::copy).transpose()?,
        })
    }

    pub fn verify(&self, client: Storage<'_>) -> Result<()> {
        if self.project.as_str() != client.project.as_str()
            || self.bucket.as_str() != client.bucket().ok_or(Error::Scope)?.as_str()
            || self.host.as_str() != client.endpoint().host()
            || self.owner.as_ref().map(Text::as_str) != client.owner
        {
            return Err(Error::Scope);
        }
        Ok(())
    }
}

#[derive(Debug)]
pub(super) struct Stamp {
    binding: Binding,
    id: Text,
    key: Text,
    attempt: u64,
}

impl Stamp {
    pub fn new(data: &Data<'_>) -> Result<Self> {
        let session = data.session.ok_or(Error::Scope)?;
        Ok(Self {
            binding: Binding::new(data.client)?,
            id: Text::copy(session.id.as_str())?,
            key: Text::copy(session.key.as_str())?,
            attempt: session.attempt,
        })
    }

    pub fn verify(&self, s: &Session) -> Result<()> {
        if self.binding != s.binding
            || self.id != s.id
            || self.key != s.key
            || self.attempt != s.attempt
        {
            return Err(Error::Scope);
        }
        Ok(())
    }
}

/// Non-cloneable upload ledger. Keep it until completion or explicit abort.
/// Dropping the ledger never performs network cleanup.
#[derive(Debug)]
pub struct Session {
    pub(super) binding: Binding,
    pub(super) key: Text,
    pub(super) id: Text,
    pub(super) plan: Plan,
    pub(super) parts: Vec<Part>,
    pub(super) state: State,
    pub(super) attempt: u64,
    pub(super) replacing: bool,
}

impl Session {
    /// Opaque identifier. Do not log or accept it from an unverified URL.
    #[must_use]
    pub fn upload_id(&self) -> &str {
        self.id.as_str()
    }

    /// Exact object key.
    #[must_use]
    pub fn key(&self) -> &str {
        self.key.as_str()
    }

    /// Confirmed plan.
    #[must_use]
    pub const fn plan(&self) -> Plan {
        self.plan
    }

    /// Local reconciliation state.
    #[must_use]
    pub const fn state(&self) -> State {
        self.state
    }

    /// Confirmed contiguous part receipts.
    #[must_use]
    pub fn parts(&self) -> &[Part] {
        &self.parts
    }

    /// Next required part number; None once all receipts are present.
    #[must_use]
    pub fn next_part(&self) -> Option<u16> {
        let next = u16::try_from(self.parts.len()).ok()?.checked_add(1)?;
        (next <= self.plan.count).then_some(next)
    }

    pub(super) fn ready(&self, client: Storage<'_>) -> Result<()> {
        self.binding.verify(client)?;
        if self.state != State::Open {
            return Err(Error::Consent);
        }
        Ok(())
    }
}

pub(super) fn mark(attempt: &mut u64, state: &mut State, next: State) -> Result<()> {
    *attempt = attempt.checked_add(1).ok_or(Error::Limit)?;
    *state = next;
    Ok(())
}

impl<'a> Storage<'a> {
    /// Start a new upload. Success requires an exact bucket/key match and a
    /// validated service-issued identifier, not just HTTP 200.
    pub fn create_multipart_upload(
        self,
        key: ObjectKey<'a>,
        plan: Plan,
        options: Initiate<'a>,
    ) -> Result<Request<'a, Session>> {
        let mut d = self.plan(
            Action::CreateMultipartUpload,
            Intent::Write,
            Some(key),
            OK,
            16 * 1024,
        )?;
        options.properties.apply(&mut d)?;
        if let Some(class) = options.class {
            d.header("x-amz-storage-class", class.token())?;
        }
        write::tagging(&mut d, options.tags)?;
        if plan.checksums == Checksums::CompositeSha256 {
            d.header("x-amz-checksum-algorithm", "SHA256")?;
            d.header("x-amz-checksum-type", "COMPOSITE")?;
        }
        d.retain(&[
            "x-amz-checksum-algorithm",
            "x-amz-checksum-type",
            "x-amz-abort-date",
            "x-amz-abort-rule-id",
            "x-amz-server-side-encryption",
        ])?;
        d.check = Check::Create(plan);
        d.finish(|d, r| {
            let Check::Create(plan) = d.check else {
                return Err(Error::Scope);
            };
            let algorithm = header(r, "x-amz-checksum-algorithm")?;
            let kind = header(r, "x-amz-checksum-type")?;
            if plan.checksums == Checksums::CompositeSha256
                && (algorithm.is_some_and(|s| s != "SHA256")
                    || kind.is_some_and(|s| s != "COMPOSITE"))
            {
                return Err(Error::Integrity);
            }
            xml::document(
                r.body(),
                F::record(
                    "InitiateMultipartUploadResult",
                    &[F::text("Bucket"), F::text("Key"), F::text("UploadId")],
                ),
                |root| {
                    identity(d, root)?;
                    let id = xml::required(root, "UploadId")?;
                    upload_id(id.as_str()).map_err(|_| Error::Response)?;
                    Ok(Session {
                        binding: Binding::new(d.client)?,
                        id,
                        key: xml::required(root, "Key")?,
                        plan,
                        parts: reserve(usize::from(plan.count))?,
                        state: State::Open,
                        attempt: 0,
                        replacing: false,
                    })
                },
            )
        })
    }
}
