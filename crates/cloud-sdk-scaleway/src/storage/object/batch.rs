use super::*;
use crate::{
    storage::{Code, document::Document, text::reserve},
    wire::xml::{Field as F, Occurs},
};
use alloc::vec::Vec;
use xml::opt;

/// Outcome for one requested identity.
#[derive(Debug)]
pub enum Outcome {
    /// Acknowledged, possibly by creating a delete marker.
    Deleted {
        /// Whether a marker was returned.
        marker: Option<bool>,
        /// Marker identity, when returned.
        marker_version: Option<Text>,
    },
    /// A per-key error despite overall HTTP success.
    Failed(Code),
}

/// One exact key/version result.
#[derive(Debug)]
pub struct Deletion {
    /// Key as submitted.
    pub key: Text,
    /// Optional version as submitted.
    pub version: Option<Text>,
    /// Individual outcome.
    pub outcome: Outcome,
}

/// Complete one-to-one response, in request order. Inspect partial failures.
#[derive(Debug)]
#[must_use]
pub struct BatchResult(Vec<Deletion>);

impl BatchResult {
    /// All outcomes, including failures.
    #[must_use]
    pub fn entries(&self) -> &[Deletion] {
        &self.0
    }

    /// True only when every submitted identity was acknowledged.
    #[must_use]
    pub fn all_deleted(&self) -> bool {
        self.0
            .iter()
            .all(|d| matches!(d.outcome, Outcome::Deleted { .. }))
    }
}

const DELETE: F<'_> = F::record(
    "Delete",
    &[
        F::record("Object", &[F::text("Key"), opt("VersionId")]).occurs(Occurs::OneOrMore),
        F::text("Quiet"),
    ],
);

const RESULT: F<'_> = F::record(
    "DeleteResult",
    &[
        F::record(
            "Deleted",
            &[
                F::text("Key"),
                opt("VersionId"),
                opt("DeleteMarker"),
                opt("DeleteMarkerVersionId"),
            ],
        )
        .occurs(Occurs::Repeated),
        F::record(
            "Error",
            &[
                F::text("Key"),
                opt("VersionId"),
                F::text("Code"),
                opt("Message"),
            ],
        )
        .occurs(Occurs::Repeated),
    ],
);

fn outcomes(objects: &[Object<'_>], root: xml::Node<'_, '_>) -> Result<BatchResult> {
    let count = objects.len();
    if root.children().count() != count {
        return Err(Error::Response);
    }
    let mut entries = reserve(count)?;
    entries.resize_with(count, || None);
    for node in root.children() {
        let key = xml::required(node, "Key")?;
        let version = xml::optional(node, "VersionId")?;
        let found = objects
            .iter()
            .position(|o| {
                o.key.as_str() == key.as_str()
                    && o.version.map(Version::as_str) == version.as_ref().map(Text::as_str)
            })
            .ok_or(Error::Scope)?;
        let slot = entries.get_mut(found).ok_or(Error::Response)?;
        if slot.is_some() {
            return Err(Error::Response);
        }
        let outcome = if node.name() == "Deleted" {
            let marker = xml::optional(node, "DeleteMarker")?
                .map(|v| mutate::boolean(v.as_str()))
                .transpose()?;
            let marker_version = xml::optional(node, "DeleteMarkerVersionId")?;
            if let Some(id) = &marker_version {
                if marker != Some(true) {
                    return Err(Error::Response);
                }
                Version::new(id.as_str()).map_err(|_| Error::Response)?;
            }
            Outcome::Deleted {
                marker,
                marker_version,
            }
        } else {
            let code = xml::required(node, "Code")?;
            bounded(code.as_str(), 128).map_err(|_| Error::Response)?;
            Outcome::Failed(xml::classify(code.as_str()))
        };
        *slot = Some(Deletion {
            key,
            version,
            outcome,
        });
    }
    let mut ordered = reserve(count)?;
    for item in entries {
        ordered.push(item.ok_or(Error::Response)?);
    }
    Ok(BatchResult(ordered))
}

impl<'a> Storage<'a> {
    /// Delete 1..1000 distinct object/version pairs. Quiet mode and implicit
    /// bypass are unavailable, so omitted outcomes can never imply success.
    pub fn delete_objects(self, objects: &'a [Object<'a>]) -> Result<Request<'a, BatchResult>> {
        if !(1..=1000).contains(&objects.len()) {
            return Err(Error::Limit);
        }
        let mut d = self.plan(
            Action::DeleteObjects,
            Intent::Destroy,
            None,
            OK,
            xml::DOCUMENT_LIMIT,
        )?;
        let mut doc = Document::new("Delete")?;
        for (i, o) in objects.iter().enumerate() {
            if objects.iter().take(i).any(|p| p == o) {
                return Err(Error::Input);
            }
            doc.start("Object")?;
            doc.leaf("Key", o.key.as_str())?;
            if let Some(v) = o.version {
                doc.leaf("VersionId", v.as_str())?;
            }
            doc.end()?;
        }
        doc.leaf("Quiet", "false")?;
        d.document("application/xml", doc.finish(DELETE)?)?;
        d.check = Check::Batch(objects);
        d.finish(|d, r| {
            let Check::Batch(objects) = d.check else {
                return Err(Error::Scope);
            };
            xml::document(r.body(), RESULT, |root| outcomes(objects, root))
        })
    }
}
