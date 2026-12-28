use super::{
    Bounds, CockpitKind, Data, Error, Kind, Prepared, Reply, Request, Text, Value, Vec, admin,
    count, fields, map, optional, required, telemetry, text,
};
use crate::cockpit::{Logs, Metrics};

/// A label set in wire order, with duplicate decoded keys rejected by C11.
pub type Labels = Vec<(Text, Text)>;

/// One evaluation result. All numeric payloads retain the exact upstream spelling.
#[derive(Debug)]
pub enum Samples {
    /// One string at an instant.
    String(ObservationValue),
    /// One numeric sample at an instant.
    Scalar(ObservationValue),
    /// One point per series.
    Vector(Vec<MetricSeries>),
    /// A range of samples per series.
    Matrix(Vec<MetricSeries>),
}

/// A single timestamp and scalar value.
#[derive(Debug)]
pub struct ObservationValue {
    /// Exact Unix timestamp, possibly fractional.
    pub time: Text,
    /// Exact text, including Prometheus special numbers.
    pub value: Text,
}

/// One metric series, preserving native histograms separately.
#[derive(Debug)]
pub struct MetricSeries {
    /// Series identity.
    pub labels: Labels,
    /// Scalar samples.
    pub values: Vec<ObservationValue>,
    /// Native histogram samples.
    pub histograms: Vec<Histogram>,
}

/// Prometheus native histogram at an instant.
#[derive(Debug)]
pub struct Histogram {
    /// Timestamp.
    pub time: Text,
    /// Sample count.
    pub count: Text,
    /// Sample sum.
    pub sum: Text,
    /// Nonempty buckets.
    pub buckets: Vec<Bucket>,
}

/// A native histogram bucket.
#[derive(Debug)]
pub struct Bucket {
    /// Prometheus boundary convention (0 to 3).
    pub boundaries: u8,
    /// Left edge.
    pub lower: Text,
    /// Right edge.
    pub upper: Text,
    /// Count.
    pub count: Text,
}

/// A named metric with one or more descriptions.
#[derive(Debug)]
pub struct Metadata {
    /// Series family.
    pub metric: Text,
    /// Individual upstream variants.
    pub variants: Vec<Description>,
}

/// One upstream family description.
#[derive(Debug)]
pub struct Description {
    /// Counter, gauge, histogram etc.
    pub kind: Text,
    /// Help string.
    pub help: Text,
    /// Optional unit.
    pub unit: Option<Text>,
}

/// Exemplars for one series.
#[derive(Debug)]
pub struct ExemplarSeries {
    /// Series identity.
    pub labels: Labels,
    /// Individual observations.
    pub entries: Vec<Exemplar>,
}

/// One exemplar observation.
#[derive(Debug)]
pub struct Exemplar {
    /// Exemplar-specific labels.
    pub labels: Labels,
    /// Epoch seconds.
    pub time: Text,
    /// Sample value.
    pub value: Text,
}

pub(super) fn labels(v: &Value, max: usize) -> Result<Labels, Error> {
    fields(v, max, |name, value| {
        if name.is_empty() || name.chars().any(char::is_control) {
            return Err(Error::Response);
        }
        Ok((Text::new(name, 1024)?, text(value, 2048)?))
    })
}

pub(super) fn numeric(s: &str) -> bool {
    s.len() <= 128
        && (matches!(s, "NaN" | "+Inf" | "-Inf" | "Inf")
            || s.parse::<f64>().is_ok_and(f64::is_finite))
}

fn number(v: &Value) -> Result<Text, Error> {
    v.with_text(|s| {
        if numeric(s) {
            Text::new(s, 128)
        } else {
            Err(Error::Response)
        }
    })?
}

fn time(v: &Value) -> Result<Text, Error> {
    v.with_number(|s| {
        if !s.parse::<f64>().is_ok_and(f64::is_finite) {
            return Err(Error::Response);
        }
        Text::new(s, 128)
    })?
}

fn point(v: &Value, string: bool) -> Result<ObservationValue, Error> {
    let [t, value] = v.array()? else {
        return Err(Error::Response);
    };
    Ok(ObservationValue {
        time: time(t)?,
        value: if string {
            text(value, 4096)?
        } else {
            number(value)?
        },
    })
}

fn histogram(v: &Value) -> Result<Histogram, Error> {
    let [t, value] = v.array()? else {
        return Err(Error::Response);
    };
    let buckets = value
        .get("buckets")?
        .map(|vs| {
            map(vs, 1024, |b| {
                let [boundary, left, right, count] = b.array()? else {
                    return Err(Error::Response);
                };
                let boundaries = u8::try_from(boundary.unsigned()?).map_err(|_| Error::Response)?;
                if boundaries > 3 {
                    return Err(Error::Response);
                }
                Ok(Bucket {
                    boundaries,
                    lower: number(left)?,
                    upper: number(right)?,
                    count: number(count)?,
                })
            })
        })
        .transpose()?
        .unwrap_or_default();
    Ok(Histogram {
        time: time(t)?,
        count: number(value.required("count")?)?,
        sum: number(value.required("sum")?)?,
        buckets,
    })
}

