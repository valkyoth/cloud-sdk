use alloc::{string::String, vec::Vec};

use cloud_sdk::incremental_json::{
    IncrementalJsonDecoder, IncrementalJsonError, IncrementalJsonEvent as Event,
    IncrementalJsonLimits, IncrementalJsonProgress, IncrementalJsonVisitor, VisitControl,
};

use super::{
    Code, Descriptor, DescriptorRole as Role, Error, MAX_DESCRIPTORS, ManifestType,
    manifest::{PendingDescriptor, Platform},
};

pub(super) fn manifest(kind: ManifestType, bytes: &[u8]) -> Result<Vec<Descriptor>, Error> {
    let reader = Reader::decode(Some(kind), bytes)?;
    if !reader.schema || !reader.collection || (!kind.is_index() && !reader.config) {
        return Err(Error::Manifest);
    }
    Ok(reader.descriptors)
}

pub(super) fn first_code(bytes: &[u8]) -> Option<Code> {
    Reader::decode(None, bytes).ok()?.code
}

// Only fields selected by their complete container context have semantics.
// The neutral decoder still checks duplicate keys and bounds in ignored data.
#[derive(Clone, Copy, Default)]
enum Slot {
    Root,
    Schema,
    Media,
    List(Role),
    Descriptor(Role),
    DescriptorMedia,
    Size,
    Digest,
    Urls,
    Url,
    Platform,
    Architecture,
    Os,
    Variant,
    Errors,
    Error,
    Code,
    #[default]
    Ignore,
}

#[derive(Default)]
struct Reader {
    kind: Option<ManifestType>,
    stack: Vec<Slot>,
    next: Slot,
    text: String,
    descriptors: Vec<Descriptor>,
    pending: PendingDescriptor,
    schema: bool,
    collection: bool,
    config: bool,
    code: Option<Code>,
    entry_has_code: bool,
}

impl Reader {
    fn decode(kind: Option<ManifestType>, bytes: &[u8]) -> Result<Self, Error> {
        let limits = IncrementalJsonLimits::DEFAULT
            .with_depth(32)
            .map_err(|_| Error::Limit)?;
        let mut reader = Self {
            kind,
            next: Slot::Root,
            ..Self::default()
        };
        reader
            .stack
            .try_reserve_exact(limits.depth())
            .map_err(|_| Error::Limit)?;
        let mut decoder = IncrementalJsonDecoder::with_limits(limits);
        let invalid =
            |e: IncrementalJsonError<Error>| e.into_visitor_error().unwrap_or(Error::Manifest);
        decoder.push(bytes, &mut reader).map_err(invalid)?;
        if decoder.finish(&mut reader).map_err(invalid)? != IncrementalJsonProgress::Complete {
            return Err(Error::Manifest);
        }
        Ok(reader)
    }

    fn key(&self, key: &str) -> Result<Slot, Error> {
        use Slot::*;
        let frame = self.stack.last().copied().ok_or(super::Error::Manifest)?;
        Ok(match (frame, key) {
            (Root, _) if self.kind.is_none() => {
                if key == "errors" {
                    Errors
                } else {
                    Ignore
                }
            }
            (Root, "schemaVersion") => Schema,
            (Root, "mediaType") => Media,
            (Root, "subject") => Descriptor(Role::Subject),
            (Root, "manifests") if self.kind.is_some_and(ManifestType::is_index) => {
                List(Role::Child)
            }
            (Root, "config") if !self.kind.is_some_and(ManifestType::is_index) => {
                Descriptor(Role::Config)
            }
            (Root, "layers") if !self.kind.is_some_and(ManifestType::is_index) => List(Role::Layer),
            (Root, "manifests" | "layers" | "config") => return Err(super::Error::Manifest),
            (Descriptor(_), "mediaType") => DescriptorMedia,
            (Descriptor(_), "digest") => Digest,
            (Descriptor(_), "size") => Size,
            (Descriptor(_), "urls") => Urls,
            (Descriptor(Role::Child), "platform") => Platform,
            (Platform, "architecture") => Architecture,
            (Platform, "os") => Os,
            (Platform, "variant") => Variant,
            (Error, "code") => Code,
            _ => Ignore,
        })
    }

