use super::*;
use r::{DataSource as D, Exporter as E};

mod destinations;

fn source(s: Subject<'_>, view: &View<'_, D>, key: Option<&str>) -> Result<()> {
    sources::verified(s, view, key)?;
    observed(view.get(D::ORIGIN)?, "scaleway")?;
    consent(
        view.get(D::TYPE_)?
            .required()?
            .inspect(|x| matches!(x, "metrics" | "logs"))?,
    )
}

fn existing(s: Subject<'_>, view: &View<'_, D>, old: &View<'_, E>) -> Result<()> {
    observed(old.get(E::REGION)?, region(s)?.as_str())?;
    observed(old.get(E::ID)?, required(s, "exporter_id")?)?;
    view.get(D::ID)?
        .required()?
        .inspect(|x| observed(old.get(E::DATASOURCE_ID)?, x))??;
    Ok(())
}

fn products(approved: Products<'_>) -> Result<&[&str]> {
    match approved {
        Products::CurrentAndFuture => Ok(&["all"]),
        Products::Only(seq) => {
            bound(seq.len(), 128)?;
            consent(!seq.is_empty() && !seq.contains(&"all"))?;
            for (i, p) in seq.iter().enumerate() {
                label(p, 128)?;
                valid(!seq.iter().take(i).any(|x| x == p))?;
            }
            Ok(seq)
        }
    }
}

fn mutation(s: Subject<'_>, p: &ExportPlan<'_>) -> Result<()> {
    source(s, p.source, p.previous.is_none().then_some("datasource_id"))?;
    if let Some(old) = p.previous {
        existing(s, p.source, old)?;
        consent(
            old.get(E::STATUS)?
                .required()?
                .inspect(|x| matches!(x, "ready" | "idle" | "error"))?,
        )?;
    }
    if s.get("name").is_some() {
        bind(s, "name", p.name)?;
    } else {
        observed(
            p.previous.ok_or(ContractError::Missing)?.get(E::NAME)?,
            p.name,
        )?;
    }
    if let Some(Part::Text(desc)) = s.get("description") {
        bound(desc.len(), 2048)?;
        valid(!desc.contains(char::is_control))?;
    }
    let approved = products(p.products)?;
    if s.get("exported_products").is_some() {
        let seq = items(s, "exported_products")?;
        text_array(seq, 128, 128)?;
        selection(seq, approved)?;
    } else {
        let seq = p
            .previous
            .ok_or(ContractError::Missing)?
            .get(E::EXPORTED_PRODUCTS)?
            .required()?;
        same(seq.len() == approved.len())?;
        for entry in seq.iter() {
            same(entry?.inspect(|k| approved.contains(&k))?)?;
        }
    }
    destinations::change(s, p)
}

pub(super) fn request(s: Subject<'_>, op: &str, a: Action<'_>) -> Result<()> {
    match (op, a) {
        ("ListExporters", Action::Exports(list)) => {
            bound(list.len(), 100)?;
            let filter = text(s, "datasource_id")?;
            consent(filter.is_none() || list.len() == 1)?;
            for v in list {
                source(s, v, filter.map(|_| "datasource_id"))?;
            }
            Ok(())
        }
        ("GetExporter", Action::GetExport(v, id)) => {
            source(s, v, None)?;
            bind(s, "exporter_id", id.as_str())
        }
        ("DeleteExporter", Action::RemoveExport(v, old)) => {
            source(s, v, None)?;
            existing(s, v, old)
        }
        ("CreateExporter" | "UpdateExporter", Action::Export(p)) => {
            consent(p.previous.is_some() == (op == "UpdateExporter"))?;
            mutation(s, p)
        }
        _ => Err(ContractError::Intent),
    }
}

fn row(s: Subject<'_>, v: &Value, a: Action<'_>) -> Result<()> {
    regional(s, v)?;
    identity(s, v, "exporter_id")?;
    let id = v.required("id")?;
    let key = v.required("datasource_id")?;
    key.with_text(|x| {
        uuid(x)?;
        same(!id.with_text(|i| i == x)?)?;
        // The regional exporter SRN has no parent. Bind datasource_id separately.
        srn(s, v, "exporters", id, None)?;
        let verify = |source: &View<'_, D>| observed(source.get(D::ID)?, x);
        match a {
            Action::Exports(list) => same(list.iter().any(|e| verify(e).is_ok())),
            Action::GetExport(source, _) => verify(source),
            Action::Export(p) => verify(p.source),
            _ => Err(ContractError::Intent),
        }
    })??;
    check_text(v, "name", 255)?;
    valid(
        v.required("status")?
            .with_text(|x| matches!(x, "creating" | "ready" | "idle" | "error"))?,
    )?;
    strings(v, "exported_products", 128, 128)?;
    let seq = v.required("exported_products")?.array()?;
    valid(!seq.is_empty() && (seq.len() == 1 || !seq.iter().any(|p| equal(p, "all").is_ok())))?;
    if let Some(desc) = v.get("description")? {
        desc.with_text(|x| bound(x.len(), 2048))??;
    }
    let approved = if let Action::Export(p) = a {
        equal(v.required("name")?, p.name)?;
        equals(v, "exported_products", products(p.products)?)?;
        match s.get("description") {
            Some(Part::Null) => equal(v.required("description")?, "")?,
            Some(x) => echo(v.required("description")?, x)?,
            None => {}
        }
        Some(p.target)
    } else {
        None
    };
    destinations::returned(v, approved)
}

pub(super) fn response(s: Subject<'_>, op: &str, v: &Value, a: Action<'_>) -> Result<()> {
    match op {
        "ListExporters" => each(v, "exporters", "id", 100, |row_data| row(s, row_data, a)),
        "CreateExporter" | "GetExporter" | "UpdateExporter" => row(s, v, a),
        _ => Err(ContractError::Route),
    }
}
