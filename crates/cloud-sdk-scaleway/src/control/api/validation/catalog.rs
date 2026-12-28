//! Response-only exceptions for specific observed public metadata. The
//! locked schemas, request encoders and all other operations stay strict.

use super::*;

#[derive(Clone, Copy)]
enum Form {
    NullRecord,
    EmptyReference,
}

#[derive(Clone, Copy)]
pub(super) struct Catalog {
    path: &'static [&'static str],
    form: Form,
}

impl Catalog {
    pub(super) fn for_operation(id: &str) -> Option<Self> {
        use Form::{EmptyReference, NullRecord};
        let (path, form): (&'static [&'static str], Form) = match id {
            instance::v1::api::ListServersTypes::ID => (&["servers", "gpu_info"], NullRecord),
            instance::v2alpha1::api::ListServerTypes::ID => {
                (&["server_types", "gpu_info"], NullRecord)
            }
            rdb::v1::api::ListNodeTypes::ID => (&["node_types", "volume_constraint"], NullRecord),
            k8s::v1::api::ListVersions::ID | serverless_sqldb::v1alpha1::api::ListVersions::ID => {
                (&["versions", "srn"], EmptyReference)
            }
            k8s::v1::api::ListClusterTypes::ID => (&["cluster_types", "srn"], EmptyReference),
            _ => return None,
        };
        Some(Self { path, form })
    }

    pub(super) fn descend(self, name: &str) -> Option<Self> {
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
            _ => false,
        })
    }
}
