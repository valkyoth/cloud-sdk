use super::*;
use crate::cloud::shared::{CloudLabels, CloudText};

#[test]
fn all_management_routes_are_bound_to_console() -> Result<(), CloudRequestError> {
    use InferenceEndpoint as E;
    let id = CloudResourceId::new(73).ok_or(CloudRequestError::InvalidType)?;
    assert_eq!(E::BASE.as_str(), "https://api.hetzner.com/v1");
    for (endpoint, method, path) in [
        (E::ListModels, Method::Get, "/inference_models"),
        (E::GetModel(id), Method::Get, "/inference_models/73"),
        (E::ListTokenTypes, Method::Get, "/inference_token_types"),
        (
            E::GetTokenType(id),
            Method::Get,
            "/inference_token_types/73",
        ),
        (E::ListTokens, Method::Get, "/inference_tokens"),
        (E::CreateToken, Method::Post, "/inference_tokens"),
        (E::GetToken(id), Method::Get, "/inference_tokens/73"),
        (E::UpdateToken(id), Method::Put, "/inference_tokens/73"),
        (E::DeleteToken(id), Method::Delete, "/inference_tokens/73"),
        (
            E::ListTokenModels(id),
            Method::Get,
            "/inference_tokens/73/models",
        ),
    ] {
        let mut out = [0; 64];
        assert_eq!(endpoint.method(), method);
        let size = endpoint.write_path(&mut out)?;
        assert_eq!(out.get(..size), Some(path.as_bytes()));
        let mut short = [42; 4];
        assert!(endpoint.write_path(&mut short).is_err());
        assert_eq!(short, [42; 4]);
    }
    Ok(())
}

#[test]
fn creation_and_partial_updates_preserve_omission()
-> Result<(), alloc::boxed::Box<dyn core::error::Error>> {
    let mut out = [0; 192];
    let create = CreateToken {
        name: TokenName::new("prod-chatbot")?,
        token_type: CloudText::new("usgb")?,
        labels: None,
        cost_cap: None,
    };
    let n = create.write_json(&mut out)?;
    assert_eq!(
        out.get(..n),
        Some(br#"{"inference_token_type":"usgb","name":"prod-chatbot"}"#.as_slice())
    );
    let update = UpdateToken {
        name: None,
        labels: Some(CloudLabels::new(&[])?),
        cost_cap: Some(CostCap::new("20000.00")?),
    };
    let n = update.write_json(&mut out)?;
    assert_eq!(
        out.get(..n),
        Some(br#"{"labels":{},"cost_cap":{"net":"20000.00"}}"#.as_slice())
    );
    Ok(())
}

#[test]
fn rejects_noncanonical_names_and_caps() {
    for name in [
        "",
        "42",
        "UPPER",
        "a/b",
        "hetzner.de-test",
        "hetzner.com",
        "hetzner.cloud",
    ] {
        assert!(TokenName::new(name).is_err());
    }
    for cap in [
        "0.99", "01.00", "+1.00", "1.0", "1e2", "20000.01", "20001.00", "9.999",
    ] {
        assert!(CostCap::new(cap).is_err());
    }
    assert!(CostCap::new("1.00").is_ok());
}

#[test]
fn list_filters_are_encoded_and_operation_bound()
-> Result<(), alloc::boxed::Box<dyn core::error::Error>> {
    use crate::query::SourceQueryText;
    let query = InferenceListQuery {
        name: Some(SourceQueryText::new("x&y")?),
        sort: &["created:desc", "name"],
        ..Default::default()
    };
    let mut out = [0; 96];
    let n = query.write_query(InferenceEndpoint::ListTokens, &mut out)?;
    assert_eq!(
        out.get(..n),
        Some(b"name=x%26y&sort=created%3Adesc&sort=name".as_slice())
    );
    assert!(
        query
            .write_query(InferenceEndpoint::ListModels, &mut out)
            .is_err()
    );
    assert!(
        query
            .write_query(InferenceEndpoint::CreateToken, &mut out)
            .is_err()
    );
    let invalid = InferenceListQuery {
        sort: &["created:down"],
        ..Default::default()
    };
    assert!(
        invalid
            .write_query(InferenceEndpoint::ListTokens, &mut out)
            .is_err()
    );
    Ok(())
}
