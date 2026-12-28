use super::*;
use crate::{storage::Bytes, wire::scalar::encode_u64};
use hmac::{Hmac, KeyInit, Mac, digest::FixedOutput};
use session::Binding;
use sha2::Sha256;
use xml::opt;

const TAG: usize = 32;
const PROFILE: &[u8] = b"cloud-sdk-scaleway:S3:ledger:v1\0";
const FORMAT: F<'_> = F::record(
    "ScalewayMultipartLedger",
    &[
        F::text("Generation"),
        F::text("Host"),
        F::text("Project"),
        F::text("Bucket"),
        opt("Owner"),
        F::text("Key"),
        F::text("UploadId"),
        F::text("Length"),
        F::text("Size"),
        F::text("Checksums"),
        F::text("State"),
        F::text("Attempt"),
        F::text("Replacing"),
        F::record("Part", &[F::text("Number"), F::text("ETag"), opt("SHA256")])
            .occurs(Occurs::Repeated),
    ],
);

/// Independently retained expectations, never read from the untrusted envelope.
pub struct Resume<'a> {
    /// Previously initiated exact key.
    pub key: ObjectKey<'a>,
    /// Trusted service-issued upload ID.
    pub upload_id: &'a str,
    /// Expected positive generation from rollback-protected caller state.
    pub generation: u64,
    /// Original immutable geometry and checksum profile.
    pub plan: Plan,
}

fn authenticator(key: &[u8; 32], bytes: &[u8]) -> Result<Hmac<Sha256>> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).map_err(|_| Error::Integrity)?;
    mac.update(PROFILE);
    mac.update(bytes);
    Ok(mac)
}

fn state(s: State) -> &'static str {
    match s {
        State::Open => "open",
        State::PartPending => "part",
        State::CompletionPending => "completion",
        State::AbortPending => "abort",
        State::Completed => "completed",
        State::Aborted => "aborted",
    }
}

fn algorithm(c: Checksums) -> &'static str {
    match c {
        Checksums::ContentMd5 => "md5",
        Checksums::CompositeSha256 => "sha256",
    }
}

impl Session {
    /// Create a caller-owned authenticated snapshot. Use an independent
    /// high-entropy checkpoint MAC key, never the API secret. This authenticates
    /// but does not encrypt the snapshot; protect confidentiality separately.
    pub fn checkpoint(&self, mac_key: &[u8; 32], generation: u64) -> Result<Bytes> {
        if generation == 0 {
            return Err(Error::Input);
        }
        let mut doc = Document::new("ScalewayMultipartLedger")?;
        for (k, v) in [
            ("Generation", generation),
            ("Length", self.plan.length),
            ("Size", self.plan.size),
            ("Attempt", self.attempt),
        ] {
            doc.leaf(k, encode_u64(v)?.as_str())?;
        }
        for (k, v) in [
            ("Host", self.binding.host.as_str()),
            ("Project", self.binding.project.as_str()),
            ("Bucket", self.binding.bucket.as_str()),
            ("Key", self.key()),
            ("UploadId", self.upload_id()),
            ("Checksums", algorithm(self.plan.checksums)),
            ("State", state(self.state)),
            ("Replacing", if self.replacing { "true" } else { "false" }),
        ] {
            doc.leaf(k, v)?;
        }
        if let Some(owner) = &self.binding.owner {
            doc.leaf("Owner", owner.as_str())?;
        }
        for part in &self.parts {
            doc.start("Part")?;
            doc.number("Number", u32::from(part.number))?;
            doc.leaf("ETag", part.etag.as_str())?;
            if let Some(sum) = &part.checksum {
                doc.leaf("SHA256", sum.base64()?.as_str())?;
            }
            doc.end()?;
        }
        let doc = doc.finish(FORMAT)?;
        let bytes = doc.as_str().as_bytes();
        let mut snapshot = Bytes::zeroed(TAG.checked_add(bytes.len()).ok_or(Error::Limit)?)?;
        let (tag, body) = snapshot.0.split_at_mut_checked(TAG).ok_or(Error::Limit)?;
        body.copy_from_slice(bytes);
        FixedOutput::finalize_into(
            authenticator(mac_key, body)?,
            tag.try_into().map_err(|_| Error::Limit)?,
        );
        Ok(snapshot)
    }

