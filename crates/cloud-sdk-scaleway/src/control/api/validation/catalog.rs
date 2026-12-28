//! Response-only exceptions for specific observed public metadata. The
//! locked schemas, request encoders and all other operations stay strict.

use super::*;

#[derive(Clone, Copy)]
enum Form {
    NullRecord,
    EmptyReference,
    LabReference,
    SearchResult,
}

#[derive(Clone, Copy)]
pub(super) struct Catalog {
    path: &'static [&'static str],
    form: Form,
}

impl Catalog {
    pub(super) fn for_operation(id: &str) -> Option<Self> {
        use Form::{EmptyReference, LabReference, NullRecord};
        use datalab::v1beta1::api as lab;
        let (path, form): (&'static [&'static str], Form) = match id {
            domain::v2beta1::registrar::SearchAvailableDomains::ID => {
                (&["tld"], Form::SearchResult)
            }
            instance::v1::api::ListServersTypes::ID => (&["servers", "gpu_info"], NullRecord),
            instance::v2alpha1::api::ListServerTypes::ID => {
                (&["server_types", "gpu_info"], NullRecord)
            }
            rdb::v1::api::ListNodeTypes::ID => (&["node_types", "volume_constraint"], NullRecord),
            k8s::v1::api::ListVersions::ID | serverless_sqldb::v1alpha1::api::ListVersions::ID => {
                (&["versions", "srn"], EmptyReference)
            }
            k8s::v1::api::ListClusterTypes::ID => (&["cluster_types", "srn"], EmptyReference),
            lab::ListClusterVersions::ID => (&["clusters", "versions", "srn"], LabReference),
            lab::ListNotebookVersions::ID => (&["notebooks", "versions", "srn"], LabReference),
            lab::ListNodeTypes::ID => (&["node_types", "srn"], LabReference),
            _ => return None,
        };
        Some(Self { path, form })
    }

    pub(super) fn descend(self, name: &str) -> Option<Self> {
        // The Registrar quickstart returns a null TLD for unsupported suffixes.
        // Both result locations share the same AvailableDomain schema.
        if matches!(self.form, Form::SearchResult) {
            return matches!(name, "available_domains" | "exact_match_domain").then_some(Self {
                form: Form::NullRecord,
                ..self
            });
        }
        let (next, path) = self.path.split_first()?;
        (*next == name).then_some(Self { path, ..self })
    }

    pub(super) fn accepts(self, field: &Member, v: &Value) -> Result<bool> {
        if field.required || !self.path.is_empty() {
            return Ok(false);
        }
        Ok(match (self.form, field.rule.kind, v.kind()) {
            (Form::NullRecord, Kind::Object(_), Json::Null) => true,
            (Form::EmptyReference, Kind::Srn, Json::Text) => v.with_text(str::is_empty)?,
            (Form::LabReference, Kind::Srn, Json::Text) => v.with_text(|name| {
                lab_reference(name).is_some()
                    && field
                        .rule
                        .pattern
                        .is_some_and(|p| matches_pattern(p, name.as_bytes()) == Some(true))
            })?,
            _ => false,
        })
    }
}

// The Data Lab catalog patterns allow a domain other than scw.eu. Such
// metadata is not a trusted Srn and must never be repaired or navigated.
pub(in crate::control::api) fn lab_reference(text: &str) -> Option<(&str, &str)> {
    let (partition, tail) = text
        .strip_prefix("srn://datalab.")?
        .split_once("/regions/fr-par/")?;
    if partition == "scw.eu"
        || partition.len() > 245
        || !partition.split('.').all(|label| {
            let bytes = label.as_bytes();
            (1..=63).contains(&bytes.len())
                && bytes.first().is_some_and(u8::is_ascii_alphanumeric)
                && bytes.last().is_some_and(u8::is_ascii_alphanumeric)
                && bytes
                    .iter()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
        })
    {
        return None;
    }
    let (kind, id) = tail.split_once('/')?;
    if matches!(
        kind,
        "cluster-versions" | "notebook-versions" | "node-types"
    ) && (1..=128).contains(&id.len())
        && id.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
    {
        Some((kind, id))
    } else {
        None
    }
}
