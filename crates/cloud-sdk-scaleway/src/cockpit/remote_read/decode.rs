use super::{
    Error, Label, MAX_LABELS, METRIC, Prepared, Query, QueryResult, Response, Sample, Series, Text,
    label,
};
use alloc::vec::Vec;
use cloud_sdk_sanitization::SecretBoxBytes;
use pacn::snappy::decompress_block;
use prost::{
    bytes::Buf,
    encoding::{WireType, decode_key, decode_varint, encoded_len_varint, key_len},
};

pub(super) fn block(prepared: &Prepared<'_>, input: &[u8]) -> Result<Response, Error> {
    let max = prepared.bounds.response_bytes;
    if input.len() > max {
        return Err(Error::Limit);
    }
    // pacn accepts padded u32 lengths. Admit a minimal, nonempty block
    // before allocating, then require exact consumption from the raw decoder.
    let mut prefix = input;
    let size = number(&mut prefix).map_err(|_| Error::BlockLength)?;
    let size = u32::try_from(size).map_err(|_| Error::BlockLength)?;
    if size == 0 {
        return Err(Error::BlockLength);
    }
    let size = usize::try_from(size).map_err(|_| Error::Limit)?;
    if size > max {
        return Err(Error::Limit);
    }
    // At most 64 output bytes per three-byte COPY_2. Literals, COPY_1
    // and COPY_4 have lower expansion. Reject impossible allocations.
    if prefix.len().checked_mul(64).is_some_and(|n| size > n / 3) {
        return Err(Error::BlockLength);
    }
    let mut secret = SecretBoxBytes::try_zeroed(size, max).map_err(|_| Error::Allocation)?;
    secret.with_secret_mut(|buf| {
        if decompress_block(input, buf).map_err(|_| Error::Snappy)? != size {
            return Err(Error::BlockLength);
        }
        response(prepared, buf)
    })
}

fn number(bytes: &mut &[u8]) -> Result<u64, Error> {
    let before = bytes.len();
    let value = decode_varint(bytes).map_err(|_| Error::Protobuf)?;
    if before.checked_sub(bytes.len()) != Some(encoded_len_varint(value)) {
        return Err(Error::Protobuf);
    }
    Ok(value)
}

fn key(bytes: &mut &[u8]) -> Result<(u32, WireType), Error> {
    let before = bytes.len();
    let (field, kind) = decode_key(bytes).map_err(|_| Error::Protobuf)?;
    if before.checked_sub(bytes.len()) != Some(key_len(field)) {
        return Err(Error::Protobuf);
    }
    Ok((field, kind))
}

fn payload<'a>(bytes: &mut &'a [u8]) -> Result<&'a [u8], Error> {
    let len = usize::try_from(number(bytes)?).map_err(|_| Error::Protobuf)?;
    let (inner, rest) = bytes.split_at_checked(len).ok_or(Error::Protobuf)?;
    *bytes = rest;
    Ok(inner)
}

fn nested<'a>(bytes: &mut &'a [u8]) -> Result<(u32, &'a [u8]), Error> {
    let (field, kind) = key(bytes)?;
    if kind != WireType::LengthDelimited {
        return Err(Error::Protobuf);
    }
    Ok((field, payload(bytes)?))
}

fn repeated<'a>(bytes: &mut &'a [u8]) -> Result<&'a [u8], Error> {
    let (field, data) = nested(bytes)?;
    if field != 1 {
        return Err(Error::Unsupported);
    }
    Ok(data)
}

struct Remaining {
    series: usize,
    labels: usize,
    points: usize,
}

fn spend(left: &mut usize) -> Result<(), Error> {
    *left = left.checked_sub(1).ok_or(Error::Limit)?;
    Ok(())
}

fn response(prepared: &Prepared<'_>, mut data: &[u8]) -> Result<Response, Error> {
    let mut remaining = Remaining {
        series: prepared.bounds.items,
        labels: 16_384,
        points: prepared.bounds.points,
    };
    let mut results = Vec::new();
    results
        .try_reserve_exact(prepared.query_count())
        .map_err(|_| Error::Allocation)?;
    for query in prepared.queries {
        if data.is_empty() {
            return Err(Error::Correlation);
        }
        let mut result = repeated(&mut data)?;
        let mut series = Vec::new();
        while !result.is_empty() {
            spend(&mut remaining.series)?;
            let value = read_series(repeated(&mut result)?, query, &mut remaining)?;
            series.try_reserve(1).map_err(|_| Error::Allocation)?;
            series.push(value);
        }
        series.sort_unstable_by(Series::compare);
        if series
            .iter()
            .zip(series.iter().skip(1))
            .any(|(a, b)| a.compare(b).is_eq())
        {
            return Err(Error::Correlation);
        }
        results.push(QueryResult(series));
    }
    if !data.is_empty() {
        repeated(&mut data)?;
        return Err(Error::Correlation);
    }
    Ok(Response(results))
}

