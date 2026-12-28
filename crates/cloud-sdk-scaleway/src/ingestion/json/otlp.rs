use super::{Error, Kind, MAX_LINE_BYTES, Value, count, id, keys, require, unsigned};
use crate::ingestion::{Signal, batch::Storage};

pub(super) fn validate(signal: Signal, input: &Value) -> Result<usize, Error> {
    let (resource, scope, records) = match signal {
        Signal::Metrics => ("resourceMetrics", "scopeMetrics", "metrics"),
        Signal::Logs => ("resourceLogs", "scopeLogs", "logRecords"),
        Signal::Traces => ("resourceSpans", "scopeSpans", "spans"),
    };
    keys(input, &[resource])?;
    let mut total = 0;
    for group in nonempty(input, resource)? {
        keys(group, &["resource", scope, "schemaUrl"])?;
        optional_text(group, "schemaUrl")?;
        if let Some(attrs) = group.get("resource")? {
            keys(
                attrs,
                &["attributes", "droppedAttributesCount", "entityRefs"],
            )?;
            attributes(attrs)?;
            if let Some(refs) = attrs.get("entityRefs")? {
                for entity in refs.array()? {
                    keys(entity, &["schemaUrl", "type", "idKeys", "descriptionKeys"])?;
                    optional_text(entity, "schemaUrl")?;
                    optional_text(entity, "type")?;
                    for key in ["idKeys", "descriptionKeys"] {
                        if let Some(list) = entity.get(key)? {
                            for text in list.array()? {
                                text.with_text(|_| ())?;
                            }
                        }
                    }
                }
            }
        }
        for library in nonempty(group, scope)? {
            keys(library, &["scope", records, "schemaUrl"])?;
            optional_text(library, "schemaUrl")?;
            if let Some(attrs) = library.get("scope")? {
                keys(
                    attrs,
                    &["name", "version", "attributes", "droppedAttributesCount"],
                )?;
                optional_text(attrs, "name")?;
                optional_text(attrs, "version")?;
                attributes(attrs)?;
            }
            for item in nonempty(library, records)? {
                count(
                    &mut total,
                    match signal {
                        Signal::Metrics => metric(item)?,
                        Signal::Logs => {
                            log(item)?;
                            1
                        }
                        Signal::Traces => {
                            span(item)?;
                            1
                        }
                    },
                )?;
            }
        }
    }
    Ok(total)
}

fn nonempty<'a>(value: &'a Value, key: &str) -> Result<&'a [Value], Error> {
    let array = value.required(key)?.array()?;
    if array.is_empty() {
        return Err(Error::Empty);
    }
    Ok(array)
}

fn optional_text(value: &Value, key: &str) -> Result<(), Error> {
    if let Some(v) = value.get(key)? {
        v.with_text(|_| ())?;
    }
    Ok(())
}

fn numeric(value: &Value, key: &str, max: u32) -> Result<(), Error> {
    if let Some(v) = value.get(key)? {
        require(v.unsigned()? <= u64::from(max))?;
    }
    Ok(())
}

fn integer(value: &Value) -> Result<(), Error> {
    if value.kind() == Kind::Number {
        value.signed()?;
    } else {
        require(value.with_text(|s| s.parse::<i64>().is_ok() && !s.starts_with('+'))?)?;
    }
    Ok(())
}

fn double(value: &Value) -> Result<(), Error> {
    if value.kind() == Kind::Number {
        require(value.with_number(|s| s.parse::<f64>().is_ok_and(f64::is_finite))?)
    } else {
        require(value.with_text(|s| matches!(s, "NaN" | "Infinity" | "-Infinity"))?)
    }
}

fn attributes(value: &Value) -> Result<(), Error> {
    numeric(value, "droppedAttributesCount", u32::MAX)?;
    if let Some(list) = value.get("attributes")? {
        kvs(list)?;
    }
    Ok(())
}

fn kvs(list: &Value) -> Result<(), Error> {
    for pair in list.array()? {
        keys(pair, &["key", "value"])?;
        require(!pair.required("key")?.with_text(str::is_empty)?)?;
        if let Some(v) = pair.get("value")? {
            any(v)?;
        }
    }
    Ok(())
}

