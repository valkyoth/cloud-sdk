use super::{Error, Field, count, encoding, fields, require};
use crate::ingestion::{MAX_LINE_BYTES, Signal};
use prost::bytes::Buf;

pub(super) fn resource(signal: Signal, input: &[u8], items: &mut usize) -> Result<(), Error> {
    let before = *items;
    fields(input, &[2], |tag, v| match tag {
        1 => fields(v.bytes()?, &[1, 3], |key, f| match key {
            1 => attr(f.bytes()?, 0),
            2 => u32_field(f),
            3 => fields(f.bytes()?, &[3, 4], |k, s| match k {
                1..=4 => s.text().map(drop),
                _ => Err(Error::Protobuf),
            }),
            _ => Err(Error::Protobuf),
        }),
        2 => scope(signal, v.bytes()?, items),
        3 => v.text().map(drop),
        _ => Err(Error::Protobuf),
    })?;
    require(*items != before)
}

fn scope(signal: Signal, input: &[u8], items: &mut usize) -> Result<(), Error> {
    let before = *items;
    fields(input, &[2], |tag, v| match tag {
        1 => fields(v.bytes()?, &[3], |key, f| match key {
            1 | 2 => f.text().map(drop),
            3 => attr(f.bytes()?, 0),
            4 => u32_field(f),
            _ => Err(Error::Protobuf),
        }),
        2 => {
            let bytes = v.bytes()?;
            match signal {
                Signal::Metrics => return metric(bytes, items),
                Signal::Logs => log(bytes)?,
                Signal::Traces => span(bytes)?,
            }
            count(items, 1)
        }
        3 => v.text().map(drop),
        _ => Err(Error::Protobuf),
    })?;
    require(*items != before)
}

fn u32_field(f: Field<'_>) -> Result<(), Error> {
    require(f.int()? <= u64::from(u32::MAX))
}

fn attr(input: &[u8], depth: u8) -> Result<(), Error> {
    let mut key = false;
    fields(input, &[], |tag, v| match tag {
        1 => {
            key = !v.text()?.is_empty();
            Ok(())
        }
        2 => any(v.bytes()?, depth),
        _ => Err(Error::Protobuf),
    })?;
    require(key)
}

fn any(input: &[u8], depth: u8) -> Result<(), Error> {
    if depth >= 16 {
        return Err(Error::Limit);
    }
    let mut seen = false;
    fields(input, &[], |tag, v| {
        require(!seen)?;
        seen = true;
        match tag {
            1 => v.text().map(drop),
            2 => require(v.int()? <= 1),
            3 => v.int().map(drop),
            4 => v.fixed().map(drop),
            5 | 6 => fields(v.bytes()?, &[1], |k, f| {
                require(k == 1)?;
                let next = depth.saturating_add(1);
                if tag == 5 {
                    any(f.bytes()?, next)
                } else {
                    attr(f.bytes()?, next)
                }
            }),
            7 => v.bytes().map(drop),
            _ => Err(Error::Protobuf),
        }
    })
}

fn log(input: &[u8]) -> Result<(), Error> {
    require(!input.is_empty())?;
    fields(input, &[6], |tag, v| match tag {
        1 | 11 => v.fixed().map(drop),
        2 => require(v.int()? <= 24),
        3 | 12 => v.text().map(drop),
        5 => {
            let body = v.bytes()?;
            if body.len() > MAX_LINE_BYTES {
                return Err(Error::Limit);
            }
            any(body, 0)
        }
        6 => attr(v.bytes()?, 0),
        7 => u32_field(v),
        8 if matches!(v, Field::Fixed32) => Ok(()),
        9 => v.id(&[16]),
        10 => v.id(&[8]),
        _ => Err(Error::Protobuf),
    })
}

fn span(input: &[u8]) -> Result<(), Error> {
    let (mut trace, mut span, mut name) = (false, false, false);
    let (mut start, mut end) = (None, None);
    fields(input, &[9, 11, 13], |tag, v| {
        match tag {
            1 => {
                v.id(&[16])?;
                trace = true;
            }
            2 => {
                v.id(&[8])?;
                span = true;
            }
            3 => {
                v.text()?;
            }
            4 => v.id(&[8])?,
            5 => name = !v.text()?.is_empty(),
            6 => require(v.int()? <= 5)?,
            7 => start = Some(v.fixed()?),
            8 => end = Some(v.fixed()?),
            9 => attr(v.bytes()?, 0)?,
            10 | 12 | 14 => u32_field(v)?,
            11 => fields(v.bytes()?, &[3], |k, f| match k {
                1 => f.fixed().map(drop),
                2 => f.text().map(drop),
                3 => attr(f.bytes()?, 0),
                4 => u32_field(f),
                _ => Err(Error::Protobuf),
            })?,
            13 => fields(v.bytes()?, &[4], |k, f| match k {
                1 => f.id(&[16]),
                2 => f.id(&[8]),
                3 => f.text().map(drop),
                4 => attr(f.bytes()?, 0),
                5 => u32_field(f),
                6 if matches!(f, Field::Fixed32) => Ok(()),
                _ => Err(Error::Protobuf),
            })?,
            15 => fields(v.bytes()?, &[], |k, f| match k {
                2 => f.text().map(drop),
                3 => require(f.int()? <= 2),
                _ => Err(Error::Protobuf),
            })?,
            16 if matches!(v, Field::Fixed32) => {}
            _ => return Err(Error::Protobuf),
        }
        Ok(())
    })?;
    require(trace && span && name)?;
    if !matches!((start,end),(Some(a),Some(b)) if a <= b) {
        return Err(Error::Time);
    }
    Ok(())
}

