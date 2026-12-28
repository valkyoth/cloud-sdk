use super::{Error, Value, double, id, integer, keys, kvs, numeric, require, unsigned};

fn number(value: &Value, optional: bool) -> Result<(), Error> {
    match (value.get("asInt")?, value.get("asDouble")?) {
        (Some(n), None) => integer(n),
        (None, Some(n)) => double(n),
        (None, None) if optional => Ok(()),
        _ => Err(Error::Schema),
    }
}

pub(super) fn validate(kind: &str, point: &Value) -> Result<(), Error> {
    let time = unsigned(point.required("timeUnixNano")?)?;
    if time == 0
        || point
            .get("startTimeUnixNano")?
            .map(unsigned)
            .transpose()?
            .is_some_and(|start| start > time)
    {
        return Err(Error::Time);
    }
    numeric(point, "flags", u32::MAX)?;
    if let Some(attrs) = point.get("attributes")? {
        kvs(attrs)?;
    }
    if let Some(exemplars) = point.get("exemplars")? {
        for item in exemplars.array()? {
            keys(
                item,
                &[
                    "filteredAttributes",
                    "timeUnixNano",
                    "asDouble",
                    "asInt",
                    "traceId",
                    "spanId",
                ],
            )?;
            if let Some(attrs) = item.get("filteredAttributes")? {
                kvs(attrs)?;
            }
            unsigned(item.required("timeUnixNano")?)?;
            if let Some(trace) = item.get("traceId")? {
                id(trace, &[32])?;
            }
            if let Some(span) = item.get("spanId")? {
                id(span, &[16])?;
            }
            number(item, false)?;
        }
    }
    match kind {
        "gauge" | "sum" => {
            keys(
                point,
                &[
                    "attributes",
                    "startTimeUnixNano",
                    "timeUnixNano",
                    "asDouble",
                    "asInt",
                    "exemplars",
                    "flags",
                ],
            )?;
            let flags = point.get("flags")?.map(unsigned).transpose()?.unwrap_or(0);
            return number(point, flags & 1 == 1);
        }
        "summary" => {
            keys(
                point,
                &[
                    "attributes",
                    "startTimeUnixNano",
                    "timeUnixNano",
                    "count",
                    "sum",
                    "quantileValues",
                    "flags",
                ],
            )?;
            if let Some(list) = point.get("quantileValues")? {
                for q in list.array()? {
                    keys(q, &["quantile", "value"])?;
                    if let Some(n) = q.get("quantile")? {
                        require(n.with_number(|s| {
                            s.parse::<f64>().is_ok_and(|v| (0.0..=1.0).contains(&v))
                        })?)?;
                    }
                    if let Some(v) = q.get("value")? {
                        double(v)?;
                    }
                }
            }
        }
        "histogram" => {
            keys(
                point,
                &[
                    "attributes",
                    "startTimeUnixNano",
                    "timeUnixNano",
                    "count",
                    "sum",
                    "bucketCounts",
                    "explicitBounds",
                    "exemplars",
                    "flags",
                    "min",
                    "max",
                ],
            )?;
            let bounds = point
                .get("explicitBounds")?
                .map(Value::array)
                .transpose()?
                .unwrap_or_default();
            let mut last = None;
            for bound in bounds {
                let n = bound
                    .with_number(|s| s.parse::<f64>())?
                    .map_err(|_| Error::Schema)?;
                require(n.is_finite() && last.is_none_or(|prior| prior < n))?;
                last = Some(n);
            }
            let buckets = point
                .get("bucketCounts")?
                .map(Value::array)
                .transpose()?
                .unwrap_or_default();
            if !buckets.is_empty() || !bounds.is_empty() {
                require(bounds.len().saturating_add(1) == buckets.len())?;
                let mut total = 0_u64;
                for n in buckets {
                    total = total.checked_add(unsigned(n)?).ok_or(Error::Limit)?;
                }
                require(total == point.get("count")?.map(unsigned).transpose()?.unwrap_or(0))?;
            }
        }
        _ => {
            keys(
                point,
                &[
                    "attributes",
                    "startTimeUnixNano",
                    "timeUnixNano",
                    "count",
                    "sum",
                    "scale",
                    "zeroCount",
                    "positive",
                    "negative",
                    "flags",
                    "exemplars",
                    "min",
                    "max",
                    "zeroThreshold",
                ],
            )?;
            if let Some(scale) = point.get("scale")? {
                require(i32::try_from(scale.signed()?).is_ok())?;
            }
            let mut total = point
                .get("zeroCount")?
                .map(unsigned)
                .transpose()?
                .unwrap_or(0);
            for key in ["positive", "negative"] {
                if let Some(series) = point.get(key)? {
                    keys(series, &["offset", "bucketCounts"])?;
                    if let Some(offset) = series.get("offset")? {
                        require(i32::try_from(offset.signed()?).is_ok())?;
                    }
                    if let Some(counts) = series.get("bucketCounts")? {
                        for n in counts.array()? {
                            total = total.checked_add(unsigned(n)?).ok_or(Error::Limit)?;
                        }
                    }
                }
            }
            require(total == point.get("count")?.map(unsigned).transpose()?.unwrap_or(0))?;
        }
    }
    for key in ["count", "zeroCount"] {
        if let Some(n) = point.get(key)? {
            unsigned(n)?;
        }
    }
    for key in ["sum", "min", "max", "zeroThreshold"] {
        if let Some(n) = point.get(key)? {
            double(n)?;
        }
    }
    Ok(())
}
