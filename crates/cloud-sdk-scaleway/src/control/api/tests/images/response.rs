use super::*;
use crate::control::execute::Delivery;
use ContractError::*;
use cloud_sdk::transport::{DeliveryClassified, DeliveryPhase};

// The independent success fixtures lock request bytes. Reuse the prepared
// snapshot here to exercise many malformed replies through the real decoder.
fn reject<O: Operation>(
    cx: Case<'_>,
    request: Record<'_, O>,
    reply: &str,
    expected: ContractError,
) {
    let origin = cx.client::<O>(&[]);
    let prepared = ok(origin.prepare(&request, cx.intent));
    ok(prepared.inspect(|method, path, data| {
        let headers: &[RequestHeader<'_>] = if data.is_some() {
            &[
                RequestHeader::accept(MediaType::JSON),
                RequestHeader::content_type(ContentType::JSON),
            ]
        } else {
            &[RequestHeader::accept(MediaType::JSON)]
        };
        let call = ExpectedRequest::new(method, ok(RequestTarget::new(path)))
            .with_body(data.unwrap_or_default())
            .with_headers(ok(RequestHeaders::new(headers)));
        let fixture = ResponseFixture::success(ok(FixtureBody::new(reply.as_bytes())))
            .with_content_type("application/json");
        let exchanges = [MockExchange::new(call, fixture)];
        let client = cx.client::<O>(&exchanges);
        let mut storage = PlanStorage::new();
        let mut plan = ok(prepared.review(decision(O::RISK), &mut storage));
        let mut attempt = ok(plan.authorize(CLOCK()));
        let mut body = [0; 8192];
        let mut headers = [0; 1024];
        let failed = attempt.execute_blocking(&client, &CLOCK, WALL, &mut body, &mut headers);
        let Err(error) = failed else {
            unreachable!("{} accepted invalid response", O::ID)
        };
        assert!(
            matches!(error,CallError::Decode(actual) if actual==expected),
            "{}: {error:?}; expected {expected:?}",
            O::ID
        );
        assert_eq!(error.delivery_phase(), DeliveryPhase::ResponseStarted);
        assert_eq!(attempt.delivery(), Delivery::Checked);
        assert!(client.transport.is_complete());
        assert!(body.iter().chain(&headers).all(|b| *b == 0));
        assert!(matches!(
            attempt.execute_blocking(&client, &CLOCK, WALL, &mut body, &mut headers),
            Err(CallError::Execute(_))
        ));
    }));
}

fn prefix(item: &str, field: &str) -> String {
    item.replacen('{', &format!("{{{field},"), 1)
}

