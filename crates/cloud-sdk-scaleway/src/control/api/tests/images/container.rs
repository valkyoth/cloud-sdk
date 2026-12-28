use super::*;
use cr::*;

#[test]
fn namespace_owner_creation_and_visibility_transitions() -> Result<()> {
    let inventory = paris(Target::Containers);
    let public = container_namespace(true);
    let private = container_namespace(false);
    let collection = format!("{CR}/namespaces");
    let list = ListNamespaces::request()?
        .with(ListNamespaces::NAME, "demo")?
        .with(ListNamespaces::PROJECT_ID, PROJECT)?
        .with(ListNamespaces::ORDER_BY, "description_desc")?
        .with(ListNamespaces::PAGE_SIZE, 100)?
        .with(ListNamespaces::PAGE, 1)?;
    one(container(&inventory,Change::Observe).exchange(list,Method::Get,
        &format!("{collection}?page=1&page_size=100&order_by=description_desc&project_id={PROJECT}&name=demo"),
        None,&page("namespaces",&public)));
    let create = CreateNamespace::request("demo")?
        .with(CreateNamespace::IS_PUBLIC, false)?
        .with(CreateNamespace::PROJECT_ID, PROJECT)?
        .with(CreateNamespace::DESCRIPTION, "release")?;
    let _=container(&inventory,Change::CreateNamespace{name:"demo",public:false,quota:SLOT}).exchange(
        create,Method::Post,&collection,
        Some(&format!(r#"{{"name":"demo","description":"release","project_id":"{PROJECT}","is_public":false}}"#)),
        &private);
    let binding = paris(Target::Namespace(id(NS)));
    let path = format!("{collection}/{NS}");
    let result = container(&binding, Change::Observe).exchange(
        GetNamespace::request(NS)?,
        Method::Get,
        &path,
        None,
        &private,
    );
    assert!(!result.data()?.get(Namespace::IS_PUBLIC)?.required()?);
    for (flag, reviewed, reply) in [
        (true, Visibility::Public, &public),
        (false, Visibility::Private, &private),
    ] {
        let update = UpdateNamespace::request(NS)?
            .with(UpdateNamespace::IS_PUBLIC, flag)?
            .with(UpdateNamespace::DESCRIPTION, "stable")?;
        let _ = container(&binding, Change::Visibility(reviewed)).exchange(
            update,
            Method::Patch,
            &path,
            Some(&format!(r#"{{"description":"stable","is_public":{flag}}}"#)),
            reply,
        );
    }
    let _ = container(&binding, Change::Visibility(Visibility::Reset)).exchange(
        UpdateNamespace::request(NS)?.with_null(UpdateNamespace::IS_PUBLIC)?,
        Method::Patch,
        &path,
        Some(r#"{"is_public":null}"#),
        &private,
    );
    let _ = container(&binding, Change::Description).exchange(
        UpdateNamespace::request(NS)?.with_null(UpdateNamespace::DESCRIPTION)?,
        Method::Patch,
        &path,
        Some(r#"{"description":null}"#),
        &private,
    );
    let _ = container(&binding, Change::DeleteTree).exchange(
        DeleteNamespace::request(NS)?,
        Method::Delete,
        &path,
        None,
        &private,
    );
    Ok(())
}

#[test]
fn images_by_namespace_and_inventory_with_all_visibility_modes() -> Result<()> {
    let binding = paris(Target::Namespace(id(NS)));
    let item = container_image("inherit");
    let list = ListImages::request()?
        .with(ListImages::PAGE, 1)?
        .with(ListImages::PAGE_SIZE, 10)?
        .with(ListImages::ORDER_BY, "name_asc")?
        .with(ListImages::NAMESPACE_ID, NS)?
        .with(ListImages::NAME, "app/tools")?
        .with(ListImages::PROJECT_ID, PROJECT)?;
    one(container(&binding,Change::Observe).exchange(list,Method::Get,
        &format!("{CR}/images?page=1&page_size=10&order_by=name_asc&namespace_id={NS}&name=app%2Ftools&project_id={PROJECT}"),
        None,&page("images",&item)));
    let ids = [id(NS), id(NEXT)];
    let inventory = paris(Target::ImageInventory(&ids));
    one(container(&inventory, Change::Observe).exchange(
        ListImages::request()?.with(ListImages::PROJECT_ID, PROJECT)?,
        Method::Get,
        &format!("{CR}/images?project_id={PROJECT}"),
        None,
        &page("images", &item),
    ));
    let binding = paris(image());
    let path = format!("{CR}/images/{IMAGE}");
    let with_srn = item.replacen(
        '{',
        &format!(r#"{{"srn":"srn://registry.scw.eu/regions/fr-par/images/{IMAGE}","#),
        1,
    );
    let reply = container(&binding, Change::Observe).exchange(
        GetImage::request(IMAGE)?,
        Method::Get,
        &path,
        None,
        &with_srn,
    );
    assert!(
        reply
            .data()?
            .get(Image::NAMESPACE_ID)?
            .required()?
            .inspect(|s| s == NS)?
    );
    for (wire, reviewed) in [
        ("public", Visibility::Public),
        ("private", Visibility::Private),
        ("inherit", Visibility::Inherit),
    ] {
        let _ = container(&binding, Change::Visibility(reviewed)).exchange(
            UpdateImage::request(IMAGE, wire)?,
            Method::Patch,
            &path,
            Some(&format!(r#"{{"visibility":"{wire}"}}"#)),
            &container_image(wire),
        );
    }
    let _ = container(&binding, Change::DeleteTree).exchange(
        DeleteImage::request(IMAGE)?,
        Method::Delete,
        &path,
        None,
        &item,
    );
    Ok(())
}

#[test]
fn container_tags_select_by_id_and_preserve_explicit_force() -> Result<()> {
    let item = container_tag();
    let list = ListTags::request(IMAGE)?
        .with(ListTags::PAGE, 1)?
        .with(ListTags::PAGE_SIZE, 1)?
        .with(ListTags::ORDER_BY, "created_at_desc")?
        .with(ListTags::NAME, "latest")?;
    one(container(&paris(image()), Change::Observe).exchange(
        list,
        Method::Get,
        &format!(
            "{CR}/images/{IMAGE}/tags?page=1&page_size=1&order_by=created_at_desc&name=latest"
        ),
        None,
        &page("tags", &item),
    ));
    let binding = paris(tag());
    let path = format!("{CR}/tags/{TAG}");
    let reply = container(&binding, Change::Observe).exchange(
        GetTag::request(TAG)?,
        Method::Get,
        &path,
        None,
        &item,
    );
    assert!(
        reply
            .data()?
            .get(Tag::DIGEST)?
            .required()?
            .inspect(|s| s == DIGEST)?
    );
    for force in [false, true] {
        let _ = container(&binding, Change::DeleteTag { force }).exchange(
            DeleteTag::request(TAG, force)?,
            Method::Delete,
            &format!("{path}?force={force}"),
            None,
            &item,
        );
    }
    Ok(())
}

#[test]
fn organization_filter_is_explicit_and_never_implicit() -> Result<()> {
    let inventory = Binding {
        account: org(),
        ..paris(Target::Containers)
    };
    let cx = Case {
        account: org(),
        ..container(&inventory, Change::Observe)
    };
    one(cx.exchange(
        ListNamespaces::request()?.with(ListNamespaces::ORGANIZATION_ID, ORG)?,
        Method::Get,
        &format!("{CR}/namespaces?organization_id={ORG}"),
        None,
        &page("namespaces", &container_namespace(false)),
    ));
    let create = CreateNamespace::request("demo")?.with(CreateNamespace::ORGANIZATION_ID, ORG)?;
    let cx = Case {
        account: org(),
        ..container(
            &inventory,
            Change::CreateNamespace {
                name: "demo",
                public: false,
                quota: SLOT,
            },
        )
    };
    let _ = cx.exchange(
        create,
        Method::Post,
        &format!("{CR}/namespaces"),
        Some(&format!(r#"{{"name":"demo","organization_id":"{ORG}"}}"#)),
        &container_namespace(false),
    );
    Ok(())
}

#[test]
fn regional_namespace_endpoints_are_data_not_control_origins() -> Result<()> {
    for (region, host) in [
        (Region::FrPar, "rg.fr-par.scw.cloud"),
        (Region::NlAms, "rg.nl-ams.scw.cloud"),
        (Region::PlWaw, "rg.pl-waw.scw.cloud"),
        (Region::ItMil, "rg.it-mil.scw.eu"),
    ] {
        let binding = Binding {
            region,
            ..paris(Target::Namespace(id(NS)))
        };
        let cx = Case {
            locality: Locality::Regional(region),
            ..container(&binding, Change::Observe)
        };
        let name = region.as_str();
        let reply = format!(
            r#"{{"id":"{NS}","name":"demo","organization_id":"{ORG}","project_id":"{PROJECT}","region":"{name}","endpoint":"{host}/demo","is_public":false,"srn":"srn://registry.scw.eu/regions/{name}/namespaces/{NS}"}}"#
        );
        let _ = cx.exchange(
            GetNamespace::request(NS)?,
            Method::Get,
            &format!("/registry/v1/regions/{name}/namespaces/{NS}"),
            None,
            &reply,
        );
    }
    let locality = Locality::Regional(Region::ItMil);
    let binding = milan(Target::Namespace(id(NS)));
    let cx = Case {
        locality,
        ..container(&binding, Change::Observe)
    };
    let request = GetNamespace::request(NS)?;
    let wrong = cx.client::<ar::GetNamespace>(&[]);
    assert_eq!(
        wrong.prepare(&request, cx.intent).err(),
        Some(ContractError::Route)
    );
    physical(&milan(namespace()), Change::Observe).rejects(&request, ContractError::Intent);
    Ok(())
}

#[test]
fn same_name_in_separate_reviewed_namespaces_has_distinct_identity() -> Result<()> {
    let namespaces = [id(NS), id(NEXT)];
    let scope = Binding {
        account: org(),
        ..paris(Target::ImageInventory(&namespaces))
    };
    let cx = Case {
        account: org(),
        ..container(&scope, Change::Observe)
    };
    let item = container_image("inherit");
    let other = item.replace(NS, NEXT).replace(IMAGE, ART);
    let response = cx.exchange(
        ListImages::request()?.with(ListImages::ORGANIZATION_ID, ORG)?,
        Method::Get,
        &format!("{CR}/images?organization_id={ORG}"),
        None,
        &format!(r#"{{"images":[{item},{other}],"total_count":2}}"#),
    );
    assert_eq!(response.page().map(Page::count), Some(2));
    Ok(())
}
