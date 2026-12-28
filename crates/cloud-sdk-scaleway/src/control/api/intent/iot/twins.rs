use super::*;
use Action::*;

fn name(value: &str) -> Result<()> {
    bound(value.len(), 255)?;
    ResourceName::new(value)
        .map(|_| ())
        .map_err(|_| ContractError::Value)
}

pub(super) fn request(s: Subject<'_>, op: &str, r: Review<'_>) -> Result<Credentials> {
    if !s.intent.experimental {
        return Err(ContractError::Intent);
    }
    let twin = required(s, "twin_id")?;
    name(twin)?;
    if let Some(document) = text(s, "document_name")? {
        name(document)?;
    }
    match (op, r.action) {
        ("ListTwinDocuments", ListDocuments(id)) | ("DeleteTwinDocuments", DestroyAll(id)) => {
            same(twin == id.as_str())?
        }
        ("GetTwinDocument", ReadDocument(id, doc)) => {
            same(twin == id.as_str())?;
            bind(s, "document_name", doc.as_str())?;
        }
        ("DeleteTwinDocument", DestroyDocument(before)) => {
            observed(before.get(m::TwinDocument::TWIN_ID)?, twin)?;
            observed(
                before.get(m::TwinDocument::DOCUMENT_NAME)?,
                required(s, "document_name")?,
            )?;
        }
        ("PutTwinDocument", UnconditionalPut(id, doc)) => {
            same(twin == id.as_str())?;
            bind(s, "document_name", doc.as_str())?;
            if s.get("version").is_some() {
                return Err(ContractError::Intent);
            }
        }
        ("PutTwinDocument" | "PatchTwinDocument", WriteDocument(id, doc, expected)) => {
            same(twin == id.as_str())?;
            bind(s, "document_name", doc.as_str())?;
            if expected == u32::MAX {
                return Err(ContractError::Limit);
            }
            same(
                s.get("version").ok_or(ContractError::Missing)?.integer()? == i128::from(expected),
            )?;
        }
        _ => return Err(ContractError::Intent),
    }
    if let Some(Part::Map(items)) = s.get("data") {
        if op == "PatchTwinDocument" && items.is_empty() {
            return Err(ContractError::Missing);
        }
        let mut budget = Budget::new();
        for (key, value) in items {
            let Part::Structured(node) = value else {
                return Err(ContractError::Value);
            };
            budget.field(key, node, 1)?;
        }
    }
    Ok(Credentials::None)
}

struct Budget {
    nodes: usize,
    bytes: usize,
}

impl Budget {
    const fn new() -> Self {
        Self {
            nodes: 4096,
            bytes: 262_144,
        }
    }

    fn charge(&mut self, n: usize) -> Result<()> {
        self.bytes = self.bytes.checked_sub(n).ok_or(ContractError::Limit)?;
        Ok(())
    }

    fn field(&mut self, key: &str, v: &Value, depth: usize) -> Result<()> {
        label(key, 1024)?;
        self.charge(key.len())?;
        self.visit(v, depth)
    }

    fn visit(&mut self, v: &Value, depth: usize) -> Result<()> {
        bound(depth, 16)?;
        self.nodes = self.nodes.checked_sub(1).ok_or(ContractError::Limit)?;
        let next = depth.saturating_add(1);
        match v.kind() {
            Kind::Text => v.with_text(|s| self.charge(s.len()))?,
            Kind::Number => v.with_number(|s| self.charge(s.len()))?,
            Kind::Null | Kind::Boolean => Ok(()),
            Kind::Array => {
                for part in v.array()? {
                    self.visit(part, next)?;
                }
                Ok(())
            }
            Kind::Object => {
                let mut count = 0usize;
                output::visit(v, |key, node| {
                    count = count.saturating_add(1);
                    bound(count, 512)?;
                    self.field(key, node, next)
                })
            }
        }
    }
}

fn count(value: &Value) -> Result<usize> {
    let mut n = 0usize;
    output::visit(value, |_, _| {
        n = n.saturating_add(1);
        Ok(())
    })?;
    Ok(n)
}

// Compare the controlled portion of a PATCH without inventing a baseline.
// Null removes object members; arrays (including null elements) are replaced.
fn member(data: &Value, key: &str, input: &Value, patch: bool) -> Result<()> {
    if patch && input.kind() == Kind::Null {
        return same(data.get(key)?.is_none());
    }
    compare(data.required(key)?, input, patch)
}

fn compare(data: &Value, input: &Value, patch: bool) -> Result<()> {
    same(data.kind() == input.kind())?;
    match input.kind() {
        Kind::Null => Ok(()),
        Kind::Boolean => same(data.boolean()? == input.boolean()?),
        Kind::Text => input.with_text(|v| equal(data, v))?,
        Kind::Number => input.with_number(|v| same(data.with_number(|n| n == v)?))?,
        Kind::Array => {
            let actual = data.array()?;
            let wanted = input.array()?;
            same(actual.len() == wanted.len())?;
            for (a, b) in actual.iter().zip(wanted) {
                compare(a, b, false)?;
            }
            Ok(())
        }
        Kind::Object => {
            if !patch {
                same(count(data)? == count(input)?)?;
            }
            output::visit(input, |k, v| member(data, k, v, patch))
        }
    }
}

pub(super) fn response(s: Subject<'_>, op: &str, data: &Value) -> Result<()> {
    let twin = required(s, "twin_id")?;
    if let Some(id) = data.get("twin_id")? {
        equal(id, twin)?;
    }
    if op == "ListTwinDocuments" {
        return page(data, "documents", "document_name", 512, |item| {
            if let Some(id) = item.get("twin_id")? {
                equal(id, twin)?;
            }
            if item.get("data")?.is_some() {
                return Err(ContractError::Value);
            }
            item.required("document_name")?.with_text(name)?
        });
    }
    equal(data.required("twin_id")?, twin)?;
    equal(
        data.required("document_name")?,
        required(s, "document_name")?,
    )?;
    let version = data.required("version")?.unsigned()?;
    if let Some(before) = s.get("version") {
        same(i128::from(version) > before.integer()?)?;
    }
    let body = data.required("data")?;
    Budget::new().visit(body, 0)?;
    if let Some(Part::Map(items)) = s.get("data") {
        let patch = op == "PatchTwinDocument";
        if !patch {
            same(count(body)? == items.len())?;
        }
        for (key, value) in items {
            let Part::Structured(node) = value else {
                return Err(ContractError::Value);
            };
            member(body, key, node, patch)?;
        }
    }
    Ok(())
}
