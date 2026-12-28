use super::{Error, Field, count, encoding, fields, require};
use crate::ingestion::{
    MAX_LINE_BYTES,
    push::{label, name},
};

fn pair(bytes: &[u8], metric: bool) -> Result<&str, Error> {
    let (mut key, mut value) = ("", "");
    fields(bytes, &[], |tag, field| {
        match tag {
            1 => key = field.text()?,
            2 => value = field.text()?,
            _ => return Err(Error::Protobuf),
        }
        Ok(())
    })?;
    label(key, value, metric)?;
    Ok(key)
}

pub(super) fn metadata(bytes: &[u8]) -> Result<(), Error> {
    let mut metric = false;
    fields(bytes, &[], |tag, field| match tag {
        1 => require(field.int()? <= 7),
        2 => {
            metric = name(field.text()?, true);
            Ok(())
        }
        4 | 5 => require(field.text()?.len() <= 1024),
        _ => Err(Error::Protobuf),
    })?;
    require(metric)
}

pub(super) fn series(bytes: &[u8], items: &mut usize) -> Result<(), Error> {
    let start = *items;
    let (mut last, mut metric, mut labels) = ("", false, 0_usize);
    let mut timestamp = None;
    fields(bytes, &[1, 2, 3, 4], |tag, field| {
        let data = field.bytes()?;
        match tag {
            1 => {
                let key = pair(data, true)?;
                labels = labels.saturating_add(1);
                if key <= last || labels > 65 {
                    return Err(Error::Label);
                }
                metric |= key == "__name__";
                last = key;
            }
            2 | 4 => {
                let mut time = 0;
                if tag == 2 {
                    fields(data, &[], |key, value| match key {
                        1 => value.fixed().map(drop),
                        2 => {
                            time = value.int()?.cast_signed();
                            Ok(())
                        }
                        _ => Err(Error::Protobuf),
                    })?;
                } else {
                    time = histogram(data)?;
                }
                if timestamp.is_some_and(|prior| time <= prior) {
                    return Err(Error::Time);
                }
                timestamp = Some(time);
                count(items, 1)?;
            }
            3 => fields(data, &[1], |key, value| match key {
                1 => pair(value.bytes()?, false).map(drop),
                2 => value.fixed().map(drop),
                3 => value.int().map(drop),
                _ => Err(Error::Protobuf),
            })?,
            _ => return Err(Error::Protobuf),
        }
        Ok(())
    })?;
    if !metric {
        return Err(Error::Label);
    }
    require(*items != start)
}

pub(super) fn packed_varints(field: Field<'_>) -> Result<(), Error> {
    if matches!(field, Field::Varint(_)) {
        return Ok(());
    }
    let mut data = field.bytes()?;
    while !data.is_empty() {
        encoding::decode_varint(&mut data).map_err(|_| Error::Protobuf)?;
    }
    Ok(())
}

pub(super) fn packed_64(field: Field<'_>) -> Result<(), Error> {
    if matches!(field, Field::Fixed64(_)) {
        return Ok(());
    }
    require(field.bytes()?.len().is_multiple_of(8))
}

fn histogram(data: &[u8]) -> Result<i64, Error> {
    let mut time = 0;
    let (mut total, mut zeros) = (false, false);
    fields(data, &[8, 9, 10, 11, 12, 13, 16], |tag, value| {
        if matches!(tag, 1 | 2) && core::mem::replace(&mut total, true)
            || matches!(tag, 6 | 7) && core::mem::replace(&mut zeros, true)
        {
            return Err(Error::Protobuf);
        }
        match tag {
            1 | 4 | 6 | 14 => value.int().map(drop),
            2 | 3 | 5 | 7 => value.fixed().map(drop),
            8 | 11 => fields(value.bytes()?, &[], |key, v| match key {
                1 | 2 => require(v.int()? <= u64::from(u32::MAX)),
                _ => Err(Error::Protobuf),
            }),
            9 | 12 => packed_varints(value),
            10 | 13 | 16 => packed_64(value),
            15 => {
                time = value.int()?.cast_signed();
                Ok(())
            }
            _ => Err(Error::Protobuf),
        }
    })?;
    require(total)?;
    Ok(time)
}

pub(super) fn stream(data: &[u8], items: &mut usize) -> Result<(), Error> {
    let (mut named, start) = (false, *items);
    fields(data, &[2], |tag, v| {
        match tag {
            1 => {
                selector(v.text()?)?;
                named = true;
            }
            2 => {
                entry(v.bytes()?)?;
                count(items, 1)?;
            }
            3 if v.int()? == 0 => {}
            _ => return Err(Error::Protobuf),
        }
        Ok(())
    })?;
    require(named && start != *items)
}

fn entry(data: &[u8]) -> Result<(), Error> {
    let mut stamp = false;
    let mut metadata = 0_usize;
    fields(data, &[3], |tag, v| {
        match tag {
            1 => {
                let (mut seconds, mut nanos) = (0_u64, 0_u64);
                fields(v.bytes()?, &[], |key, n| {
                    match key {
                        1 => seconds = n.int()?,
                        2 => nanos = n.int()?,
                        _ => return Err(Error::Protobuf),
                    }
                    Ok(())
                })?;
                let ns = seconds.saturating_mul(1_000_000_000).saturating_add(nanos);
                if nanos >= 1_000_000_000 || ns > i64::MAX.unsigned_abs() {
                    return Err(Error::Time);
                }
                stamp = true;
            }
            2 => {
                if v.text()?.len() > MAX_LINE_BYTES {
                    return Err(Error::Limit);
                }
            }
            3 => {
                metadata = metadata.saturating_add(1);
                if metadata > 128 {
                    return Err(Error::Limit);
                }
                pair(v.bytes()?, false)?;
            }
            _ => return Err(Error::Protobuf),
        }
        Ok(())
    })?;
    require(stamp)
}

// Only a canonical stream selector, never matchers, regex or a LogQL query.
fn selector(text: &str) -> Result<(), Error> {
    let mut rest = text
        .strip_prefix('{')
        .and_then(|s| s.strip_suffix('}'))
        .ok_or(Error::Label)?;
    let mut prior = "";
    for _ in 0..15 {
        let (key, quoted) = rest
            .trim_start_matches(' ')
            .split_once("=\"")
            .ok_or(Error::Label)?;
        if !name(key, false) || prior >= key {
            return Err(Error::Label);
        }
        prior = key;
        let mut chars = quoted.chars();
        let mut len = 0_usize;
        loop {
            let b = chars.next().ok_or(Error::Label)?;
            if b == '"' {
                break;
            }
            if b == '\\' && !matches!(chars.next(), Some('"' | '\\' | 'r' | 't' | 'n'))
                || b.is_ascii_control()
            {
                return Err(Error::Label);
            }
            len = len.saturating_add(b.len_utf8());
        }
        if !(1..=2048).contains(&len) {
            return Err(Error::Label);
        }
        rest = chars.as_str();
        if rest.is_empty() {
            return Ok(());
        }
        rest = rest.strip_prefix(',').ok_or(Error::Label)?;
    }
    Err(Error::Label)
}