fn metric(data: &[u8], items: &mut usize) -> Result<(), Error> {
    let (mut named, mut selected) = (false, false);
    let start = *items;
    fields(data, &[12], |tag, v| match tag {
        1 => {
            named = !v.text()?.is_empty();
            Ok(())
        }
        2 | 3 => v.text().map(drop),
        5 | 7 | 9..=11 if !selected => {
            selected = true;
            fields(v.bytes()?, &[1], |k, f| match k {
                1 => {
                    point(tag, f.bytes()?)?;
                    count(items, 1)
                }
                2 if matches!(tag, 7 | 9 | 10) => require(f.int()? <= 2),
                3 if tag == 7 => require(f.int()? <= 1),
                _ => Err(Error::Protobuf),
            })
        }
        12 => attr(v.bytes()?, 0),
        _ => Err(Error::Protobuf),
    })?;
    require(named && start != *items)
}

fn exemplar(data: &[u8]) -> Result<(), Error> {
    let mut value = false;
    fields(data, &[7], |tag, v| match tag {
        2 => v.fixed().map(drop),
        3 | 6 if !value => {
            value = true;
            v.fixed().map(drop)
        }
        4 => v.id(&[8]),
        5 => v.id(&[16]),
        7 => attr(v.bytes()?, 0),
        _ => Err(Error::Protobuf),
    })?;
    require(value)
}

fn point(kind: u32, data: &[u8]) -> Result<(), Error> {
    let repeated: &[u32] = match kind {
        5 | 7 => &[5, 7],
        9 => &[6, 7, 8, 9],
        10 => &[1, 11],
        _ => &[6, 7],
    };
    let (mut start, mut end, mut value, mut flags) = (0, None, false, 0);
    let mut histogram = Histogram::default();
    fields(data, repeated, |tag, v| {
        match (kind, tag) {
            (_, 2) => start = v.fixed()?,
            (_, 3) => end = Some(v.fixed()?),
            (5 | 7, 4 | 6) if !value => {
                v.fixed()?;
                value = true;
            }
            (5 | 7, 5) | (9, 8) | (10, 11) => exemplar(v.bytes()?)?,
            (5 | 7 | 11, 7) | (9, 9) | (10, 1) => attr(v.bytes()?, 0)?,
            (5 | 7 | 11, 8) | (9 | 10, 10) => {
                u32_field(v)?;
                flags = v.int()?;
            }
            (9 | 10, 4) => histogram.count = v.fixed()?,
            (10, 7) => histogram.add(v.fixed()?)?,
            (11, 4) | (9..=11, 5) | (9, 11 | 12) | (10, 12..=14) => {
                v.fixed()?;
            }
            (9, 6 | 7) => histogram.fixed(v, tag == 6)?,
            (10, 6) => u32_field(v)?,
            (10, 8 | 9) => fields(v.bytes()?, &[2], |k, f| match k {
                1 => u32_field(f),
                2 => histogram.variable(f),
                _ => Err(Error::Protobuf),
            })?,
            (11, 6) => fields(v.bytes()?, &[], |k, f| match k {
                1 | 2 => f.fixed().map(drop),
                _ => Err(Error::Protobuf),
            })?,
            _ => return Err(Error::Protobuf),
        }
        Ok(())
    })?;
    if end.is_none_or(|t| t == 0 || t < start) {
        return Err(Error::Time);
    }
    if kind == 9 && (histogram.buckets != 0 || histogram.bounds != 0) {
        require(histogram.bounds.saturating_add(1) == histogram.buckets)?;
        require(histogram.sum == histogram.count)?;
    }
    if kind == 10 {
        require(histogram.sum == histogram.count)?;
    }
    require(!matches!(kind, 5 | 7) || value || flags & 1 == 1)
}

#[derive(Default)]
struct Histogram {
    count: u64,
    sum: u64,
    buckets: usize,
    bounds: usize,
    previous: Option<f64>,
}

impl Histogram {
    fn add(&mut self, n: u64) -> Result<(), Error> {
        self.sum = self.sum.checked_add(n).ok_or(Error::Limit)?;
        self.buckets = self.buckets.saturating_add(1);
        Ok(())
    }

    fn observe(&mut self, n: u64, bucket: bool) -> Result<(), Error> {
        if bucket {
            return self.add(n);
        }
        let bound = f64::from_bits(n);
        require(bound.is_finite() && self.previous.is_none_or(|prior| prior < bound))?;
        self.previous = Some(bound);
        self.bounds = self.bounds.saturating_add(1);
        Ok(())
    }

    fn fixed(&mut self, field: Field<'_>, bucket: bool) -> Result<(), Error> {
        if let Field::Fixed64(n) = field {
            return self.observe(n, bucket);
        }
        let mut bytes = field.bytes()?;
        while !bytes.is_empty() {
            self.observe(bytes.try_get_u64_le().map_err(|_| Error::Protobuf)?, bucket)?;
        }
        Ok(())
    }

    fn variable(&mut self, field: Field<'_>) -> Result<(), Error> {
        if let Field::Varint(n) = field {
            return self.add(n);
        }
        let mut bytes = field.bytes()?;
        while !bytes.is_empty() {
            self.add(encoding::decode_varint(&mut bytes).map_err(|_| Error::Protobuf)?)?;
        }
        Ok(())
    }
}
