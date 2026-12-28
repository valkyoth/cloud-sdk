use super::{Error, Format, MAX_BATCH_BYTES, MAX_LINE_BYTES, batch::count, push};
use crate::wire::{
    CodecError,
    json::{Kind, Value, decode},
};

mod otlp;

impl From<CodecError> for Error {
    fn from(error: CodecError) -> Self {
        match error {
            CodecError::Allocation | CodecError::Limit => Self::Limit,
            _ => Self::Json,
        }
    }
}

fn require(condition: bool) -> Result<(), Error> {
    condition.then_some(()).ok_or(Error::Schema)
}

pub(super) fn keys(value: &Value, allowed: &[&str]) -> Result<(), Error> {
    value.visit_fields(|key, _| {
        allowed
            .contains(&key)
            .then_some(())
            .ok_or(CodecError::InvalidJson)
    })?;
    Ok(())
}

pub(super) fn unsigned(value: &Value) -> Result<u64, Error> {
    if value.kind() == Kind::Number {
        return Ok(value.unsigned()?);
    }
    value.with_text(|s| {
        if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
            return Err(Error::Schema);
        }
        s.parse::<u64>().map_err(|_| Error::Schema)
    })?
}

fn id(value: &Value, sizes: &[usize]) -> Result<(), Error> {
    require(value.with_text(|s| {
        sizes.contains(&s.len())
            && s.bytes().all(|b| b.is_ascii_hexdigit())
            && s.bytes().any(|b| b != b'0')
    })?)
}

fn strings(value: &Value, limit: usize, labels: bool) -> Result<usize, Error> {
    let mut total = 0_usize;
    value.visit_fields(|key, v| {
        total = total.saturating_add(1);
        if total > limit {
            return Err(CodecError::Limit);
        }
        if !v.with_text(|s| !labels || push::label(key, s, false).is_ok())? {
            return Err(CodecError::InvalidJson);
        }
        Ok(())
    })?;
    Ok(total)
}

pub(super) fn validate(format: Format, bytes: &[u8]) -> Result<usize, Error> {
    let value = decode(bytes, MAX_BATCH_BYTES)?;
    match format {
        Format::LokiJson(_) => loki(&value),
        Format::Otlp(signal, ..) => otlp::validate(signal, &value),
        Format::Zipkin(..) => zipkin(&value),
        _ => Err(Error::Schema),
    }
}

fn loki(value: &Value) -> Result<usize, Error> {
    keys(value, &["streams"])?;
    let mut count_all = 0;
    for stream in value.required("streams")?.array()? {
        keys(stream, &["stream", "values"])?;
        require(strings(stream.required("stream")?, 15, true)? != 0)?;
        let entries = stream.required("values")?.array()?;
        count(&mut count_all, entries.len())?;
        for entry in entries {
            let [time, line, other @ ..] = entry.array()? else {
                return Err(Error::Schema);
            };
            if time.kind() != Kind::Text || unsigned(time)? > i64::MAX.unsigned_abs() {
                return Err(Error::Time);
            }
            if line.with_text(str::len)? > MAX_LINE_BYTES {
                return Err(Error::Limit);
            }
            match other {
                [] => {}
                [metadata] => {
                    strings(metadata, 128, true)?;
                }
                _ => return Err(Error::Schema),
            }
        }
    }
    Ok(count_all)
}

fn zipkin(value: &Value) -> Result<usize, Error> {
    let spans = value.array()?;
    for span in spans {
        keys(
            span,
            &[
                "traceId",
                "parentId",
                "id",
                "kind",
                "name",
                "timestamp",
                "duration",
                "localEndpoint",
                "remoteEndpoint",
                "annotations",
                "tags",
                "debug",
                "shared",
            ],
        )?;
        id(span.required("traceId")?, &[16, 32])?;
        id(span.required("id")?, &[16])?;
        if let Some(parent) = span.get("parentId")? {
            id(parent, &[16])?;
        }
        if let Some(kind) = span.get("kind")? {
            require(
                kind.with_text(|s| matches!(s, "CLIENT" | "SERVER" | "PRODUCER" | "CONSUMER"))?,
            )?;
        }
        if let Some(name) = span.get("name")? {
            name.with_text(|_| ())?;
        }
        for key in ["timestamp", "duration"] {
            if let Some(n) = span.get(key)? {
                n.unsigned()?;
            }
        }
        for key in ["debug", "shared"] {
            if let Some(b) = span.get(key)? {
                b.boolean()?;
            }
        }
        if let Some(tags) = span.get("tags")? {
            strings(tags, 512, false)?;
        }
        if let Some(annotations) = span.get("annotations")? {
            for item in annotations.array()? {
                keys(item, &["timestamp", "value"])?;
                item.required("timestamp")?.unsigned()?;
                item.required("value")?.with_text(|_| ())?;
            }
        }
        for key in ["localEndpoint", "remoteEndpoint"] {
            if let Some(ep) = span.get(key)? {
                keys(ep, &["serviceName", "ipv4", "ipv6", "port"])?;
                if let Some(port) = ep.get("port")? {
                    require(port.unsigned()? <= 65535)?;
                }
                if let Some(s) = ep.get("serviceName")? {
                    s.with_text(|_| ())?;
                }
                if let Some(ip) = ep.get("ipv4")? {
                    require(ip.with_text(|s| s.parse::<core::net::Ipv4Addr>().is_ok())?)?;
                }
                if let Some(ip) = ep.get("ipv6")? {
                    require(ip.with_text(|s| s.parse::<core::net::Ipv6Addr>().is_ok())?)?;
                }
            }
        }
    }
    Ok(spans.len())
}
