use super::*;
use crate::{
    storage::bucket::{Owner, discover},
    wire::scalar::Timestamp,
};
use object::{Listing, StorageClass};
use session::Stamp;
use xml::opt;

/// Explicit marker pair and bounded page filters.
#[derive(Clone, Copy, Default)]
pub struct UploadPage<'a> {
    /// Prefix, delimiter and maximum uploads (1..1000).
    pub filter: Listing<'a>,
    /// Exclusive key marker.
    pub key_marker: Option<&'a str>,
    /// Associated upload marker, never used without the key.
    pub upload_marker: Option<&'a str>,
}

/// Observed upload. Its ID is not a transferable session capability.
#[derive(Debug)]
pub struct UploadInfo {
    /// Raw observed key.
    pub key: Text,
    /// Opaque upload identifier.
    pub id: Text,
    /// Initiation time.
    pub initiated: Timestamp,
    /// Reported storage class.
    pub class: Option<StorageClass>,
    /// Optional canonical owner.
    pub owner: Option<Owner>,
    /// Optional initiating principal.
    pub initiator: Option<Owner>,
    /// Observed algorithm label only.
    pub algorithm: Option<Text>,
    /// Observed checksum-type label only.
    pub checksum_type: Option<Text>,
}

/// Ordered list of incomplete uploads. Absence does not prove a successful
/// completion, abort or deletion.
#[derive(Debug)]
pub struct ListingResult {
    /// Upload records, not automatically actionable IDs.
    pub uploads: Vec<UploadInfo>,
    /// Grouped prefixes.
    pub prefixes: Vec<Text>,
    /// Next key and optional upload ID marker.
    pub next: Option<(Text, Option<Text>)>,
    matched: Option<Stamp>,
}

const LIST: F<'_> = F::record(
    "ListMultipartUploadsResult",
    &[
        F::text("Bucket"),
        opt("KeyMarker"),
        opt("UploadIdMarker"),
        opt("Prefix"),
        opt("Delimiter"),
        opt("NextKeyMarker"),
        opt("NextUploadIdMarker"),
        F::text("MaxUploads"),
        F::text("IsTruncated"),
        F::record(
            "Upload",
            &[
                F::text("Key"),
                F::text("UploadId"),
                F::text("Initiated"),
                opt("StorageClass"),
                F::record("Owner", discover::OWNER).occurs(Occurs::Optional),
                F::record("Initiator", discover::OWNER).occurs(Occurs::Optional),
                opt("ChecksumAlgorithm"),
                opt("ChecksumType"),
            ],
        )
        .occurs(Occurs::Repeated),
        F::record("CommonPrefixes", &[F::text("Prefix")]).occurs(Occurs::Repeated),
    ],
);

impl<'a> Storage<'a> {
    /// Discover in-progress uploads. Does not expose unlisted ListParts.
    pub fn list_multipart_uploads(
        self,
        page: UploadPage<'a>,
    ) -> Result<Request<'a, ListingResult>> {
        let mut d = self.plan(
            Action::ListMultipartUploads,
            Intent::Read,
            None,
            OK,
            xml::DOCUMENT_LIMIT,
        )?;
        page.filter.apply(&mut d, "max-uploads")?;
        if let Some(key) = page.key_marker {
            bounded(key, 1024)?;
            d.query("key-marker", key)?;
        }
        if let Some(id) = page.upload_marker {
            if page.key_marker.is_none() {
                return Err(Error::Input);
            }
            upload_id(id)?;
            d.query("upload-id-marker", id)?;
        }
        d.check = Check::Uploads(page);
        d.finish(|d, r| xml::document(r.body(), LIST, |root| decode(d, root)))
    }
}

