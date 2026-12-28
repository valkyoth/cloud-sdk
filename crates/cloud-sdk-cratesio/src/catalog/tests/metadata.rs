use super::*;

#[test]
fn every_include_expands_only_the_requested_sections() {
    for name in ["serde", "new"] {
        let source = value(if name == "new" { 2 } else { 1 });
        for include in [
            Include::Full,
            Include::Versions,
            Include::Keywords,
            Include::Categories,
            Include::Badges,
            Include::Downloads,
            Include::DefaultVersion,
        ] {
            let choices = [include];
            let params = [Parameter::Include(
                IncludeSet::new(&choices).fixture("include"),
            )];
            let request =
                CatalogRequest::crate_metadata(CrateName::new(name).fixture("name"), &params)
                    .fixture("request");
            let mut v = source.clone();
            for (key, wanted) in [
                (
                    "versions",
                    matches!(
                        include,
                        Include::Full | Include::Versions | Include::DefaultVersion
                    ),
                ),
                (
                    "keywords",
                    matches!(include, Include::Full | Include::Keywords),
                ),
                (
                    "categories",
                    matches!(include, Include::Full | Include::Categories),
                ),
            ] {
                if !wanted {
                    put(&mut v, "", key, Value::Null);
                }
            }
            assert!(changed(request, &v).is_ok(), "{include:?}");
            put(&mut v, "", "keywords", json!(false));
            assert!(changed(request, &v).is_err());
        }
    }
}

#[test]
fn notable_files_validate_both_target_fields_and_analysis_state() {
    let request = *requests().get(1).fixture("metadata request");
    let mut v = value(1);
    for (files, valid) in [
        (json!({"status":"error"}), true),
        (json!({"status":"unknown"}), false),
        (json!({"status":"error","bins":[]}), false),
        (
            json!({"lib":{"path":"src/lib.rs","name":"example","is_proc_macro":true}}),
            true,
        ),
        (json!({"bins":[{"path":"src/main.rs","name":"app"}]}), true),
        (json!({"bins":[{"path":"src/main.rs"}]}), false),
        (json!({"lib":{"name":"example"}}), false),
        (
            json!({"lib":{"name":"example","path":"lib.rs","exists":1}}),
            false,
        ),
        (Value::Null, false),
    ] {
        put(&mut v, "/versions/0", "notable_files", files);
        assert_eq!(changed(request, &v).is_ok(), valid);
    }
}

#[test]
fn metadata_accepts_both_registry_defaults_but_not_partial_expansions() {
    for index in [1, 2] {
        let request = *requests().get(index).fixture("metadata request");
        let mut v = value(index);
        assert!(changed(request, &v).is_ok());
        for key in ["versions", "keywords", "categories"] {
            put(&mut v, "", key, Value::Null);
            put(&mut v, "/crate", key, Value::Null);
            assert_eq!(changed(request, &v).is_ok(), key == "categories");
        }
        let choices = [Include::Keywords];
        let params = [Parameter::Include(
            IncludeSet::new(&choices).fixture("include"),
        )];
        let name = if index == 1 { "serde" } else { "new" };
        let explicit =
            CatalogRequest::crate_metadata(CrateName::new(name).fixture("name"), &params)
                .fixture("explicit request");
        assert!(matches!(changed(explicit, &v), Err(CatalogError::Binding)));
    }
}
#[test]
fn version_expansion_preserves_future_fields_but_checks_known_schema() {
    let request = *requests().get(1).fixture("request");
    let source = value(1);
    let version = source.pointer("/versions/0").fixture("version");
    for key in version.as_object().fixture("record").keys() {
        let mut v = source.clone();
        v.pointer_mut("/versions/0")
            .fixture("version")
            .as_object_mut()
            .fixture("object")
            .remove(key);
        assert!(changed(request, &v).is_err(), "missing {key}");
    }
    let mut v = source.clone();
    put(&mut v, "/versions/0", "future", json!({"extra":true}));
    let CatalogResponse::Crate(model) = changed(request, &v).fixture("future") else {
        unreachable!("metadata");
    };
    assert!(
        model
            .versions
            .as_ref()
            .fixture("versions")
            .first()
            .fixture("version")
            .fields()
            .get("future")
            .fixture("object")
            .is_some()
    );
    for (key, bad) in [
        ("crate", json!("other")),
        ("num", json!("not-semver")),
        ("checksum", json!("no")),
        ("id", json!(0)),
        ("created_at", json!("2026-02-30T00:00:00Z")),
        ("features", json!({"feature":[false]})),
        ("audit_actions", json!([{}])),
        ("published_by", json!({})),
        ("trustpub_data", json!({"provider":"not-reviewed"})),
    ] {
        let mut v = source.clone();
        put(&mut v, "/versions/0", key, bad);
        assert!(changed(request, &v).is_err(), "{key}");
    }
}
#[test]
fn details_bind_returned_names_and_reject_malformed_crate_links() {
    let source = value(1);
    let request = *requests().get(1).fixture("request");
    for field in ["id", "name"] {
        let mut v = source.clone();
        put(&mut v, "/crate", field, json!("another"));
        assert!(matches!(changed(request, &v), Err(CatalogError::Binding)));
    }
    let mut v = source.clone();
    put(&mut v, "/crate/links", "owners", json!(false));
    assert!(changed(request, &v).is_err());
}

#[test]
fn default_version_include_cannot_substitute_another_valid_version() {
    let choices = [Include::DefaultVersion];
    let params = [Parameter::Include(
        IncludeSet::new(&choices).fixture("include"),
    )];
    let request = CatalogRequest::crate_metadata(CrateName::new("serde").fixture("name"), &params)
        .fixture("request");
    let mut v = value(1);
    put(&mut v, "", "keywords", Value::Null);
    put(&mut v, "", "categories", Value::Null);
    assert!(changed(request, &v).is_ok());
    put(&mut v, "/versions/0", "num", json!("999.0.0"));
    assert!(matches!(changed(request, &v), Err(CatalogError::Binding)));
}
