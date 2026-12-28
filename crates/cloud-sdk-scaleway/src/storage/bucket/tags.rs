use super::{Action, DELETED, Document, Error, Intent, OK, Request, Result, Storage, Text, xml};
use crate::wire::xml::{Field, Occurs};
use alloc::vec::Vec;

/// S3 tag. Keys are unique within each tag set.
#[derive(Debug, Eq, PartialEq)]
pub struct Tag {
    /// Key (1..128 characters; reserved prefixes are not mutable).
    pub key: Text,
    /// Value (up to 256 characters, including the empty string).
    pub value: Text,
}

impl Tag {
    /// Validate and take a protected copy.
    pub fn new(key: &str, value: &str) -> Result<Self> {
        let tag = Self {
            key: Text::new(key)?,
            value: Text::new(value)?,
        };
        validate(core::slice::from_ref(&tag), 1)?;
        Ok(tag)
    }
}

pub(in crate::storage) const PAIR: &[Field<'_>] = &[Field::text("Key"), Field::text("Value")];
const TAGS: Field<'_> = Field::record(
    "Tagging",
    &[Field::record(
        "TagSet",
        &[Field::record("Tag", PAIR).occurs(Occurs::Repeated)],
    )],
);

pub(in crate::storage) fn validate(tags: &[Tag], max: usize) -> Result<()> {
    if tags.len() > max {
        return Err(Error::Limit);
    }
    for (i, t) in tags.iter().enumerate() {
        let key = t.key.as_str();
        let value = t.value.as_str();
        if !(1..=128).contains(&key.chars().count())
            || value.chars().count() > 256
            || key.get(..4).is_some_and(|s| s.eq_ignore_ascii_case("aws:"))
            || key.chars().chain(value.chars()).any(char::is_control)
            || tags.iter().take(i).any(|p| p.key == t.key)
        {
            return Err(Error::Input);
        }
    }
    Ok(())
}

pub(in crate::storage) fn read(node: xml::Node<'_, '_>) -> Result<Tag> {
    Ok(Tag {
        key: xml::required(node, "Key")?,
        value: xml::required(node, "Value")?,
    })
}

pub(in crate::storage) fn decode(payload: &[u8], max: usize) -> Result<Vec<Tag>> {
    xml::document(payload, TAGS, |root| {
        let tags = xml::many(xml::child(root, "TagSet")?, "Tag", max, read)?;
        validate(&tags, max).map_err(|_| Error::Response)?;
        Ok(tags)
    })
}

pub(in crate::storage) fn write(doc: &mut Document, tags: &[Tag]) -> Result<()> {
    for tag in tags {
        doc.start("Tag")?;
        doc.leaf("Key", tag.key.as_str())?;
        doc.leaf("Value", tag.value.as_str())?;
        doc.end()?;
    }
    Ok(())
}

pub(in crate::storage) fn encode(tags: &[Tag], max: usize) -> Result<Text> {
    validate(tags, max)?;
    if tags.is_empty() {
        return Err(Error::Input);
    }
    let mut doc = Document::new("Tagging")?;
    doc.start("TagSet")?;
    write(&mut doc, tags)?;
    doc.end()?;
    doc.finish(TAGS)
}

impl<'a> Storage<'a> {
    /// Retrieve a bounded bucket tag set.
    pub fn get_bucket_tagging(self) -> Result<Request<'a, Vec<Tag>>> {
        self.plan(Action::GetBucketTagging, Intent::Read, None, OK, 128 * 1024)?
            .finish(|_, r| decode(r.body(), 50))
    }

    /// Replace the entire tag set, not just individual matching keys.
    pub fn put_bucket_tagging(self, tags: &[Tag]) -> Result<Request<'a, ()>> {
        let mut data = self.plan(Action::PutBucketTagging, Intent::Write, None, OK, 0)?;
        data.document("application/xml", encode(tags, 50)?)?;
        data.empty()
    }

    /// Remove all tags, never the bucket.
    pub fn delete_bucket_tagging(self) -> Result<Request<'a, ()>> {
        self.plan(
            Action::DeleteBucketTagging,
            Intent::Destroy,
            None,
            DELETED,
            0,
        )?
        .empty()
    }
}