    fn slot(&self) -> Slot {
        match self.stack.last() {
            Some(Slot::List(role)) => Slot::Descriptor(*role),
            Some(Slot::Urls) => Slot::Url,
            Some(Slot::Errors) => Slot::Error,
            _ => self.next,
        }
    }

    fn open(&mut self, array: bool) -> Result<(), Error> {
        let slot = self.slot();
        match (slot, array) {
            (Slot::Ignore, _) | (Slot::Root, false) | (Slot::Urls | Slot::Errors, true) => {}
            (Slot::List(_), true) => self.collection = true,
            (Slot::Descriptor(_), false) if self.descriptors.len() < MAX_DESCRIPTORS => {}
            (Slot::Descriptor(_), false) => return Err(Error::Limit),
            (Slot::Platform, false) => self.pending.platform = Some(Platform::default()),
            (Slot::Error, false) => self.entry_has_code = false,
            _ => return Err(Error::Manifest),
        }
        self.stack.push(slot);
        self.next = Slot::Ignore;
        Ok(())
    }

    fn close(&mut self) -> Result<(), Error> {
        match self.stack.pop().ok_or(Error::Manifest)? {
            Slot::Descriptor(role) => {
                let item = core::mem::take(&mut self.pending).finish(role)?;
                self.config |= role == Role::Config;
                self.descriptors.try_reserve(1).map_err(|_| Error::Limit)?;
                self.descriptors.push(item);
            }
            Slot::Error if !self.entry_has_code => return Err(Error::Manifest),
            _ => {}
        }
        self.next = Slot::Ignore;
        Ok(())
    }

    fn fragment(&mut self, value: &str) -> Result<(), Error> {
        if matches!(self.slot(), Slot::Ignore | Slot::Url) {
            return Ok(());
        }
        if self.text.len().saturating_add(value.len()) > 256 {
            return Err(Error::Limit);
        }
        self.text
            .try_reserve(value.len())
            .map_err(|_| Error::Limit)?;
        self.text.push_str(value);
        Ok(())
    }

    fn string(&mut self) -> Result<(), Error> {
        let value = core::mem::take(&mut self.text);
        match self.slot() {
            Slot::Media => {
                if self.kind.is_none_or(|kind| value != kind.as_str()) {
                    return Err(Error::Media);
                }
            }
            Slot::Digest => self.pending.digest = Some(value.parse()?),
            Slot::DescriptorMedia => self.pending.media = Some(value),
            Slot::Url => self.pending.urls = true,
            field @ (Slot::Architecture | Slot::Os | Slot::Variant) => {
                let platform = self.pending.platform.as_mut().ok_or(Error::Manifest)?;
                match field {
                    Slot::Architecture => platform.architecture = value,
                    Slot::Os => platform.os = value,
                    _ => platform.variant = Some(value),
                }
            }
            Slot::Code => {
                let code = Code::parse(&value).ok_or(Error::Manifest)?;
                self.code.get_or_insert(code);
                self.entry_has_code = true;
            }
            Slot::Ignore => {}
            _ => return Err(Error::Manifest),
        }
        Ok(())
    }
}

impl IncrementalJsonVisitor for Reader {
    type Error = Error;

    fn visit(&mut self, event: Event<'_>) -> Result<VisitControl, Error> {
        match event {
            Event::Key(name) => self.next = self.key(name)?,
            Event::StartObject => self.open(false)?,
            Event::StartArray => self.open(true)?,
            Event::EndObject | Event::EndArray => self.close()?,
            Event::StringStart => {}
            Event::StringFragment(value) => self.fragment(value)?,
            Event::StringEnd => self.string()?,
            Event::Number("2") if matches!(self.slot(), Slot::Schema) => self.schema = true,
            Event::Number(value) if matches!(self.slot(), Slot::Size) => {
                self.pending.size = Some(value.parse().map_err(|_| Error::Size)?);
            }
            _ if matches!(self.slot(), Slot::Ignore) => {}
            _ => return Err(Error::Manifest),
        }
        Ok(VisitControl::Continue)
    }
}