    /// Restore the exact ledger only after MAC, generation, owner, endpoint,
    /// plan and continuity checks. Never grants automatic retry authority.
    pub fn resume(
        client: Storage<'_>,
        expected: Resume<'_>,
        mac_key: &[u8; 32],
        bytes: &[u8],
    ) -> Result<Self> {
        let (tag, body) = bytes.split_at_checked(TAG).ok_or(Error::Integrity)?;
        if body.len() > xml::DOCUMENT_LIMIT {
            return Err(Error::Limit);
        }
        authenticator(mac_key, body)?
            .verify_slice(tag)
            .map_err(|_| Error::Integrity)?;
        xml::document(body, FORMAT, |root| restore(client, expected, root))
    }
}

fn restore(client: Storage<'_>, expected: Resume<'_>, root: xml::Node<'_, '_>) -> Result<Session> {
    let binding = Binding {
        project: xml::required(root, "Project")?,
        host: xml::required(root, "Host")?,
        bucket: xml::required(root, "Bucket")?,
        owner: xml::optional(root, "Owner")?,
    };
    binding.verify(client)?;
    let plan = expected.plan;
    let key = xml::required(root, "Key")?;
    let id = xml::required(root, "UploadId")?;
    let n = |name: &str| xml::number::<u64>(xml::child(root, name)?);
    if expected.generation == 0
        || n("Generation")? != expected.generation
        || key.as_str() != expected.key.as_str()
        || id.as_str() != expected.upload_id
        || n("Length")? != plan.length
        || n("Size")? != plan.size
        || xml::required(root, "Checksums")?.as_str() != algorithm(plan.checksums)
    {
        return Err(Error::Scope);
    }
    upload_id(id.as_str())?;
    let phase = xml::required(root, "State")?;
    let current = [
        State::Open,
        State::PartPending,
        State::CompletionPending,
        State::AbortPending,
        State::Completed,
        State::Aborted,
    ]
    .into_iter()
    .find(|&s| state(s) == phase.as_str())
    .ok_or(Error::Integrity)?;
    let attempt = n("Attempt")?;
    let replacing = object::mutate::boolean(xml::required(root, "Replacing")?.as_str())?;
    let mut next = 1;
    let parts = xml::many(root, "Part", usize::from(plan.count), |node| {
        let number = xml::number::<u16>(xml::child(node, "Number")?)?;
        if number != next {
            return Err(Error::Integrity);
        }
        next = number.checked_add(1).ok_or(Error::Limit)?;
        let etag = xml::required(node, "ETag")?;
        object::ETag::new(etag.as_str()).map_err(|_| Error::Integrity)?;
        let checksum = xml::optional(node, "SHA256")?
            .map(|t| Checksum::from_base64(t.as_str()))
            .transpose()?;
        if plan.checksums == Checksums::CompositeSha256 && checksum.is_none() {
            return Err(Error::Integrity);
        }
        Ok(Part {
            number,
            etag,
            checksum,
        })
    })?;
    let complete = parts.len() == usize::from(plan.count);
    if !complete && matches!(current, State::CompletionPending | State::Completed)
        || complete && (current == State::PartPending || replacing)
        || u64::try_from(parts.len()).map_err(|_| Error::Limit)? > attempt
    {
        return Err(Error::Integrity);
    }
    Ok(Session {
        binding,
        key,
        id,
        plan,
        parts,
        state: current,
        attempt,
        replacing,
    })
}

impl<T> Request<'_, T> {
    /// Persist the pending multipart state before authorization and dispatch.
    /// A crash after handoff must not restore a previous open snapshot.
    pub fn multipart_checkpoint(&self, mac_key: &[u8; 32], generation: u64) -> Result<Bytes> {
        self.data
            .session
            .ok_or(Error::Unsupported)?
            .checkpoint(mac_key, generation)
    }
}
