use super::input::find;
use super::schema::{Body, Kind, Location, Spec};
use super::*;
use alloc::vec::Vec;
use cloud_sdk::buffer::{SnapshotEncoder, encode_snapshot_bounded, measure_snapshot_bounded};
use cloud_sdk::transport::{MAX_REQUEST_TARGET_BYTES, RequestTarget};
use cloud_sdk_sanitization::{SecretBuffer, sanitize_bytes};
use core::fmt::Write;

#[cfg(test)]
mod tests;

type Writer<'a> = SnapshotEncoder<'a, ContractError>;

struct Storage(Vec<u8>);

impl Drop for Storage {
    fn drop(&mut self) {
        sanitize_bytes(&mut self.0);
    }
}

impl Storage {
    fn encode<S: Copy>(
        value: S,
        limit: usize,
        encode: for<'a> fn(S, &mut Writer<'a>) -> Result<()>,
    ) -> Result<Self> {
        let n = measure_snapshot_bounded(value, limit, ContractError::Limit, encode)?;
        let mut bytes = Self(Vec::new());
        #[cfg(test)]
        let n = crate::allocation::Site::Snapshot.additional(&bytes.0, n);
        bytes
            .0
            .try_reserve_exact(n)
            .map_err(|_| ContractError::Allocation)?;
        bytes.0.resize(n, 0);
        let written =
            encode_snapshot_bounded(value, &mut bytes.0, limit, ContractError::Limit, encode)?;
        if written != n {
            return Err(ContractError::Value);
        }
        Ok(bytes)
    }
}

pub(super) struct Snapshot {
    target: Storage,
    data: Option<Storage>,
}

impl Snapshot {
    pub fn new(
        destination: Destination<'_>,
        spec: &Spec,
        def: &Definition,
        fields: &[Assigned<'_>],
    ) -> Result<Self> {
        spec.verify(destination)?;
        let target = Storage::encode(
            (spec.template, destination.locality(), def, fields),
            MAX_REQUEST_TARGET_BYTES,
            target,
        )?;
        let data = match spec.body {
            Body::None => None,
            Body::Json => Some(Storage::encode((def, fields), 8_388_608, object)?),
            Body::Binary => {
                let Some(Part::Bytes(bytes)) = find(fields, Location::Raw, "bytes") else {
                    return Err(ContractError::Missing);
                };
                Some(Storage::encode(*bytes, 8_388_608, |value, w| {
                    w.bytes(value)
                })?)
            }
        };
        let request = Self { target, data };
        destination
            .bind(request.target()?)
            .map_err(|_| ContractError::Scope)?;
        Ok(request)
    }

    pub fn target(&self) -> Result<RequestTarget<'_>> {
        let text = core::str::from_utf8(&self.target.0).map_err(|_| ContractError::Value)?;
        RequestTarget::new(text).map_err(|_| ContractError::Value)
    }

    pub fn body(&self) -> Option<&[u8]> {
        self.data.as_ref().map(|storage| storage.0.as_slice())
    }
}

