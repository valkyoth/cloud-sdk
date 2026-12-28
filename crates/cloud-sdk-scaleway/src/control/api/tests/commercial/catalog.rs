use super::super::super::marketplace::v2::{api::*, console::ListFullImages};
use super::super::super::product_catalog::v2alpha1::public_catalog::ListPublicCatalogProducts as Products;
use super::*;

fn catalog() -> Case<'static> {
    Case {
        account: AccountScope::Unscoped,
        ..Case::default()
    }
}

#[test]
fn public_marketplace_images_versions_and_categories() -> Result<()> {
    let cx = catalog();
    let category = format!(r#"{{"id":"{ID}","name":"Linux"}}"#);
    let image = format!(r#"{{"id":"{ID}","name":"Image","categories":["Linux"]}}"#);
    let version = format!(r#"{{"id":"{OTHER}","name":"One"}}"#);
    let _ = cx.exchange(
        ListCategories::request()?.with(ListCategories::PAGE_SIZE, 2)?,
        Method::Get,
        "/marketplace/v2/categories?page_size=2",
        None,
        &format!(r#"{{"categories":[{category}],"total_count":1}}"#),
    );
    let _ = cx.exchange(
        GetCategory::request(ID)?,
        Method::Get,
        &format!("/marketplace/v2/categories/{ID}"),
        None,
        &category,
    );
    let _ = cx.exchange(
        ListImages::request(false)?.with(ListImages::CATEGORY, "Linux")?,
        Method::Get,
        "/marketplace/v2/images?category=Linux&include_eol=false",
        None,
        &format!(r#"{{"images":[{image}],"total_count":1}}"#),
    );
    let _ = cx.exchange(
        GetImage::request(ID)?,
        Method::Get,
        &format!("/marketplace/v2/images/{ID}"),
        None,
        &image,
    );
    let _ = cx.exchange(
        ListVersions::request(ID)?.with(ListVersions::ORDER_BY, "created_at_desc")?,
        Method::Get,
        &format!("/marketplace/v2/versions?image_id={ID}&order_by=created_at_desc"),
        None,
        &format!(r#"{{"versions":[{version}],"total_count":1}}"#),
    );
    let _ = cx.exchange(
        GetVersion::request(OTHER)?,
        Method::Get,
        &format!("/marketplace/v2/versions/{OTHER}"),
        None,
        &version,
    );
    Ok(())
}

#[test]
fn local_and_console_views_share_filters_without_changing_origin() -> Result<()> {
    let cx = catalog();
    let local = format!(
        r#"{{"id":"{OTHER}","zone":"fr-par-1","arch":"x86_64","type":"instance_sbs","compatible_commercial_types":["DEV1-S"]}}"#
    );
    let list = ListLocalImages::request("fr-par-1")?
        .with(ListLocalImages::ARCH, "x86_64")?
        .with(ListLocalImages::TYPE_, "instance_sbs")?
        .with(ListLocalImages::IMAGE_ID, ID)?;
    let _ = cx.exchange(
        list,
        Method::Get,
        &format!(
            "/marketplace/v2/local-images?zone=fr-par-1&arch=x86_64&type=instance_sbs&image_id={ID}"
        ),
        None,
        &format!(r#"{{"local_images":[{local}],"total_count":1}}"#),
    );
    let _ = cx.exchange(
        GetLocalImage::request(OTHER)?,
        Method::Get,
        &format!("/marketplace/v2/local-images/{OTHER}"),
        None,
        &local,
    );
    let list = ListFullImages::request(false, "fr-par-1")?
        .with(ListFullImages::ARCH, "x86_64")?
        .with(ListFullImages::COMMERCIAL_TYPE, "DEV1-S")?;
    let path = "/marketplace/v2/full-images?arch=x86_64&include_eol=false&zone=fr-par-1&commercial_type=DEV1-S";
    let wrong = local.replace("fr-par-1", "nl-ams-1");
    let other = local.replace("DEV1-S", "DEV1-M");
    cx.rejects_body(&list, path, &format!(r#"{{"images":[{{"id":"{ID}","name":"Image","local_images":[{wrong},{other}]}}],"total_count":1}}"#));
    let _ = cx.exchange(list,Method::Get,path,None,
        &format!(r#"{{"images":[{{"id":"{ID}","name":"Image","local_images":[{local}]}}],"total_count":1}}"#));
    Ok(())
}

#[test]
fn alpha_catalog_filters_product_specific_api_ids() -> Result<()> {
    let input = Products::request()?
        .with(Products::PAGE_SIZE, 2)?
        .with(Products::PRODUCT_TYPES, &["instance", "dedibox"])?
        .with(Products::STATUS, &["general_availability"])?
        .with(Products::API_IDS, &["DEV1-S", "23"])?
        .with(Products::ZONE, "fr-par-1")?;
    let path = "/product-catalog/v2alpha1/public-catalog/products?page_size=2&product_types=instance&product_types=dedibox&status=general_availability&api_ids=DEV1-S&api_ids=23&zone=fr-par-1";
    let common = format!(
        r#""status":"general_availability","locality":{{"zone":"fr-par-1"}},"price":{{"retail_price":{EUR}}}"#
    );
    let instance =
        format!(r#"{{"sku":"A",{common},"properties":{{"instance":{{"offer_id":"DEV1-S"}}}}}}"#);
    let server =
        format!(r#"{{"sku":"B",{common},"properties":{{"dedibox":{{"offer_id":"23"}}}}}}"#);
    let items = format!(r#"{{"products":[{instance},{server}],"total_count":2}}"#);
    for wrong in [
        items.replace("DEV1-S", "DEV1-M"),
        items.replace("fr-par-1", "nl-ams-1"),
        items.replace("general_availability", "retired"),
        items.replace("instance", "elastic_metal"),
        items.replace("120", "-120"),
    ] {
        catalog().rejects_body(&input, path, &wrong);
    }
    let result = catalog().exchange(input, Method::Get, path, None, &items);
    assert_eq!(result.page().map(Page::count), Some(2));
    Ok(())
}

#[test]
fn catalog_rejects_wrong_scope_conflicting_selection_and_spliced_ids() -> Result<()> {
    Case::default().rejects(&GetImage::request(ID)?, ContractError::Scope);
    let cx = catalog();
    cx.rejects(
        &ListLocalImages::request("fr-par-1")?,
        ContractError::Missing,
    );
    cx.rejects(
        &ListLocalImages::request("fr-par-1")?
            .with(ListLocalImages::IMAGE_ID, ID)?
            .with(ListLocalImages::IMAGE_LABEL, "linux")?,
        ContractError::Combination,
    );
    cx.rejects(
        &ListFullImages::request(true, "fr-par")?,
        ContractError::Value,
    );
    cx.rejects(
        &Products::request()?
            .with(Products::ZONE, "nl-ams-1")?
            .with(Products::GLOBAL, true)?,
        ContractError::Combination,
    );
    cx.rejects(
        &Products::request()?.with(Products::REGION, "unknown")?,
        ContractError::Value,
    );
    cx.rejects_body(
        &GetImage::request(ID)?,
        &format!("/marketplace/v2/images/{ID}"),
        &format!(r#"{{"id":"{OTHER}","name":"wrong"}}"#),
    );
    Ok(())
}