fn decode(data: &Data<'_>, root: xml::Node<'_, '_>) -> Result<ListingResult> {
    let Check::Uploads(p) = data.check else {
        return Err(Error::Scope);
    };
    let bucket = data.client.bucket().ok_or(Error::Scope)?.as_str();
    if xml::required(root, "Bucket")?.as_str() != bucket {
        return Err(Error::Scope);
    }
    for (name, expected) in [
        ("KeyMarker", p.key_marker),
        ("UploadIdMarker", p.upload_marker),
        ("Prefix", p.filter.prefix),
        ("Delimiter", p.filter.delimiter),
    ] {
        if xml::optional(root, name)?
            .as_ref()
            .map(Text::as_str)
            .unwrap_or_default()
            != expected.unwrap_or_default()
        {
            return Err(Error::Scope);
        }
    }
    let limit = p.filter.max.unwrap_or(1000);
    if xml::number::<u16>(xml::child(root, "MaxUploads")?)? != limit {
        return Err(Error::Response);
    }
    let prefix = p.filter.prefix.unwrap_or_default();
    let mut matched = None;
    let uploads = xml::many(root, "Upload", usize::from(limit), |n| {
        let key = xml::required(n, "Key")?;
        let id = xml::required(n, "UploadId")?;
        bounded(key.as_str(), 1024).map_err(|_| Error::Response)?;
        upload_id(id.as_str()).map_err(|_| Error::Response)?;
        if !key.as_str().starts_with(prefix) {
            return Err(Error::Scope);
        }
        let algorithm = xml::optional(n, "ChecksumAlgorithm")?;
        let checksum_type = xml::optional(n, "ChecksumType")?;
        if let Some(s) = data.session
            && s.id == id
            && s.key == key
        {
            if s.plan.checksums == Checksums::CompositeSha256
                && (algorithm.as_ref().is_some_and(|v| v.as_str() != "SHA256")
                    || checksum_type
                        .as_ref()
                        .is_some_and(|v| v.as_str() != "COMPOSITE"))
            {
                return Err(Error::Integrity);
            }
            matched = Some(Stamp::new(data)?);
        }
        Ok(UploadInfo {
            key,
            id,
            algorithm,
            checksum_type,
            initiated: Timestamp::parse(xml::required(n, "Initiated")?.as_str())?,
            class: xml::optional(n, "StorageClass")?
                .map(|t| StorageClass::parse(t.as_str()))
                .transpose()?,
            owner: n
                .single("Owner")?
                .map(|o| discover::owner(o, None))
                .transpose()?,
            initiator: n
                .single("Initiator")?
                .map(|o| discover::owner(o, None))
                .transpose()?,
        })
    })?;
    let mut seen = reserve(uploads.len())?;
    seen.extend(uploads.iter().map(|u| u.id.as_str()));
    seen.sort_unstable();
    if seen.windows(2).any(|p| p.first() == p.last()) {
        return Err(Error::Response);
    }
    let prefixes = xml::many(
        root,
        "CommonPrefixes",
        usize::from(limit).saturating_sub(uploads.len()),
        |n| {
            let value = xml::required(n, "Prefix")?;
            if !value.as_str().starts_with(prefix)
                || !value
                    .as_str()
                    .ends_with(p.filter.delimiter.ok_or(Error::Scope)?)
            {
                return Err(Error::Scope);
            }
            Ok(value)
        },
    )?;
    let key = xml::optional(root, "NextKeyMarker")?;
    let id = xml::optional(root, "NextUploadIdMarker")?;
    let more = object::mutate::boolean(xml::required(root, "IsTruncated")?.as_str())?;
    if key.is_some() != more || id.is_some() && !more {
        return Err(Error::Response);
    }
    if let Some(k) = &key {
        bounded(k.as_str(), 1024).map_err(|_| Error::Response)?;
        if Some(k.as_str()) == p.key_marker && id.as_ref().map(Text::as_str) == p.upload_marker {
            return Err(Error::Response);
        }
    }
    if let Some(v) = &id {
        upload_id(v.as_str()).map_err(|_| Error::Response)?;
    }
    Ok(ListingResult {
        uploads,
        prefixes,
        next: key.map(|k| (k, id)),
        matched,
    })
}

impl Session {
    /// Probe an uncertain operation. Only a fresh exact upload match in this
    /// request's response can rearm the ledger. Absence is inconclusive.
    pub fn reconcile<'a>(
        &'a self,
        client: Storage<'a>,
        marker: Option<(&'a str, Option<&'a str>)>,
    ) -> Result<Request<'a, ListingResult>> {
        self.binding.verify(client)?;
        if !matches!(
            self.state,
            State::PartPending | State::CompletionPending | State::AbortPending
        ) {
            return Err(Error::Consent);
        }
        let mut request = client.list_multipart_uploads(UploadPage {
            filter: Listing {
                prefix: Some(self.key()),
                ..Default::default()
            },
            key_marker: marker.map(|m| m.0),
            upload_marker: marker.and_then(|m| m.1),
        })?;
        request.data.session = Some(self);
        Ok(request)
    }

    /// Accept positive evidence only after independently establishing that all
    /// prior writers have stopped. A possibly stored part needs destructive
    /// replacement consent; no part receipt is invented from the listing.
    pub fn reopen_after_quiescence(&mut self, listing: ListingResult) -> Result<()> {
        listing.matched.ok_or(Error::Scope)?.verify(self)?;
        match self.state {
            State::PartPending => self.replacing = true,
            State::CompletionPending | State::AbortPending => {}
            _ => return Err(Error::Consent),
        }
        self.state = State::Open;
        Ok(())
    }
}
