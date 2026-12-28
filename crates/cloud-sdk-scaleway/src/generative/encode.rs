use super::{Error, Field};
use cloud_sdk::buffer::SnapshotEncoder;
use core::fmt::{self, Write};

pub(super) type Writer<'a> = SnapshotEncoder<'a, Error>;

pub(super) trait Encode {
    fn write(&self, out: &mut Writer<'_>) -> Result<(), Error>;
}

impl Encode for str {
    fn write(&self, out: &mut Writer<'_>) -> Result<(), Error> {
        out.json_string(self)
    }
}

impl<T: Encode + ?Sized> Encode for &T {
    fn write(&self, out: &mut Writer<'_>) -> Result<(), Error> {
        (*self).write(out)
    }
}

impl Encode for bool {
    fn write(&self, out: &mut Writer<'_>) -> Result<(), Error> {
        out.string(if *self { "true" } else { "false" })
    }
}

pub(super) struct Decimal<'a, 'b>(pub(super) &'a mut Writer<'b>);

impl Write for Decimal<'_, '_> {
    fn write_str(&mut self, value: &str) -> fmt::Result {
        self.0.string(value).map_err(|_| fmt::Error)
    }
}

macro_rules! number {
    ($($kind:ty),+) => {$(
        impl Encode for $kind {
            fn write(&self, out: &mut Writer<'_>) -> Result<(),Error> {
                write!(Decimal(out), "{self}").map_err(|_|Error::Limit)
            }
        }
    )+};
}
number!(i64, i8, u32, u8);

impl Encode for f64 {
    fn write(&self, out: &mut Writer<'_>) -> Result<(), Error> {
        if !self.is_finite() {
            return Err(Error::Input);
        }
        write!(Decimal(out), "{self:?}").map_err(|_| Error::Limit)
    }
}

impl<T: Encode> Encode for [T] {
    fn write(&self, out: &mut Writer<'_>) -> Result<(), Error> {
        array(out, self, |v, w| v.write(w))
    }
}

pub(super) fn array<T>(
    out: &mut Writer<'_>,
    items: &[T],
    mut element: impl FnMut(&T, &mut Writer<'_>) -> Result<(), Error>,
) -> Result<(), Error> {
    out.byte(b'[')?;
    for (pos, value) in items.iter().enumerate() {
        if pos != 0 {
            out.byte(b',')?;
        }
        element(value, out)?;
    }
    out.byte(b']')
}

pub(super) struct Object<'a, 'b> {
    out: &'a mut Writer<'b>,
    first: bool,
}

pub(super) fn object(
    out: &mut Writer<'_>,
    body: impl FnOnce(&mut Object<'_, '_>) -> Result<(), Error>,
) -> Result<(), Error> {
    out.byte(b'{')?;
    body(&mut Object { out, first: true })?;
    out.byte(b'}')
}

impl Object<'_, '_> {
    pub(super) fn value(
        &mut self,
        name: &str,
        f: impl FnOnce(&mut Writer<'_>) -> Result<(), Error>,
    ) -> Result<(), Error> {
        if !self.first {
            self.out.byte(b',')?;
        }
        self.first = false;
        self.out.json_string(name)?;
        self.out.byte(b':')?;
        f(self.out)
    }

    pub(super) fn put(&mut self, key: &str, v: impl Encode) -> Result<(), Error> {
        self.value(key, |out| v.write(out))
    }

    pub(super) fn optional(&mut self, key: &str, v: Option<impl Encode>) -> Result<(), Error> {
        if let Some(value) = v {
            self.put(key, value)?;
        }
        Ok(())
    }

    pub(super) fn field(&mut self, key: &str, v: Field<impl Encode>) -> Result<(), Error> {
        match v {
            Field::Absent => Ok(()),
            Field::Null => self.value(key, |out| out.string("null")),
            Field::Value(value) => self.put(key, value),
        }
    }

    pub(super) fn nested(
        &mut self,
        key: &str,
        body: impl FnOnce(&mut Object<'_, '_>) -> Result<(), Error>,
    ) -> Result<(), Error> {
        self.value(key, |out| object(out, body))
    }
}
