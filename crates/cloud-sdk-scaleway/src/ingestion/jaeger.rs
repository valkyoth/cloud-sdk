//! Schema check for an already serialized jaeger.thrift Batch. Not a
//! general-purpose Thrift engine: no message headers, RPC or generic skip.
use super::{Error, MAX_ITEMS};
use prost::bytes::Buf;

const BOOL: u8 = 2;
const DOUBLE: u8 = 4;
const I32: u8 = 8;
const I64: u8 = 10;
const BINARY: u8 = 11;
const STRUCT: u8 = 12;
const LIST: u8 = 15;

#[derive(Clone, Copy)]
enum Record {
    Batch,
    Process,
    Span,
    Tag,
    Log,
    Reference,
    Stats,
}

impl Record {
    // IDL fields in numerical order, plus a bit mask of required fields.
    fn declaration(self) -> (&'static [u8], u16) {
        match self {
            Self::Batch => (&[STRUCT, LIST, I64, STRUCT], 0b11),
            Self::Process => (&[BINARY, LIST], 1),
            Self::Span => (
                &[I64, I64, I64, I64, BINARY, LIST, I32, I64, I64, LIST, LIST],
                0b111011111,
            ),
            Self::Tag => (&[BINARY, I32, BINARY, DOUBLE, BOOL, I64, BINARY], 0b11),
            Self::Log => (&[I64, LIST], 0b11),
            Self::Reference => (&[I32, I64, I64, I64], 0b1111),
            Self::Stats => (&[I64, I64, I64], 0b111),
        }
    }
}

pub(super) fn validate(mut data: &[u8]) -> Result<usize, Error> {
    let count = record(&mut data, Record::Batch)?;
    if !data.is_empty() {
        return Err(Error::Thrift);
    }
    Ok(count)
}

fn byte(input: &mut &[u8]) -> Result<u8, Error> {
    input.try_get_u8().map_err(|_| Error::Thrift)
}

fn size(input: &mut &[u8]) -> Result<usize, Error> {
    let len = input.try_get_i32().map_err(|_| Error::Thrift)?;
    usize::try_from(len).map_err(|_| Error::Thrift)
}

fn string(input: &mut &[u8], record: Record, id: u16) -> Result<(), Error> {
    let len = size(input)?;
    let (value, rest) = input.split_at_checked(len).ok_or(Error::Thrift)?;
    *input = rest;
    if !matches!((record, id), (Record::Tag, 7)) {
        let text = core::str::from_utf8(value).map_err(|_| Error::Thrift)?;
        if text.is_empty() && !matches!((record, id), (Record::Tag, 3)) {
            return Err(Error::Schema);
        }
    }
    Ok(())
}

fn record(data: &mut &[u8], kind: Record) -> Result<usize, Error> {
    use Record::*;
    let (types, required) = kind.declaration();
    let mut seen = 0_u16;
    let (mut spans, mut tag_type, mut trace) = (0, 0, false);
    loop {
        let wire = byte(data)?;
        if wire == 0 {
            break;
        }
        let id = data.try_get_u16().map_err(|_| Error::Thrift)?;
        let index = id.checked_sub(1).ok_or(Error::Thrift)?;
        if types.get(usize::from(index)) != Some(&wire) {
            return Err(Error::Thrift);
        }
        let bit = 1_u16.checked_shl(u32::from(index)).ok_or(Error::Thrift)?;
        if seen & bit != 0 {
            return Err(Error::Thrift);
        }
        seen |= bit;
        match wire {
            BINARY => string(data, kind, id)?,
            I64 | DOUBLE => {
                let value = data.try_get_i64().map_err(|_| Error::Thrift)?;
                match (kind, id) {
                    (Span, 1 | 2) | (Reference, 2 | 3) => trace |= value != 0,
                    (Span, 3) | (Reference, 4) if value == 0 => return Err(Error::Schema),
                    (Span, 8 | 9) | (Log, 1) if value < 0 => return Err(Error::Time),
                    _ => {}
                }
            }
            I32 => {
                let value = data.try_get_u32().map_err(|_| Error::Thrift)?;
                match kind {
                    Tag if value <= 4 => tag_type = value,
                    Reference if value <= 1 => {}
                    Span => {}
                    _ => return Err(Error::Thrift),
                }
            }
            BOOL if byte(data)? <= 1 => {}
            STRUCT => {
                record(data, if id == 1 { Process } else { Stats })?;
            }
            LIST => {
                if byte(data)? != STRUCT {
                    return Err(Error::Thrift);
                }
                let n = size(data)?;
                let nested = match (kind, id) {
                    (Batch, 2) => {
                        spans = n;
                        Span
                    }
                    (Span, 6) => Reference,
                    (Span, 11) => Log,
                    _ => Tag,
                };
                if n > MAX_ITEMS {
                    return Err(Error::Limit);
                }
                if n > data.len() {
                    return Err(Error::Thrift);
                }
                for _ in 0..n {
                    record(data, nested)?;
                }
            }
            _ => return Err(Error::Thrift),
        }
    }
    if (seen & required) != required {
        return Err(Error::Thrift);
    }
    if matches!(kind, Span | Reference) && !trace {
        return Err(Error::Schema);
    }
    if matches!(kind, Tag)
        && seen != (required | 4_u16.checked_shl(tag_type).ok_or(Error::Thrift)?)
    {
        return Err(Error::Thrift);
    }
    Ok(spans)
}