fn target(
    (path, locality, def, fields): (&str, Locality, &Definition, &[Assigned<'_>]),
    writer: &mut Writer<'_>,
) -> Result<()> {
    for segment in path.split('/').skip(1) {
        writer.byte(b'/')?;
        match (segment, locality) {
            ("{region}", Locality::Regional(region)) => writer.string(region.as_str())?,
            ("{zone}", Locality::Zonal(zone)) => writer.string(zone.as_str())?,
            (token, _) if token.starts_with('{') => {
                let key = token
                    .strip_prefix('{')
                    .and_then(|s| s.strip_suffix('}'))
                    .ok_or(ContractError::Route)?;
                let item = find(fields, Location::Path, key).ok_or(ContractError::Missing)?;
                if matches!(item, Part::Text("" | "." | "..")) {
                    return Err(ContractError::Value);
                }
                // This one validated IPv4 CIDR spans the final two components.
                // Never relax separator handling for ordinary path values.
                if key == "ip_range"
                    && path
                        == "/vpc-gw/v2/zones/{zone}/gateways/{gateway_id}/bastion-allowed-ips/{ip_range}"
                {
                    let (ip, prefix) = item.text()?.split_once('/').ok_or(ContractError::Value)?;
                    writer.percent_encoded(ip)?;
                    writer.byte(b'/')?;
                    writer.percent_encoded(prefix)?;
                } else {
                    component(item, writer)?;
                }
            }
            (literal, _) => writer.string(literal)?,
        }
    }
    let mut first = true;
    for field in def.fields {
        if field.location != Location::Query {
            continue;
        }
        let Some(value) = find(fields, Location::Query, field.name) else {
            continue;
        };
        let values = match value {
            Part::Array(items) if !matches!(field.rule.kind, Kind::Csv) => items.as_slice(),
            item => core::slice::from_ref(item),
        };
        for part in values {
            if first {
                writer.byte(b'?')?;
            }
            writer.query_separator(&mut first)?;
            writer.percent_encoded(field.name)?;
            writer.byte(b'=')?;
            if let Part::Array(items) = part {
                for (i, item) in items.iter().enumerate() {
                    if i != 0 {
                        writer.percent_encoded(",")?;
                    }
                    component(item, writer)?;
                }
            } else {
                component(part, writer)?;
            }
        }
    }
    Ok(())
}

fn component(value: &Part<'_>, writer: &mut Writer<'_>) -> Result<()> {
    match value {
        Part::Text(text) => writer.percent_encoded(text),
        Part::Unsigned(number) => writer.u64(*number),
        Part::Signed(number) => {
            if *number < 0 {
                writer.byte(b'-')?;
            }
            writer.u64(number.unsigned_abs())
        }
        Part::Bool(flag) => writer.string(if *flag { "true" } else { "false" }),
        _ => Err(ContractError::Value),
    }
}

fn object((def, fields): (&Definition, &[Assigned<'_>]), writer: &mut Writer<'_>) -> Result<()> {
    writer.byte(b'{')?;
    let mut first = true;
    for field in def.fields {
        if field.location != Location::Body {
            continue;
        }
        let Some(part) = find(fields, Location::Body, field.name) else {
            continue;
        };
        if !first {
            writer.byte(b',')?
        }
        first = false;
        writer.json_string(field.name)?;
        writer.byte(b':')?;
        json(part, &field.rule, writer)?;
    }
    writer.byte(b'}')
}

fn json(part: &Part<'_>, rule: &Rule, writer: &mut Writer<'_>) -> Result<()> {
    match (part, rule.kind) {
        (Part::Null, _) => writer.string("null"),
        (Part::Text(value), _) => writer.json_string(value),
        (Part::Structured(value), Kind::Structured) => special::encode(value, writer),
        (Part::Bool(_) | Part::Unsigned(_) | Part::Signed(_), _) => component(part, writer),
        (Part::Float(n), _) => {
            write!(DecimalWriter(writer), "{n}").map_err(|_| ContractError::Limit)
        }
        (Part::Double(n), _) => {
            write!(DecimalWriter(writer), "{n}").map_err(|_| ContractError::Limit)
        }
        (Part::Object(fields), Kind::Object(schema)) => object((schema(), fields), writer),
        (Part::Array(items), Kind::List(item)) => {
            writer.byte(b'[')?;
            for (i, value) in items.iter().enumerate() {
                if i != 0 {
                    writer.byte(b',')?;
                }
                json(value, item, writer)?;
            }
            writer.byte(b']')
        }
        (Part::Map(items), Kind::Map(item)) => {
            writer.byte(b'{')?;
            for (i, (key, value)) in items.iter().enumerate() {
                if i != 0 {
                    writer.byte(b',')?;
                }
                writer.json_string(key)?;
                writer.byte(b':')?;
                json(value, item, writer)?;
            }
            writer.byte(b'}')
        }
        (Part::Bytes(raw), Kind::Base64) => {
            writer.byte(b'"')?;
            let mut storage = [0; 1024];
            let mut protected = SecretBuffer::new(&mut storage);
            for chunk in raw.chunks(768) {
                let length = base64_ng::STANDARD
                    .encode_slice(chunk, protected.as_mut_slice())
                    .map_err(|_| ContractError::Limit)?;
                writer.bytes(
                    protected
                        .as_slice()
                        .get(..length)
                        .ok_or(ContractError::Limit)?,
                )?;
            }
            writer.byte(b'"')
        }
        _ => Err(ContractError::Value),
    }
}

struct DecimalWriter<'a, 'b>(&'a mut Writer<'b>);

impl Write for DecimalWriter<'_, '_> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.0.string(s).map_err(|_| fmt::Error)
    }
}
