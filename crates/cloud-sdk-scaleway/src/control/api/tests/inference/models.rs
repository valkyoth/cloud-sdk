use super::*;

const URL: &str = "https://weights-demo.s3.fr-par.scw.cloud/lab/model/";
const SYNTHETIC: &str = "synthetic-only";
const BODY: &str =
    r#"{"url":"https://weights-demo.s3.fr-par.scw.cloud/lab/model/","secret":"synthetic-only"}"#;

fn source<'a>(url: &'a str, secret: Option<&'a str>) -> SourceReview<'a> {
    SourceReview {
        project: ok(ProjectId::new(PROJECT)),
        url,
        secret,
        maximum_bytes: 1_099_511_627_776,
    }
}

fn input<'a>(url: &'a str, secret: Option<&'a str>) -> Result<Record<'a, ModelSource>> {
    let source = ModelSource::object()?.with(ModelSource::URL, url)?;
    if let Some(value) = secret {
        return source.with(ModelSource::SECRET, value);
    }
    Ok(source)
}

fn report() -> String {
    format!(r#"{{"nodes":{SUPPORT},"size_bytes":1099511627776}}"#)
}

#[test]
fn scoped_inventory_license_and_cleanup() -> Result<()> {
    let list = ListModels::request()?
        .with(ListModels::PROJECT_ID, PROJECT)?
        .with(ListModels::PAGE, 1)?
        .with(ListModels::PAGE_SIZE, 8)?
        .with(ListModels::TAGS, &["demo", "tier 2"])?
        .with(ListModels::NAME, "lab/test-1")?
        .with(ListModels::ORDER_BY, "display_rank_asc")?;
    let result = read().exchange(list, Method::Get,
        &format!("{BASE}/models?order_by=display_rank_asc&page=1&page_size=8&project_id={PROJECT}&name=lab%2Ftest-1&tags=demo&tags=tier%202"),
        None, &page("models", &model()));
    assert_eq!(result.page().and_then(Page::total), Some(1));
    let observed = get_model(&model())?;
    assert_eq!(
        observed.data()?.get(inf::Model::SIZE_BYTES)?.required()?,
        1_099_511_627_776
    );
    let license = terms(&observed)?;
    assert!(
        license
            .data()?
            .get(inf::Eula::CONTENT)?
            .required()?
            .inspect(|s| s.ends_with("Revision 1"))?
    );
    let deleted = approved(&Review::DeleteUnusedModel(&observed)).exchange(
        DeleteModel::request(MODEL)?,
        Method::Delete,
        &format!("{BASE}/models/{MODEL}"),
        None,
        "",
    );
    assert!(deleted.data().is_err());
    Ok(())
}

#[test]
fn verify_then_import_one_reviewed_source() -> Result<()> {
    let data = input(URL, Some(SYNTHETIC))?;
    let source = source(URL, Some(SYNTHETIC));
    let request = VerifyModel::request(&data)?;
    assert_eq!(format!("{request:?}"), "Record([redacted])");
    let verified = approved(&Review::Verify(source)).exchange(
        request,
        Method::Post,
        &format!("{BASE}/verify-model"),
        Some(&format!(r#"{{"source":{BODY}}}"#)),
        &report(),
    );
    let review = Review::Import {
        source,
        name: "lab/test-1",
        verified: &verified,
    };
    let cx = approved(&review);
    let request = CreateModel::request("lab/test-1", PROJECT, &data)?;
    cx.rejects(
        &CreateModel::request("substitute", PROJECT, &data)?,
        ContractError::Scope,
    );
    malformed(cx, &request, &model().replace("1099511627776", "1234"));
    let result = cx.exchange(
        request,
        Method::Post,
        &format!("{BASE}/models"),
        Some(&format!(
            r#"{{"name":"lab/test-1","project_id":"{PROJECT}","source":{BODY}}}"#
        )),
        &model().replace("ready", "downloading"),
    );
    assert!(
        result
            .data()?
            .get(inf::Model::STATUS)?
            .required()?
            .inspect(|v| v == "downloading")?
    );
    Ok(())
}

#[test]
fn storage_references_are_data_not_dispatch_destinations() -> Result<()> {
    for url in [
        "s3://weights-demo/lab/model/",
        "https://s3.fr-par.scw.cloud/weights-demo/lab/model/",
        "https://huggingface.co/example/model",
    ] {
        let data = input(url, None)?;
        let result = approved(&Review::Verify(source(url, None))).exchange(
            VerifyModel::request(&data)?,
            Method::Post,
            &format!("{BASE}/verify-model"),
            Some(&format!(r#"{{"source":{{"url":"{url}"}}}}"#)),
            &report(),
        );
        assert_eq!(
            result
                .data()?
                .get(inf::VerifyModelResponse::SIZE_BYTES)?
                .required()?,
            1_099_511_627_776
        );
    }
    for url in [
        "s3://weights-demo",
        "s3://weights-demo/",
        "s3://weights-demo/a//b",
        "s3://weights-demo/a/../b",
        "s3://weights-demo/a/%2E%2E/b",
        "https://user@weights-demo.s3.fr-par.scw.cloud/model",
        "https://s3.fr-par.scw.cloud/weights-demo/",
        "https://weights-demo.s3.fr-par.scw.cloud.example.invalid/model",
        "https://weights-demo.s3.fr-par.scw.cloud/key?token=redacted",
        "https://huggingface.co/example/model#fragment",
        "https://example.invalid/model",
        "http://example.invalid/model",
    ] {
        let data = input(url, None)?;
        let request = VerifyModel::request(&data)?;
        let review = Review::Verify(source(url, None));
        let cx = approved(&review);
        let client = cx.client::<VerifyModel>(&[]);
        assert!(client.prepare(&request, cx.intent).is_err());
    }
    Ok(())
}

#[test]
fn approval_replacement_secret_binding_and_model_size_limits() -> Result<()> {
    let source = source(URL, Some(SYNTHETIC));
    let choice = Review::Verify(source);
    let data = input(URL, Some(SYNTHETIC))?;
    let request = VerifyModel::request(&data)?;
    let cx = approved(&choice);
    read().rejects(&request, ContractError::Intent);
    Case {
        intent: cx.intent.accept_contract(),
        ..read()
    }
    .rejects(&request, ContractError::Intent);
    Case {
        intent: Intent::default().inference(&choice),
        ..read()
    }
    .rejects(&request, ContractError::Intent);
    let other = String::from(SYNTHETIC);
    let changed = input(URL, Some(&other))?;
    cx.rejects(&VerifyModel::request(&changed)?, ContractError::Intent);
    cx.rejects(
        &VerifyModel::request(&input(URL, None)?)?,
        ContractError::Intent,
    );
    cx.rejects(
        &VerifyModel::request(&input("s3://weights-demo/other", None)?)?,
        ContractError::Scope,
    );
    approved(&Review::Verify(SourceReview {
        project: ok(ProjectId::new(OTHER)),
        ..source
    }))
    .rejects(&request, ContractError::Scope);
    let null = input(URL, None)?.with_null(ModelSource::SECRET)?;
    cx.rejects(&VerifyModel::request(&null)?, ContractError::Value);
    let missing = ModelSource::object()?;
    cx.rejects(&VerifyModel::request(&missing)?, ContractError::Missing);
    let small = Review::Verify(SourceReview {
        maximum_bytes: 4096,
        ..source
    });
    malformed(approved(&small), &request, &report());
    malformed(cx, &request, &report().replace("1099511627776", "0"));
    malformed(cx, &request, &report().replace("4096", "0"));
    malformed(cx, &request, &report().replace("16,", "8,"));
    let unavailable = cx.exchange(
        request,
        Method::Post,
        &format!("{BASE}/verify-model"),
        Some(&format!(r#"{{"source":{BODY}}}"#)),
        &report().replace("true", "false"),
    );
    approved(&Review::Import {
        source,
        name: "lab/test-1",
        verified: &unavailable,
    })
    .rejects(
        &CreateModel::request("lab/test-1", PROJECT, &data)?,
        ContractError::Combination,
    );
    Ok(())
}

#[test]
fn no_cross_scope_or_malformed_model_observations() -> Result<()> {
    for broken in [
        model().replace(PROJECT, OTHER),
        model().replace(MODEL, OTHER),
        model().replace("fr-par", "nl-ams"),
        model().replace(&format!("/models/{MODEL}"), &format!("/models/{OTHER}")),
        model().replace("ready", "future_state"),
        model().replace("1099511627776", "-1"),
        model().replace(r#""has_eula":true,"#, ""),
        model().replace(r#""has_eula":true"#, r#""has_eula":true,"has_eula":false"#),
        model().replace("8192", "0"),
    ] {
        malformed(read(), &GetModel::request(MODEL)?, &broken);
    }
    let pending = get_model(&model().replace("ready", "preparing"))?;
    approved(&Review::DeleteUnusedModel(&pending))
        .rejects(&DeleteModel::request(MODEL)?, ContractError::Intent);
    let observed = get_model(&model())?;
    approved(&Review::DeleteUnusedModel(&observed))
        .rejects(&DeleteModel::request(OTHER)?, ContractError::Scope);
    approved(&Review::ReadTerms(&observed))
        .rejects(&GetModelEula::request(OTHER)?, ContractError::Scope);
    malformed(
        approved(&Review::ReadTerms(&observed)),
        &GetModelEula::request(MODEL)?,
        r#"{"content":"\n\t"}"#,
    );
    let unlicensed = get_model(&model().replace(r#""has_eula":true"#, r#""has_eula":false"#))?;
    approved(&Review::ReadTerms(&unlicensed))
        .rejects(&GetModelEula::request(MODEL)?, ContractError::Intent);
    Ok(())
}

#[test]
fn cancelled_import_clears_storage_and_requires_reconciliation() -> Result<()> {
    use crate::control::execute::{Delivery, Resolution};

    let data = input(URL, Some(SYNTHETIC))?;
    let source = source(URL, Some(SYNTHETIC));
    let verified = approved(&Review::Verify(source)).exchange(
        VerifyModel::request(&data)?,
        Method::Post,
        &format!("{BASE}/verify-model"),
        Some(&format!(r#"{{"source":{BODY}}}"#)),
        &report(),
    );
    let approval = Review::Import {
        source,
        name: "lab/test-1",
        verified: &verified,
    };
    let cx = approved(&approval);
    let request = CreateModel::request("lab/test-1", PROJECT, &data)?;
    for local in [true, false] {
        let client = cx.client::<CreateModel>(&[]);
        let prepared = client.prepare(&request, cx.intent)?;
        let mut storage = PlanStorage::new();
        assert!(
            prepared
                .review(decision(Risk::Mutation), &mut storage)
                .is_err()
        );
        let mut plan = ok(prepared.review(decision(CreateModel::RISK), &mut storage));
        let mut bytes = [1; 1024];
        let mut headers = [1; 512];
        {
            let mut dispatch = ok(plan.authorize(CLOCK()));
            if local {
                drop(dispatch.execute_local_async(&client, &CLOCK, WALL, &mut bytes, &mut headers));
            } else {
                drop(dispatch.execute_async(&client, &CLOCK, WALL, &mut bytes, &mut headers));
            }
            assert!(bytes.iter().chain(&headers).all(|b| *b == 0));
            assert_eq!(
                dispatch.delivery(),
                Delivery::Failed(DeliveryPhase::PossiblySent)
            );
            ok(dispatch.reconcile(Resolution::Partial));
            assert_eq!(
                dispatch.delivery(),
                Delivery::Reconciled(Resolution::Partial)
            );
        }
        assert!(plan.authorize(CLOCK()).is_err());
        assert!(client.transport.is_complete());
    }
    Ok(())
}