#[test]
fn container_identity_region_account_and_authority_must_agree() -> Result<()> {
    let binding = paris(Target::Namespace(id(NS)));
    let cx = container(&binding, Change::Observe);
    let item = container_namespace(false);
    for (from, to) in [
        (NS, NEXT),
        (ORG, NEXT),
        (PROJECT, NEXT),
        ("fr-par", "nl-ams"),
        ("rg.fr-par.scw.cloud", "rg.fr-par.scw.cloud.invalid"),
        ("cloud/demo", "cloud/other"),
        ("cloud/demo", "cloud/demo?token=rejected"),
    ] {
        reject(
            cx,
            cr::GetNamespace::request(NS)?,
            &item.replace(from, to),
            Scope,
        );
    }
    reject(cx, cr::GetNamespace::request(NS)?, "{}", Value);
    reject(
        cx,
        cr::GetNamespace::request(NS)?,
        &prefix(&item, r#""name":"double""#),
        Duplicate,
    );
    reject(
        cx,
        cr::GetNamespace::request(NS)?,
        &item.replace("demo", "bad/name"),
        Value,
    );
    reject(
        cx,
        cr::GetNamespace::request(NS)?,
        &item.replace("\"size\":12", "\"size\":-1"),
        Value,
    );
    let images = container_image("inherit");
    let binding = paris(image());
    let cx = container(&binding, Change::Observe);
    reject(
        cx,
        cr::GetImage::request(IMAGE)?,
        &images.replace(NS, NEXT),
        Scope,
    );
    reject(
        cx,
        cr::GetImage::request(IMAGE)?,
        &images.replace(IMAGE, NEXT),
        Scope,
    );
    reject(
        cx,
        cr::GetImage::request(IMAGE)?,
        &images.replace("namespace_id", "unbound"),
        Missing,
    );
    reject(
        cx,
        cr::GetImage::request(IMAGE)?,
        &images.replace("two", "one"),
        Duplicate,
    );
    reject(
        cx,
        cr::GetImage::request(IMAGE)?,
        &images.replace("two", "../tag"),
        Value,
    );
    for (region, id) in [("fr-par", NEXT), ("nl-ams", IMAGE)] {
        let srn = format!(r#""srn":"srn://registry.scw.eu/regions/{region}/images/{id}""#);
        reject(
            cx,
            cr::GetImage::request(IMAGE)?,
            &prefix(&images, &srn),
            Scope,
        );
    }
    let binding = paris(tag());
    let cx = container(&binding, Change::Observe);
    let item = container_tag();
    reject(
        cx,
        cr::GetTag::request(TAG)?,
        &item.replace(IMAGE, NEXT),
        Scope,
    );
    reject(
        cx,
        cr::GetTag::request(TAG)?,
        &prefix(&item, &format!(r#""namespace_id":"{NEXT}""#)),
        Scope,
    );
    reject(
        cx,
        cr::GetTag::request(TAG)?,
        &item.replace(DIGEST, "sha256:123"),
        Value,
    );
    Ok(())
}

#[test]
fn pages_check_every_owner_filter_parent_and_total() -> Result<()> {
    let binding = paris(Target::Containers);
    let cx = container(&binding, Change::Observe);
    let list = || cr::ListNamespaces::request()?.with(cr::ListNamespaces::PROJECT_ID, PROJECT);
    let item = container_namespace(false);
    let second = item.replace(NS, NEXT).replace(PROJECT, IMAGE);
    let two = |second: &str| format!(r#"{{"namespaces":[{item},{second}],"total_count":2}}"#);
    reject(cx, list()?, &two(&second), Scope);
    reject(cx, list()?, &two(&item), Duplicate);
    reject(cx, list()?, &two(&item.replace(NS, NEXT)), Duplicate);
    let first = container_image("private");
    let pair = format!(
        r#"{{"images":[{first},{}],"total_count":2}}"#,
        first.replace(IMAGE, NEXT)
    );
    reject(
        container(&paris(Target::Namespace(id(NS))), Change::Observe),
        cr::ListImages::request()?.with(cr::ListImages::NAMESPACE_ID, NS)?,
        &pair,
        Duplicate,
    );
    reject(
        cx,
        list()?.with(cr::ListNamespaces::PAGE_SIZE, 1)?,
        &two(&item.replace(NS, NEXT).replace("demo", "other")),
        Limit,
    );
    reject(
        cx,
        list()?,
        &page("namespaces", &item).replace("count\":1", "count\":0"),
        Value,
    );
    reject(cx, list()?, r#"{"namespaces":[]}"#, Missing);
    reject(
        cx,
        list()?.with(cr::ListNamespaces::NAME, "dem")?,
        &page("namespaces", &item),
        Scope,
    );
    let scope = [id(NEXT)];
    reject(
        container(&paris(Target::ImageInventory(&scope)), Change::Observe),
        cr::ListImages::request()?.with(cr::ListImages::PROJECT_ID, PROJECT)?,
        &page("images", &container_image("public")),
        Scope,
    );
    reject(
        container(&paris(image()), Change::Observe),
        cr::ListTags::request(IMAGE)?,
        &page("tags", &container_tag().replace(IMAGE, NEXT)),
        Scope,
    );
    let binding = milan(Target::PhysicalRegistries);
    let cx = physical(&binding, Change::Observe);
    let list = || ar::ListRegistries::request()?.with(ar::ListRegistries::PROJECT_ID, PROJECT);
    reject(
        cx,
        list()?,
        &page("registries", &registry_item().replace(ORG, NEXT)),
        Scope,
    );
    reject(
        cx,
        list()?.with(ar::ListRegistries::NAME, "absent")?,
        &page("registries", &registry_item()),
        Scope,
    );
    Ok(())
}

#[test]
fn another_registry_namespace_repository_or_artifact_is_not_interchangeable() -> Result<()> {
    let binding = milan(Target::PhysicalRegistry(id(REG)));
    let cx = physical(&binding, Change::Observe);
    let item = registry_item();
    reject(
        cx,
        ar::GetRegistry::request(REG)?,
        &item.replace(REG, NEXT),
        Scope,
    );
    reject(
        cx,
        ar::GetRegistry::request(REG)?,
        &item.replace("it-mil", "fr-par"),
        Scope,
    );
    reject(
        cx,
        ar::GetRegistry::request(REG)?,
        &item.replace("build.example.invalid", "user@other.invalid"),
        Value,
    );
    reject(
        cx,
        ar::GetRegistry::request(REG)?,
        &item.replace(KEY, "key"),
        Value,
    );
    reject(
        cx,
        ar::GetRegistry::request(REG)?,
        &item.replace("18446744073709551615", "18446744073709551616"),
        Value,
    );
    reject(
        cx,
        ar::ListNamespaces::request(REG)?,
        &page("namespaces", &physical_namespace().replace(REG, NEXT)),
        Scope,
    );
    let binding = milan(namespace());
    let cx = physical(&binding, Change::Observe);
    reject(
        cx,
        ar::GetNamespace::request(NS)?,
        &physical_namespace().replace(REG, NEXT),
        Scope,
    );
    reject(
        cx,
        ar::ListRepositories::request(NS)?,
        &page("repositories", &repository_item().replace(NS, NEXT)),
        Scope,
    );
    let mismatch = format!(r#""registry_id":"{NEXT}""#);
    reject(
        physical(&milan(repository()), Change::Observe),
        ar::GetRepository::request(REPO)?,
        &prefix(&repository_item(), &mismatch),
        Scope,
    );
    let binding = milan(artifact());
    let cx = physical(&binding, Change::Observe);
    let item = artifact_item("[]");
    for id in [ART, REPO] {
        reject(
            cx,
            ar::GetArtifact::request(ART)?,
            &item.replace(id, NEXT),
            Scope,
        );
    }
    reject(
        cx,
        ar::GetArtifact::request(ART)?,
        &prefix(&item, &mismatch),
        Scope,
    );
    reject(
        cx,
        ar::GetArtifact::request(ART)?,
        &item.replace("work/lib/v2", "../lib"),
        Value,
    );
    reject(
        cx,
        ar::GetArtifact::request(ART)?,
        &item.replace(DIGEST, "malformed"),
        Value,
    );
    Ok(())
}

#[test]
fn visibility_key_and_tag_results_are_checked_after_dispatch() -> Result<()> {
    let inventory = paris(Target::Containers);
    reject(
        container(
            &inventory,
            Change::CreateNamespace {
                name: "demo",
                public: false,
                quota: SLOT,
            },
        ),
        cr::CreateNamespace::request("demo")?.with(cr::CreateNamespace::PROJECT_ID, PROJECT)?,
        &container_namespace(true),
        Scope,
    );
    reject(
        container(
            &paris(Target::Namespace(id(NS))),
            Change::Visibility(Visibility::Private),
        ),
        cr::UpdateNamespace::request(NS)?.with(cr::UpdateNamespace::IS_PUBLIC, false)?,
        &container_namespace(true),
        Scope,
    );
    reject(
        container(&paris(image()), Change::Visibility(Visibility::Public)),
        cr::UpdateImage::request(IMAGE, "public")?,
        &container_image("inherit"),
        Scope,
    );
    reject(
        physical(
            &milan(Target::PhysicalRegistry(id(REG))),
            Change::SetKey(NEXT),
        ),
        ar::UpdateRegistry::request(REG)?.with(ar::UpdateRegistry::DEFAULT_KMS_KEY_ID, NEXT)?,
        &registry_item(),
        Scope,
    );
    reject(
        physical(
            &milan(Target::PhysicalRegistry(id(REG))),
            Change::Provision {
                name: "dev",
                key: None,
                quota: SLOT,
            },
        ),
        ar::CreateNamespace::request("dev", REG)?,
        &physical_namespace(),
        Scope,
    );
    let binding = milan(artifact());
    let cx = physical(
        &binding,
        Change::CreateTag {
            name: "one",
            quota: SLOT,
        },
    );
    reject(
        cx,
        ar::CreateArtifactTag::request(ART, "one")?,
        &artifact_item(r#"["two"]"#),
        Scope,
    );
    reject(
        cx,
        ar::CreateArtifactTag::request(ART, "one")?,
        &artifact_item("[]").replace("tags", "other"),
        Missing,
    );
    reject(
        physical(&binding, Change::DeleteArtifactTags(&["one", "two"])),
        ar::DeleteArtifactTags::request(ART, &["one", "two"])?,
        &artifact_item(r#"["two"]"#),
        Scope,
    );
    let tags = format!(r#"["last"{}]"#, r#","tag""#.repeat(256));
    reject(
        physical(&binding, Change::Observe),
        ar::GetArtifact::request(ART)?,
        &artifact_item(&tags),
        Limit,
    );
    for (filter, tags) in [("tagged_only", "[]"), ("untagged_only", r#"["one"]"#)] {
        reject(
            physical(&milan(repository()), Change::Observe),
            ar::ListArtifacts::request(REPO)?.with(ar::ListArtifacts::TAGS_FILTER, filter)?,
            &page("artifacts", &artifact_item(tags)),
            Scope,
        );
    }
    Ok(())
}
