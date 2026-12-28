use super::*;
use crate::identity::{Region, Zone};

const PLACES: [&str; 4] = ["global", "region", "zone", "datacenter"];

pub(super) fn request(s: Subject<'_>, action: &str) -> Result<()> {
    if s.account() != AccountScope::Unscoped {
        return Err(ContractError::Scope);
    }
    if let Some(zone) = s.get("zone") {
        Zone::parse(zone.text()?).map_err(|_| ContractError::Value)?;
    }
    if let Some(region) = s.get("region") {
        Region::parse(region.text()?).map_err(|_| ContractError::Value)?;
    }
    match action {
        "ListLocalImages" => require_selector(s, &["image_id", "version_id", "image_label"]),
        _ => Ok(()),
    }
}

fn includes(item: &Value, list: &str, expected: &Part<'_>) -> Result<bool> {
    Ok(item
        .required(list)?
        .array()?
        .iter()
        .any(|v| echo(v, expected).is_ok()))
}

fn local(s: Subject<'_>, item: &Value) -> Result<bool> {
    item.required("id")?;
    let zone = item.required("zone")?;
    zone.with_text(|v| Zone::parse(v).map_err(|_| ContractError::Value))??;
    let arch = required_text(item, "arch")?;
    let kind = required_text(item, "type")?;
    for (name, value) in [("zone", zone), ("arch", arch), ("type", kind)] {
        if let Some(expected) = s.query(name)
            && echo(value, expected).is_err()
        {
            return Ok(false);
        }
    }
    if let Some(expected) = s.query("commercial_type") {
        return includes(item, "compatible_commercial_types", expected);
    }
    Ok(true)
}

fn image(s: Subject<'_>, item: &Value, console: bool) -> Result<()> {
    if let Some(category) = s.query("category")
        && !includes(item, "categories", category)?
    {
        return Err(ContractError::Scope);
    }
    if console {
        let mut matched = false;
        for child in item.required("local_images")?.array()? {
            matched |= local(s, child)?;
        }
        if !matched {
            return Err(ContractError::Scope);
        }
    }
    Ok(())
}

pub(super) fn response(s: Subject<'_>, action: &str, data: &Value) -> Result<()> {
    let (list, target) = match action {
        "GetCategory" | "ListCategories" => ("categories", "category_id"),
        "GetImage" | "ListImages" | "ListFullImages" => ("images", "image_id"),
        "GetLocalImage" | "ListLocalImages" => ("local_images", "local_image_id"),
        "GetVersion" | "ListVersions" => ("versions", "version_id"),
        "ListPublicCatalogProducts" => {
            for product in data.required("products")?.array()? {
                check_product(s, product)?;
            }
            return Ok(());
        }
        _ => return Err(ContractError::Route),
    };
    let items = if action.starts_with("List") {
        data.required(list)?.array()?
    } else {
        core::slice::from_ref(data)
    };
    for item in items {
        let id = item.required("id")?;
        if let Some(expected) = s.path(target) {
            echo(id, expected)?;
        }
        if list == "local_images" {
            if !local(s, item)? {
                return Err(ContractError::Scope);
            }
        } else {
            required_text(item, "name")?;
            if list == "images" {
                image(s, item, action == "ListFullImages")?;
            }
        }
    }
    Ok(())
}

// API IDs are product-specific. They are neither SKUs nor arbitrary object IDs.
fn matches_api_id(properties: &Value, ids: &[Part<'_>]) -> Result<bool> {
    for (product, field) in [
        ("dedibox", "offer_id"),
        ("elastic_metal", "offer_id"),
        ("apple_silicon", "server_type"),
        ("instance", "offer_id"),
        ("load_balancer", "offer_id"),
    ] {
        let Some(mut item) = properties.get(product)? else {
            continue;
        };
        if item.kind() == Kind::Null {
            continue;
        }
        if product == "load_balancer" {
            item = item.required("node")?;
        }
        let value = item.required(field)?;
        if product == "dedibox" {
            let number = validation::signed(value)?;
            return Ok(ids.iter().any(|id| {
                id.text()
                    .is_ok_and(|v| crate::wire::scalar::parse_i64(v) == Ok(number))
            }));
        }
        return Ok(ids.iter().any(|id| echo(value, id).is_ok()));
    }
    Ok(false)
}

fn check_product(s: Subject<'_>, item: &Value) -> Result<()> {
    required_text(item, "sku")?;
    required_text(item, "status")?;
    selected(s, "status", item, "status")?;
    let place = item.required("locality")?;
    let mut present = false;
    for key in PLACES {
        selected(s, key, place, key)?;
        if let Some(value) = place.get(key)?
            && value.kind() != Kind::Null
        {
            present = true;
            match key {
                "global" => {
                    value.boolean()?;
                }
                "zone" => {
                    value.with_text(|v| Zone::parse(v).map_err(|_| ContractError::Value))??;
                }
                "region" => {
                    value.with_text(|v| Region::parse(v).map_err(|_| ContractError::Value))??;
                }
                _ => value.with_text(valid_text)??,
            }
        }
    }
    if !present {
        return Err(ContractError::Missing);
    }
    let amount = item.required("price")?.required("retail_price")?;
    if validation::signed(amount.required("units")?)? < 0 || amount.required("nanos")?.signed()? < 0
    {
        return Err(ContractError::Value);
    }
    if let Some(Part::Array(types)) = s.query("product_types") {
        let properties = item.required("properties")?;
        if !types.iter().any(|kind| {
            kind.text().is_ok_and(|name| {
                properties
                    .get(name)
                    .is_ok_and(|v| v.is_some_and(|p| p.kind() == Kind::Object))
            })
        }) {
            return Err(ContractError::Scope);
        }
    }
    if let Some(Part::Array(ids)) = s.query("api_ids")
        && !matches_api_id(item.required("properties")?, ids)?
    {
        return Err(ContractError::Scope);
    }
    Ok(())
}