fn any(value: &Value) -> Result<(), Error> {
    let choices = [
        "stringValue",
        "boolValue",
        "intValue",
        "doubleValue",
        "bytesValue",
        "arrayValue",
        "kvlistValue",
    ];
    keys(value, &choices)?;
    let mut selected = false;
    for key in choices {
        let Some(v) = value.get(key)? else {
            continue;
        };
        require(!selected)?;
        selected = true;
        match key {
            "stringValue" => v.with_text(|_| ())?,
            "boolValue" => {
                v.boolean()?;
            }
            "intValue" => integer(v)?,
            "doubleValue" => double(v)?,
            "bytesValue" => v.with_text(|s| {
                let mut out = Storage::new(s.len())?;
                require(
                    base64_ng::STANDARD
                        .decode_slice(s.as_bytes(), &mut out.0)
                        .is_ok(),
                )
            })??,
            _ => {
                keys(v, &["values"])?;
                if let Some(vals) = v.get("values")? {
                    if key == "kvlistValue" {
                        kvs(vals)?;
                    } else {
                        for item in vals.array()? {
                            any(item)?;
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

fn log(value: &Value) -> Result<(), Error> {
    keys(
        value,
        &[
            "timeUnixNano",
            "observedTimeUnixNano",
            "severityNumber",
            "severityText",
            "body",
            "attributes",
            "droppedAttributesCount",
            "flags",
            "traceId",
            "spanId",
            "eventName",
        ],
    )?;
    if let Some(body) = value.get("body")? {
        any(body)?;
        if let Some(line) = body.get("stringValue")?
            && line.with_text(str::len)? > MAX_LINE_BYTES
        {
            return Err(Error::Limit);
        }
    } else if value.get("eventName")?.is_none() && value.get("attributes")?.is_none() {
        return Err(Error::Empty);
    }
    for key in ["timeUnixNano", "observedTimeUnixNano"] {
        if let Some(time) = value.get(key)? {
            unsigned(time)?;
        }
    }
    numeric(value, "severityNumber", 24)?;
    numeric(value, "flags", u32::MAX)?;
    optional_text(value, "severityText")?;
    optional_text(value, "eventName")?;
    if let Some(trace) = value.get("traceId")? {
        id(trace, &[32])?;
    }
    if let Some(span) = value.get("spanId")? {
        id(span, &[16])?;
    }
    attributes(value)
}

fn span(value: &Value) -> Result<(), Error> {
    keys(
        value,
        &[
            "traceId",
            "spanId",
            "parentSpanId",
            "traceState",
            "name",
            "kind",
            "startTimeUnixNano",
            "endTimeUnixNano",
            "attributes",
            "droppedAttributesCount",
            "events",
            "droppedEventsCount",
            "links",
            "droppedLinksCount",
            "status",
            "flags",
        ],
    )?;
    id(value.required("traceId")?, &[32])?;
    id(value.required("spanId")?, &[16])?;
    if let Some(parent) = value.get("parentSpanId")?
        && !parent.with_text(str::is_empty)?
    {
        id(parent, &[16])?;
    }
    require(!value.required("name")?.with_text(str::is_empty)?)?;
    let start = unsigned(value.required("startTimeUnixNano")?)?;
    let end = unsigned(value.required("endTimeUnixNano")?)?;
    if end < start {
        return Err(Error::Time);
    }
    optional_text(value, "traceState")?;
    numeric(value, "kind", 5)?;
    for key in ["droppedEventsCount", "droppedLinksCount", "flags"] {
        numeric(value, key, u32::MAX)?;
    }
    if let Some(status) = value.get("status")? {
        keys(status, &["message", "code"])?;
        numeric(status, "code", 2)?;
        optional_text(status, "message")?;
    }
    if let Some(events) = value.get("events")? {
        for event in events.array()? {
            keys(
                event,
                &[
                    "timeUnixNano",
                    "name",
                    "attributes",
                    "droppedAttributesCount",
                ],
            )?;
            unsigned(event.required("timeUnixNano")?)?;
            require(!event.required("name")?.with_text(str::is_empty)?)?;
            attributes(event)?;
        }
    }
    if let Some(links) = value.get("links")? {
        for link in links.array()? {
            keys(
                link,
                &[
                    "traceId",
                    "spanId",
                    "traceState",
                    "attributes",
                    "droppedAttributesCount",
                    "flags",
                ],
            )?;
            id(link.required("traceId")?, &[32])?;
            id(link.required("spanId")?, &[16])?;
            optional_text(link, "traceState")?;
            numeric(link, "flags", u32::MAX)?;
            attributes(link)?;
        }
    }
    attributes(value)
}

mod points;
fn metric(value: &Value) -> Result<usize, Error> {
    keys(
        value,
        &[
            "name",
            "description",
            "unit",
            "metadata",
            "gauge",
            "sum",
            "histogram",
            "exponentialHistogram",
            "summary",
        ],
    )?;
    require(!value.required("name")?.with_text(str::is_empty)?)?;
    optional_text(value, "description")?;
    optional_text(value, "unit")?;
    if let Some(meta) = value.get("metadata")? {
        kvs(meta)?;
    }
    let mut total = 0;
    for key in [
        "gauge",
        "sum",
        "histogram",
        "exponentialHistogram",
        "summary",
    ] {
        let Some(series) = value.get(key)? else {
            continue;
        };
        require(total == 0)?;
        match key {
            "sum" => {
                keys(
                    series,
                    &["dataPoints", "aggregationTemporality", "isMonotonic"],
                )?;
                if let Some(b) = series.get("isMonotonic")? {
                    b.boolean()?;
                }
            }
            "histogram" | "exponentialHistogram" => {
                keys(series, &["dataPoints", "aggregationTemporality"])?
            }
            _ => keys(series, &["dataPoints"])?,
        }
        numeric(series, "aggregationTemporality", 2)?;
        let data = nonempty(series, "dataPoints")?;
        for point in data {
            points::validate(key, point)?;
        }
        total = data.len();
    }
    require(total != 0)?;
    Ok(total)
}
