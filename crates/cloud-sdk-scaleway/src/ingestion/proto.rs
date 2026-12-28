//! Borrowed fields only. Prost owns protobuf framing and numeric decoding.
//! Message-specific visitors enforce types, repetition, depth and item counts.
use super::{Error, Format, batch::count};
use prost::{
    bytes::Buf,
    encoding::{self, WireType},
};

mod otlp;
mod push;

#[derive(Clone, Copy)]
pub(super) enum Field<'a> {
    Varint(u64),
    Fixed64(u64),
    Fixed32,
    Bytes(&'a [u8]),
}

impl<'a> Field<'a> {
    pub fn bytes(self) -> Result<&'a [u8], Error> {
        if let Self::Bytes(b) = self {
            Ok(b)
        } else {
            Err(Error::Protobuf)
        }
    }
    pub fn text(self) -> Result<&'a str, Error> {
        core::str::from_utf8(self.bytes()?).map_err(|_| Error::Protobuf)
    }
    pub fn int(self) -> Result<u64, Error> {
        if let Self::Varint(n) = self {
            Ok(n)
        } else {
            Err(Error::Protobuf)
        }
    }
    fn fixed(self) -> Result<u64, Error> {
        if let Self::Fixed64(n) = self {
            Ok(n)
        } else {
            Err(Error::Protobuf)
        }
    }
    fn id(self, sizes: &[usize]) -> Result<(), Error> {
        let bytes = self.bytes()?;
        require(sizes.contains(&bytes.len()) && bytes.iter().any(|b| *b != 0))
    }
}

fn require(condition: bool) -> Result<(), Error> {
    condition.then_some(()).ok_or(Error::Schema)
}

pub(super) fn fields<'a>(
    mut input: &'a [u8],
    repeated: &[u32],
    mut visit: impl FnMut(u32, Field<'a>) -> Result<(), Error>,
) -> Result<(), Error> {
    let mut seen = 0_u64;
    while !input.is_empty() {
        let (tag, kind) = encoding::decode_key(&mut input).map_err(|_| Error::Protobuf)?;
        let bit = 1_u64.checked_shl(tag).ok_or(Error::Protobuf)?;
        if seen & bit != 0 && !repeated.contains(&tag) {
            return Err(Error::Protobuf);
        }
        seen |= bit;
        let field = match kind {
            WireType::LengthDelimited => {
                let n =
                    encoding::decode_length_delimiter(&mut input).map_err(|_| Error::Protobuf)?;
                let (data, rest) = input.split_at_checked(n).ok_or(Error::Protobuf)?;
                input = rest;
                Field::Bytes(data)
            }
            WireType::Varint => {
                Field::Varint(encoding::decode_varint(&mut input).map_err(|_| Error::Protobuf)?)
            }
            WireType::SixtyFourBit => {
                Field::Fixed64(input.try_get_u64_le().map_err(|_| Error::Protobuf)?)
            }
            WireType::ThirtyTwoBit => {
                input.try_get_u32_le().map_err(|_| Error::Protobuf)?;
                Field::Fixed32
            }
            _ => return Err(Error::Protobuf),
        };
        visit(tag, field)?;
    }
    Ok(())
}

pub(super) fn validate(format: Format, input: &[u8]) -> Result<usize, Error> {
    let mut items = 0;
    fields(input, &[1, 3], |tag, field| {
        let data = field.bytes()?;
        match (format, tag) {
            (Format::Otlp(signal, ..), 1) => otlp::resource(signal, data, &mut items),
            (Format::RemoteWrite, 1) => push::series(data, &mut items),
            (Format::RemoteWrite, 3) => push::metadata(data),
            (Format::LokiProtobuf, 1) => push::stream(data, &mut items),
            (Format::Zipkin(..), 1) => {
                zipkin(data)?;
                count(&mut items, 1)
            }
            _ => Err(Error::Protobuf),
        }
    })?;
    Ok(items)
}

fn zipkin(bytes: &[u8]) -> Result<(), Error> {
    let mut trace = false;
    let mut span = false;
    fields(bytes, &[10, 11], |tag, field| {
        match tag {
            1 => {
                field.id(&[8, 16])?;
                trace = true;
            }
            2 => field.id(&[8])?,
            3 => {
                field.id(&[8])?;
                span = true;
            }
            4 => require(field.int()? <= 4)?,
            5 => {
                field.text()?;
            }
            6 => {
                field.fixed()?;
            }
            7 => {
                field.int()?;
            }
            8 | 9 => fields(field.bytes()?, &[], |key, val| match key {
                1 => val.text().map(drop),
                2 => require(val.bytes()?.len() == 4),
                3 => require(val.bytes()?.len() == 16),
                4 => require(val.int()? <= 65535),
                _ => Err(Error::Protobuf),
            })?,
            10 | 11 => fields(field.bytes()?, &[], |key, val| match (tag, key) {
                (10, 1) => val.fixed().map(drop),
                (_, 1 | 2) => val.text().map(drop),
                _ => Err(Error::Protobuf),
            })?,
            12 | 13 => require(field.int()? <= 1)?,
            _ => return Err(Error::Protobuf),
        }
        Ok(())
    })?;
    require(trace && span)
}