fn read_series(mut data: &[u8], q: &Query<'_>, remaining: &mut Remaining) -> Result<Series, Error> {
    // Count before reserving. Scalar vectors never reallocate a copy of
    // sensitive samples, even if a late field fails validation.
    let mut scan = data;
    let mut label_count = 0usize;
    let mut sample_count = 0usize;
    while !scan.is_empty() {
        match nested(&mut scan)?.0 {
            1 => {
                spend(&mut remaining.labels)?;
                label_count = label_count.checked_add(1).ok_or(Error::Limit)?;
                if label_count > MAX_LABELS {
                    return Err(Error::Limit);
                }
            }
            2 => {
                spend(&mut remaining.points)?;
                sample_count = sample_count.checked_add(1).ok_or(Error::Limit)?;
            }
            _ => return Err(Error::Unsupported),
        }
    }
    if label_count == 0 {
        return Err(Error::Label);
    }
    if sample_count == 0 {
        return Err(Error::Sample);
    }
    let mut labels = Vec::new();
    let mut samples = Vec::new();
    labels
        .try_reserve_exact(label_count)
        .map_err(|_| Error::Allocation)?;
    samples
        .try_reserve_exact(sample_count)
        .map_err(|_| Error::Allocation)?;
    let mut previous_name = None;
    let mut previous_time = None;
    let mut metric = false;
    while !data.is_empty() {
        let (field, bytes) = nested(&mut data)?;
        match field {
            1 => {
                let (name, value) = read_label(bytes)?;
                if previous_name.is_some_and(|p| p >= name) {
                    return Err(Error::Label);
                }
                previous_name = Some(name);
                metric |= name == METRIC;
                labels.push(Label(Text::new(name, 128)?, Text::new(value, 1024)?));
            }
            2 => {
                let sample = read_sample(bytes)?;
                if !(q.start_ms..=q.end_ms).contains(&sample.time)
                    || previous_time.is_some_and(|t| t >= sample.time)
                {
                    return Err(Error::Sample);
                }
                previous_time = Some(sample.time);
                samples.push(sample);
            }
            _ => return Err(Error::Unsupported),
        }
    }
    if !metric {
        return Err(Error::Label);
    }
    for m in q.matchers {
        let equal = match labels.binary_search_by(|l| l.with_pair(|name, _| name.cmp(m.name))) {
            Ok(i) => labels
                .get(i)
                .ok_or(Error::Label)?
                .with_pair(|_, value| value == m.value),
            Err(_) => m.value.is_empty(),
        };
        if equal == m.negate {
            return Err(Error::Correlation);
        }
    }
    Ok(Series { labels, samples })
}

fn read_label(mut data: &[u8]) -> Result<(&str, &str), Error> {
    let mut name = None;
    let mut value = None;
    while !data.is_empty() {
        let (field, raw) = nested(&mut data)?;
        let s = core::str::from_utf8(raw).map_err(|_| Error::Protobuf)?;
        match field {
            1 if name.is_none() => name = Some(s),
            2 if value.is_none() => value = Some(s),
            1 | 2 => return Err(Error::Protobuf),
            _ => return Err(Error::Unsupported),
        }
    }
    let name = name.ok_or(Error::Label)?;
    // Prometheus equates an empty label with an absent one. Admit only
    // the absent representation so duplicates cannot hide behind aliases.
    let value = value.filter(|v| !v.is_empty()).ok_or(Error::Label)?;
    label(name, value)?;
    Ok((name, value))
}

fn read_sample(mut data: &[u8]) -> Result<Sample, Error> {
    let mut bits = None;
    let mut time = None;
    while !data.is_empty() {
        match key(&mut data)? {
            (1, WireType::SixtyFourBit) if bits.is_none() => {
                bits = Some(data.try_get_u64_le().map_err(|_| Error::Protobuf)?);
            }
            (2, WireType::Varint) if time.is_none() => {
                time = Some(i64::try_from(number(&mut data)?).map_err(|_| Error::Sample)?);
            }
            (1 | 2, _) => return Err(Error::Protobuf),
            _ => return Err(Error::Unsupported),
        }
    }
    // A missing proto3 double or int64 denotes +0 or the epoch, not absence.
    Ok(Sample {
        time: time.unwrap_or_default(),
        bits: bits.unwrap_or_default(),
    })
}
