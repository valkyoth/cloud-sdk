use super::*;

/// Body-only lookup is deliberate: v1 PUT may also have an ID in the path.
#[derive(Clone, Copy)]
pub(super) struct BodyFields<'a>(pub(super) &'a [Assigned<'a>]);

impl<'a> BodyFields<'a> {
    pub(super) fn get(self, field: &str) -> Option<&'a Part<'a>> {
        input::find(self.0, Location::Body, field)
    }

    pub(super) fn has(self, field: &str) -> bool {
        self.get(field).is_some()
    }

    pub(super) fn value(self, field: &str) -> Option<&'a Part<'a>> {
        self.get(field).filter(|v| !matches!(v, Part::Null))
    }

    pub(super) fn text(self, field: &str) -> Result<Option<&'a str>> {
        self.value(field).map(Part::text).transpose()
    }

    pub(super) fn require(self, field: &str) -> Result<&'a str> {
        self.text(field)?.ok_or(ContractError::Missing)
    }

    pub(super) fn number(self, field: &str) -> Result<Option<i128>> {
        self.value(field).map(Part::integer).transpose()
    }

    pub(super) fn flag(self, field: &str) -> Option<bool> {
        match self.get(field) {
            Some(Part::Bool(flag)) => Some(*flag),
            _ => None,
        }
    }

    pub(super) fn array(self, field: &str) -> Result<&'a [Part<'a>]> {
        match self.get(field) {
            Some(Part::Array(items)) => Ok(items),
            _ => Err(ContractError::Missing),
        }
    }

    pub(super) fn nested(self, field: &str) -> Result<Option<Self>> {
        self.value(field).map(Self::object).transpose()
    }

    pub(super) fn object(value: &'a Part<'a>) -> Result<Self> {
        match value {
            Part::Object(items) => Ok(Self(items)),
            _ => Err(ContractError::Value),
        }
    }

    pub(super) fn check(self, s: Subject<'_>, review: &ComputeIntent<'_>) -> Result<()> {
        for pair in self.0.iter().filter(|f| f.field.location == Location::Body) {
            let field = pair.field.name;
            match &pair.part {
                Part::Null => match field {
                    "name" | "commercial_type" | "server_type" | "size" | "protected" => {
                        return Err(ContractError::Value);
                    }
                    _ => review.require(ComputeEffect::Replace)?,
                },
                Part::Text(value) => self.scalar(s, field, value, review)?,
                Part::Array(items) => {
                    if items.len() > 512 {
                        return Err(ContractError::Limit);
                    }
                    if items.is_empty() && field != "tags" {
                        review.require(ComputeEffect::Replace)?;
                    }
                    for (n, item) in items.iter().enumerate() {
                        match item {
                            Part::Text(value) => {
                                if field.ends_with("_ids")
                                    || matches!(field, "servers" | "private_nics" | "public_ips")
                                {
                                    id(value)?;
                                } else {
                                    name(value)?;
                                }
                                if items.iter().take(n).any(|p| p.text() == Ok(*value)) {
                                    return Err(ContractError::Duplicate);
                                }
                            }
                            Part::Object(fields) => Self(fields).check(s, review)?,
                            _ => return Err(ContractError::Value),
                        }
                    }
                }
                Part::Object(fields) => Self(fields).check(s, review)?,
                Part::Map(entries) => {
                    if entries.is_empty() {
                        review.require(ComputeEffect::Replace)?;
                    }
                    for (_, value) in entries {
                        Self::object(value)?.check(s, review)?;
                    }
                }
                Part::Bool(true) if field == "public" => review.require(ComputeEffect::Publish)?,
                Part::Bool(false) if field == "protected" && s.path("server_id").is_some() => {
                    review.require(ComputeEffect::RemoveProtection)?
                }
                Part::Unsigned(bytes)
                    if field == "size" && s.destination.service().as_str() == "instance" =>
                {
                    aligned(*bytes)?
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn scalar(
        self,
        s: Subject<'_>,
        field: &str,
        value: &str,
        review: &ComputeIntent<'_>,
    ) -> Result<()> {
        match field {
            "organization" | "organization_id" if value != organization(s)? => {
                Err(ContractError::Scope)
            }
            "project" | "project_id" if value != project(s)? => Err(ContractError::Scope),
            "zone" if !matches!(s.destination.locality(),Locality::Zonal(z) if value==z.as_str()) => {
                Err(ContractError::Scope)
            }
            "admin_password_encryption_ssh_key_id"
                if value.is_empty() && s.path("server_id").is_some() =>
            {
                review.require(ComputeEffect::RemoveProtection)
            }
            "id" | "server" | "public_ip" | "placement_group" | "security_group"
            | "base_snapshot" | "root_volume" | "from_server" => id(value),
            "load_balancer_id"
                if value.is_empty() && s.destination.service().as_str() == "autoscaling" =>
            {
                review.require(ComputeEffect::Replace)
            }
            _ if field.ends_with("_id") => id(value),
            "name" | "commercial_type" | "server_type" | "image" | "image_label" => name(value),
            "ip_range" | "source_ip_range" | "destination_ip_range" => {
                acl::Network::parse(value).map(|_| ())
            }
            "export_uri" if !value.is_empty() => Err(ContractError::Value),
            _ if value.starts_with("unknown_")
                && self.0.iter().any(|pair| {
                    pair.field.name == field && !pair.field.rule.choices.is_empty()
                }) =>
            {
                Err(ContractError::Value)
            }
            _ => Ok(()),
        }
    }

    pub(super) fn storage(
        self,
        s: Subject<'_>,
        field: &str,
        review: &ComputeIntent<'_>,
    ) -> Result<()> {
        let (bucket, region, object) = review.object.ok_or(ContractError::Intent)?;
        if !matches!(s.destination.locality(),Locality::Zonal(zone) if zone.region()==region)
            || self.require("bucket")? != bucket.as_str()
            || self.require(field)? != object
        {
            return Err(ContractError::Scope);
        }
        if object.len() > 1024
            || object.contains(char::is_control)
            || object
                .split('/')
                .any(|part| matches!(part, "" | "." | ".."))
        {
            return Err(ContractError::Value);
        }
        Ok(())
    }

    pub(super) fn resize(self, review: &ComputeIntent<'_>) -> Result<()> {
        if let Some(size) = self.number("size")? {
            let before = review.disk_size.ok_or(ContractError::Intent)?;
            aligned(before)?;
            if size < i128::from(before) {
                return Err(ContractError::Combination);
            }
            if size > i128::from(before) {
                review.require(ComputeEffect::Resize)?;
            }
        }
        Ok(())
    }
}

fn aligned(bytes: u64) -> Result<()> {
    if bytes == 0 || !bytes.is_multiple_of(512) {
        return Err(ContractError::Value);
    }
    Ok(())
}
