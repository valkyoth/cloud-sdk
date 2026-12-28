//! Schema-checked XML for S3 and AWS Query envelopes.
//!
//! XML 1.0 UTF-8 only. A single optional default namespace is bound at the
//! root. No DTDs, custom entities, comments, processing instructions, mixed
//! content, prefixed names or service-specific attributes are admitted.
//! Only explicitly declared list fields may repeat.
//!
//! ```
//! use cloud_sdk_scaleway::wire::xml::{Field, Item, Limits, Schema, Slot};
//!
//! let fields = [Field::text("Key")];
//! let limits = Limits { max_bytes: 128, max_elements: 2, max_depth: 2, max_text_bytes: 32 };
//! let schema = Schema::new(Field::record("Object", &fields), None, limits)?;
//! let items = [Item::Start("Object"), Item::Text("Key", "a&b"), Item::End];
//! let mut bytes = [0; 128];
//! let body = schema.body(&items)?.encode(&mut bytes)?;
//! assert_eq!(body.as_str()?, "<Object><Key>a&amp;b</Key></Object>");
//! let mut slots = [Slot::EMPTY; 2];
//! let object = schema.parse(body.as_bytes(), &mut slots)?;
//! let mut text = [0; 32];
//! let value = object.single("Key")?.and_then(|node| node.value())
//!     .ok_or(cloud_sdk_scaleway::wire::CodecError::InvalidXml)?;
//! assert_eq!(value.decode(&mut text)?.as_str()?, "a&b");
//! # Ok::<(), cloud_sdk_scaleway::wire::CodecError>(())
//! ```

mod read;
mod schema;
mod text;
mod write;

use super::{CodecError, Encoded};
use core::fmt;

pub use read::{Children, Element, Slot};
pub use schema::{Field, Occurs};
pub use text::Value;
pub use write::{Body, Item};

/// Hard stack bound, independently of the caller's document limits.
pub const MAX_DEPTH: usize = 32;

/// Buffered XML ceiling, also keeping tokenizer positions in the u32 domain.
pub const MAX_DOCUMENT_BYTES: usize = cloud_sdk::operation::LARGE_BODY_BYTES;

/// Bounds for a single XML document.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Limits {
    /// Maximum wire bytes, including the declaration and whitespace, capped
    /// at [MAX_DOCUMENT_BYTES].
    pub max_bytes: usize,
    /// Maximum element count, including empty elements and the root.
    pub max_elements: usize,
    /// Maximum depth counting the root as one, capped at [MAX_DEPTH].
    pub max_depth: usize,
    /// Maximum decoded UTF-8 bytes in any one leaf.
    pub max_text_bytes: usize,
}

/// Operation-selected XML root, exact default namespace and budgets.
#[derive(Clone, Copy)]
pub struct Schema<'a> {
    root: Field<'a>,
    namespace: Option<&'a str>,
    limits: Limits,
}

impl<'a> Schema<'a> {
    /// Bind an operation's root and namespace. `None` requires no namespace
    /// declaration. An explicitly empty namespace is not accepted.
    pub fn new(
        root: Field<'a>,
        namespace: Option<&'a str>,
        mut limits: Limits,
    ) -> Result<Self, CodecError> {
        if root.occurs != Occurs::Required || !schema::valid_name(root.name) {
            return Err(CodecError::XmlBinding);
        }
        if let Some(uri) = namespace
            && (uri.is_empty()
                || uri.len() > 512
                || matches!(
                    uri,
                    "http://www.w3.org/XML/1998/namespace" | "http://www.w3.org/2000/xmlns/"
                )
                || !uri.bytes().all(|b| {
                    b.is_ascii_graphic() && !matches!(b, b'<' | b'>' | b'&' | b'"' | b'\'')
                }))
        {
            return Err(CodecError::XmlBinding);
        }
        limits.max_bytes = limits.max_bytes.min(MAX_DOCUMENT_BYTES);
        Ok(Self {
            root,
            namespace,
            limits,
        })
    }

    /// Validate the complete document before releasing the root. Supply one
    /// [Slot] per element; slots contain references into `input`, not text copies.
    pub fn parse<'i, 's>(
        self,
        input: &'i [u8],
        slots: &'s mut [Slot<'i>],
    ) -> Result<Element<'s, 'i>, CodecError> {
        read::parse(self, input, slots)
    }

    /// Validate an ordered sequence including the root and measure its exact
    /// escaped length. Use [Body::encode] to commit it to caller storage.
    pub fn body(self, items: &'a [Item<'a>]) -> Result<Body<'a>, CodecError> {
        Body::new(self, items)
    }
}

impl fmt::Debug for Schema<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Schema([redacted])")
    }
}