fn collection<T>(
    v: Option<&Value>,
    instant: bool,
    points: &mut usize,
    max: usize,
    f: fn(&Value) -> Result<T, Error>,
) -> Result<Vec<T>, Error> {
    let Some(value) = v else {
        return Ok(Vec::new());
    };
    if instant {
        count(points, 1, max)?;
        let mut out = Vec::new();
        super::push(&mut out, f(value)?, 1)?;
        Ok(out)
    } else {
        count(points, value.array()?.len(), max)?;
        map(value, max, f)
    }
}

fn series(
    v: &Value,
    instant: bool,
    points: &mut usize,
    bounds: Bounds,
) -> Result<MetricSeries, Error> {
    let labels = labels(v.required("metric")?, 65)?;
    let (a, b, other_a, other_b) = if instant {
        ("value", "histogram", "values", "histograms")
    } else {
        ("values", "histograms", "value", "histogram")
    };
    if v.get(other_a)?.is_some() || v.get(other_b)?.is_some() {
        return Err(Error::Response);
    }
    let before = *points;
    let values = collection(v.get(a)?, instant, points, bounds.points, |item| {
        point(item, false)
    })?;
    let histograms = collection(v.get(b)?, instant, points, bounds.points, histogram)?;
    if before == *points || instant && !values.is_empty() && !histograms.is_empty() {
        return Err(Error::Response);
    }
    Ok(MetricSeries {
        labels,
        values,
        histograms,
    })
}

fn samples(p: &Prepared<'_>, data: &Value) -> Result<Data, Error> {
    let mut points = 0;
    let result = data.required("result")?;
    let range = matches!(
        p.request,
        Request::Metrics(_, Metrics::Range { .. }) | Request::Logs(_, Logs::Range { .. })
    );
    data.required("resultType")?.with_text(|kind| {
        let samples = match kind {
            "string" if !range && matches!(p.request, Request::Metrics(..)) => {
                Samples::String(point(result, true)?)
            }
            "scalar" if !range => Samples::Scalar(point(result, false)?),
            "matrix" if range => Samples::Matrix(map(result, p.bounds.items, |v| {
                series(v, false, &mut points, p.bounds)
            })?),
            "vector" if !range => Samples::Vector(map(result, p.bounds.items, |v| {
                series(v, true, &mut points, p.bounds)
            })?),
            "streams" => return telemetry::streams(p, result),
            _ => return Err(Error::Response),
        };
        Ok(Data::Samples(samples))
    })?
}

pub(super) fn decode(p: &Prepared<'_>, data: &Value) -> Result<Data, Error> {
    let descriptor = p.action.descriptor();
    let max = p.bounds.items;
    let mut points = 0;
    Ok(match descriptor.reply {
        Reply::Metrics | Reply::Logs => return samples(p, data),
        Reply::Names => Data::Names(map(data, max, |v| text(v, 2048))?),
        Reply::Series => Data::Series(map(data, max, |v| {
            labels(
                v,
                if descriptor.kind == CockpitKind::Metrics {
                    65
                } else {
                    15
                },
            )
        })?),
        Reply::Metadata => {
            let Request::Metrics(_, Metrics::Metadata { metric, limit }) = p.request else {
                return Err(Error::Response);
            };
            Data::Metadata(fields(data, usize::from(limit), |name, variants| {
                if metric.is_some_and(|s| s != name) {
                    return Err(Error::Response);
                }
                count(&mut points, variants.array()?.len(), p.bounds.points)?;
                Ok(Metadata {
                    metric: Text::new(name, 1024)?,
                    variants: map(variants, max, |v| {
                        Ok(Description {
                            kind: required(v, "type", 64)?,
                            help: text(v.required("help")?, 1024)?,
                            unit: optional(v, "unit", 1024)?,
                        })
                    })?,
                })
            })?)
        }
        Reply::Exemplars => Data::Exemplars(map(data, max, |v| {
            let entries = v.required("exemplars")?;
            count(&mut points, entries.array()?.len(), p.bounds.points)?;
            Ok(ExemplarSeries {
                labels: labels(v.required("seriesLabels")?, 65)?,
                entries: map(entries, p.bounds.points, |v| {
                    Ok(Exemplar {
                        labels: labels(v.required("labels")?, 65)?,
                        time: time(v.required("timestamp")?)?,
                        value: number(v.required("value")?)?,
                    })
                })?,
            })
        })?),
        Reply::Build => Data::Build(required(data, "version", 256)?),
        Reply::Rules | Reply::Alerts if data.kind() == Kind::Object => {
            return admin::evaluation(p, data);
        }
        _ => return Err(Error::Response),
    })
}
