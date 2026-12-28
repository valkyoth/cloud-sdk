use super::*;
use ar::*;

#[test]
fn registries_preserve_owner_optional_key_and_unknown_status() -> Result<()> {
    let inventory = milan(Target::PhysicalRegistries);
    let list = ListRegistries::request()?
        .with(ListRegistries::PAGE, 1)?
        .with(ListRegistries::PAGE_SIZE, 5)?
        .with(ListRegistries::ORDER_BY, "name_asc")?
        .with(ListRegistries::NAME, "uil")?
        .with(ListRegistries::PROJECT_ID, PROJECT)?;
    let collection = format!("{AR}/registries");
    let item = registry_item();
    one(physical(&inventory, Change::Observe).exchange(
        list,
        Method::Get,
        &format!("{collection}?page=1&page_size=5&order_by=name_asc&name=uil&project_id={PROJECT}"),
        None,
        &page("registries", &item),
    ));
    let by_org = Binding {
        account: org(),
        ..inventory
    };
    let cx = Case {
        account: org(),
        ..physical(&by_org, Change::Observe)
    };
    one(cx.exchange(
        ListRegistries::request()?.with(ListRegistries::ORGANIZATION_ID, ORG)?,
        Method::Get,
        &format!("{collection}?organization_id={ORG}"),
        None,
        &page("registries", &item),
    ));
    let create = CreateRegistry::request("build", PROJECT)?
        .with(CreateRegistry::DEFAULT_KMS_KEY_ID, KEY)?
        .with(CreateRegistry::DESCRIPTION, "CI")?;
    let _=physical(&inventory,Change::Provision{name:"build",key:Some(KEY),quota:SLOT}).exchange(create,
        Method::Post,&collection,Some(&format!(r#"{{"name":"build","description":"CI","project_id":"{PROJECT}","default_kms_key_id":"{KEY}"}}"#)),&item);
    let binding = milan(Target::PhysicalRegistry(id(REG)));
    let path = format!("{collection}/{REG}");
    let result = physical(&binding, Change::Observe).exchange(
        GetRegistry::request(REG)?,
        Method::Get,
        &path,
        None,
        &item,
    );
    assert_eq!(result.data()?.get(Registry::SIZE)?.required()?, u64::MAX);
    assert!(
        result
            .data()?
            .get(Registry::STATUS)?
            .required()?
            .inspect(|s| s == "future_status")?
    );
    let update = UpdateRegistry::request(REG)?
        .with(UpdateRegistry::DEFAULT_KMS_KEY_ID, KEY)?
        .with(UpdateRegistry::DESCRIPTION, "")?;
    let _ = physical(&binding, Change::SetKey(KEY)).exchange(
        update,
        Method::Patch,
        &path,
        Some(&format!(
            r#"{{"description":"","default_kms_key_id":"{KEY}"}}"#
        )),
        &item,
    );
    let _ = physical(&binding, Change::Description).exchange(
        UpdateRegistry::request(REG)?.with(UpdateRegistry::DESCRIPTION, "new")?,
        Method::Patch,
        &path,
        Some(r#"{"description":"new"}"#),
        &item,
    );
    let _ = physical(&binding, Change::DeleteTree).exchange(
        DeleteRegistry::request(REG)?,
        Method::Delete,
        &path,
        None,
        &item,
    );
    Ok(())
}

#[test]
fn physical_namespaces_belong_to_one_registry() -> Result<()> {
    let registry = milan(Target::PhysicalRegistry(id(REG)));
    let list = ListNamespaces::request(REG)?
        .with(ListNamespaces::PAGE, 1)?
        .with(ListNamespaces::PAGE_SIZE, 20)?
        .with(ListNamespaces::ORDER_BY, "created_at_asc")?
        .with(ListNamespaces::NAME, "wor")?;
    let collection = format!("{AR}/namespaces");
    let item = physical_namespace();
    one(physical(&registry, Change::Observe).exchange(
        list,
        Method::Get,
        &format!(
            "{collection}?page=1&page_size=20&order_by=created_at_asc&name=wor&registry_id={REG}"
        ),
        None,
        &page("namespaces", &item),
    ));
    let create = CreateNamespace::request("work", REG)?
        .with(CreateNamespace::DESCRIPTION, "dev")?
        .with(CreateNamespace::KMS_KEY_ID, KEY)?;
    let _ = physical(
        &registry,
        Change::Provision {
            name: "work",
            key: Some(KEY),
            quota: SLOT,
        },
    )
    .exchange(
        create,
        Method::Post,
        &collection,
        Some(&format!(
            r#"{{"name":"work","description":"dev","kms_key_id":"{KEY}","registry_id":"{REG}"}}"#
        )),
        &item,
    );
    let unset = item.replace(&format!(r#""{KEY}""#), "null");
    let _ = physical(
        &registry,
        Change::Provision {
            name: "work",
            key: None,
            quota: SLOT,
        },
    )
    .exchange(
        CreateNamespace::request("work", REG)?,
        Method::Post,
        &collection,
        Some(&format!(r#"{{"name":"work","registry_id":"{REG}"}}"#)),
        &unset,
    );
    let binding = milan(namespace());
    let path = format!("{collection}/{NS}");
    let result = physical(&binding, Change::Observe).exchange(
        GetNamespace::request(NS)?,
        Method::Get,
        &path,
        None,
        &unset,
    );
    assert!(matches!(
        result.data()?.get(Namespace::KMS_KEY_ID)?,
        Presence::Null
    ));
    let _ = physical(&binding, Change::SetKey("")).exchange(
        UpdateNamespace::request(NS)?.with(UpdateNamespace::KMS_KEY_ID, "")?,
        Method::Patch,
        &path,
        Some(r#"{"kms_key_id":""}"#),
        &item.replace(KEY, ""),
    );
    let _ = physical(&binding, Change::Description).exchange(
        UpdateNamespace::request(NS)?.with(UpdateNamespace::DESCRIPTION, "")?,
        Method::Patch,
        &path,
        Some(r#"{"description":""}"#),
        &item,
    );
    let _ = physical(&binding, Change::DeleteTree).exchange(
        DeleteNamespace::request(NS)?,
        Method::Delete,
        &path,
        None,
        &item,
    );
    Ok(())
}

#[test]
fn repositories_require_the_selected_namespace() -> Result<()> {
    let list = ListRepositories::request(NS)?
        .with(ListRepositories::PAGE, 1)?
        .with(ListRepositories::PAGE_SIZE, 10)?
        .with(ListRepositories::ORDER_BY, "name_desc")?
        .with(ListRepositories::NAME, "ib")?;
    let item = repository_item();
    one(physical(&milan(namespace()), Change::Observe).exchange(
        list,
        Method::Get,
        &format!(
            "{AR}/repositories?page=1&page_size=10&order_by=name_desc&namespace_id={NS}&name=ib"
        ),
        None,
        &page("repositories", &item),
    ));
    let binding = milan(repository());
    let path = format!("{AR}/repositories/{REPO}");
    let result = physical(&binding, Change::Observe).exchange(
        GetRepository::request(REPO)?,
        Method::Get,
        &path,
        None,
        &item,
    );
    assert!(
        result
            .data()?
            .get(Repository::NAMESPACE_ID)?
            .required()?
            .inspect(|s| s == NS)?
    );
    let _ = physical(&binding, Change::DeleteTree).exchange(
        DeleteRepository::request(REPO)?,
        Method::Delete,
        &path,
        None,
        &item,
    );
    Ok(())
}

#[test]
fn artifacts_preserve_tag_names_repeated_keys_and_bodyless_deletions() -> Result<()> {
    let parent = milan(repository());
    let item = artifact_item(r#"["rc1","latest"]"#);
    let list = ListArtifacts::request(REPO)?
        .with(ListArtifacts::PAGE, 1)?
        .with(ListArtifacts::PAGE_SIZE, 10)?
        .with(ListArtifacts::ORDER_BY, "created_at_desc")?
        .with(ListArtifacts::TAGS_FILTER, "tagged_only")?;
    let collection = format!("{AR}/artifacts");
    one(physical(&parent,Change::Observe).exchange(list,Method::Get,
        &format!("{collection}?page=1&page_size=10&order_by=created_at_desc&repository_id={REPO}&tags_filter=tagged_only"),
        None,&page("artifacts",&item)));
    let no_tags = artifact_item("[]");
    one(physical(&parent, Change::Observe).exchange(
        ListArtifacts::request(REPO)?.with(ListArtifacts::TAGS_FILTER, "untagged_only")?,
        Method::Get,
        &format!("{collection}?repository_id={REPO}&tags_filter=untagged_only"),
        None,
        &page("artifacts", &no_tags),
    ));
    let binding = milan(artifact());
    let path = format!("{collection}/{ART}");
    let result = physical(&binding, Change::Observe).exchange(
        GetArtifact::request(ART)?,
        Method::Get,
        &path,
        None,
        &item,
    );
    assert!(
        result
            .data()?
            .get(Artifact::DIGEST)?
            .required()?
            .inspect(|s| s == DIGEST)?
    );
    let _ = physical(
        &binding,
        Change::CreateTag {
            name: "latest",
            quota: Quota {
                used: 1,
                maximum: 2,
            },
        },
    )
    .exchange(
        CreateArtifactTag::request(ART, "latest")?,
        Method::Post,
        &format!("{path}/tags"),
        Some(r#"{"name":"latest"}"#),
        &item,
    );
    let _ = physical(&binding, Change::DeleteArtifactTags(&["rc1", "latest"])).exchange(
        DeleteArtifactTags::request(ART, &["rc1", "latest"])?,
        Method::Delete,
        &format!("{path}/tags?names=rc1&names=latest"),
        None,
        &no_tags,
    );
    let result = physical(&parent, Change::DeleteArtifacts(&[ART, NEXT])).exchange(
        DeleteArtifacts::request(&[ART, NEXT])?,
        Method::Delete,
        &format!("{collection}?artifact_ids={ART}&artifact_ids={NEXT}"),
        None,
        "",
    );
    assert!(result.data().is_err());
    Ok(())
}

#[test]
fn only_milan_is_admitted_for_every_experimental_marker() {
    fn milan_only<O: Operation>() {
        assert!(O::EXPERIMENTAL);
        assert!(O::route(Locality::Regional(Region::ItMil)).is_ok());
        for region in [Region::FrPar, Region::NlAms, Region::PlWaw] {
            assert!(O::route(Locality::Regional(region)).is_err(), "{}", O::ID);
        }
        assert!(O::route(Locality::Global).is_err());
    }
    milan_only::<ListRegistries>();
    milan_only::<CreateRegistry>();
    milan_only::<GetRegistry>();
    milan_only::<UpdateRegistry>();
    milan_only::<DeleteRegistry>();
    milan_only::<ListNamespaces>();
    milan_only::<CreateNamespace>();
    milan_only::<GetNamespace>();
    milan_only::<UpdateNamespace>();
    milan_only::<DeleteNamespace>();
    milan_only::<ListRepositories>();
    milan_only::<GetRepository>();
    milan_only::<DeleteRepository>();
    milan_only::<ListArtifacts>();
    milan_only::<GetArtifact>();
    milan_only::<DeleteArtifacts>();
    milan_only::<CreateArtifactTag>();
    milan_only::<DeleteArtifactTags>();
}
