use super::{Error, MAX_BATCH, Node, Protected, boolean, child, leaf, optional, push, required};
use crate::wire::xml::{Field, Occurs};
use alloc::vec::Vec;
use core::fmt;

/// One operation-specific batch input. IDs are local to the request.
pub struct Entry<'a, T> {
    /// Unique ASCII letters, digits, hyphens or underscores; 1..=80 bytes.
    pub id: &'a str,
    /// Typed message or receipt operation.
    pub value: T,
}

impl<T> fmt::Debug for Entry<'_, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Entry([redacted])")
    }
}

/// A checked individual failure. Neither sender nor receiver faults authorize
/// automatic replay of this or other entries.
#[derive(Debug)]
pub struct Failure {
    /// Whether the service attributed this failure to the sender.
    pub sender_fault: bool,
    /// Bounded service code.
    pub code: Protected,
    /// Optional error text, never emitted through Debug.
    pub message: Option<Protected>,
}

impl Failure {
    /// The same non-authoritative classification used for top-level service faults.
    #[must_use]
    pub fn kind(&self) -> super::FaultKind {
        super::FaultKind::classify(self.code.raw())
    }
}

/// Exclusive per-entry result of a successful batch envelope.
#[derive(Debug)]
pub enum Outcome<T> {
    /// The service reported success for this entry only.
    Success(T),
    /// The service reported an entry-specific error.
    Failed(Failure),
}

/// Exactly one result per input ID, in original request order.
#[derive(Debug)]
#[must_use = "inspect every entry; a successful HTTP status can contain failed entries"]
pub struct Batch<T> {
    results: Vec<(Protected, Outcome<T>)>,
}

impl<T> Batch<T> {
    /// Iterate over explicitly correlated IDs and per-entry outcomes.
    pub fn entries(&self) -> impl ExactSizeIterator<Item = (&str, &Outcome<T>)> {
        self.results.iter().map(|(id, result)| (id.raw(), result))
    }

    /// True only when every requested entry succeeded.
    #[must_use]
    pub fn all_succeeded(&self) -> bool {
        self.results
            .iter()
            .all(|(_, v)| matches!(v, Outcome::Success(_)))
    }

    /// Look up one result by its exact request ID.
    #[must_use]
    pub fn get(&self, id: &str) -> Option<&Outcome<T>> {
        self.entries()
            .find_map(|(name, result)| (name == id).then_some(result))
    }
}

pub(crate) const FAILURE: &[Field<'static>] = &[
    Field::text("Id"),
    Field::text("Code"),
    Field::text("SenderFault"),
    Field::text("Message").occurs(Occurs::Optional),
];

pub(crate) fn batch_ids<T>(entries: &[Entry<'_, T>]) -> Result<(), Error> {
    if entries.is_empty() || entries.len() > MAX_BATCH {
        return Err(Error::Limit);
    }
    for (i, entry) in entries.iter().enumerate() {
        let id = entry.id;
        if id.is_empty()
            || id.len() > 80
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        {
            return Err(Error::Invalid);
        }
        if entries.iter().take(i).any(|e| e.id == id) {
            return Err(Error::Duplicate);
        }
    }
    Ok(())
}

pub(crate) fn decode_batch<T, U>(
    entries: &[Entry<'_, T>],
    node: Node<'_, '_>,
    sqs_result: Option<&str>,
    success: impl Fn(&T, Node<'_, '_>) -> Result<U, Error>,
) -> Result<Batch<U>, Error> {
    let mut results: Vec<(Protected, Outcome<U>)> = Vec::new();
    let mut add = |item: Node<'_, '_>, failed: bool| {
        let id = required(item, "Id", 80)?;
        let expected = entries
            .iter()
            .find(|e| e.id == id.raw())
            .ok_or(Error::Mismatch)?;
        if results.iter().any(|(known, _)| known.raw() == id.raw()) {
            return Err(Error::Duplicate);
        }
        let outcome = if failed {
            Outcome::Failed(Failure {
                sender_fault: leaf(child(item, "SenderFault")?, 5, boolean)?,
                code: super::response::identifier(item, "Code")?,
                message: optional(item, "Message", 16_384)?,
            })
        } else {
            Outcome::Success(success(&expected.value, item)?)
        };
        push(&mut results, (id, outcome), MAX_BATCH)
    };
    for result in node.children() {
        match (sqs_result, result.name()) {
            (Some(tag), name) if name == tag => add(result, false)?,
            (Some(_), "BatchResultErrorEntry") => add(result, true)?,
            (None, "Successful" | "Failed") => {
                for member in result.children() {
                    add(member, result.name() == "Failed")?;
                }
            }
            _ => return Err(Error::Response),
        }
    }
    if results.len() != entries.len() {
        return Err(Error::Mismatch);
    }
    results.sort_unstable_by_key(|(id, _)| entries.iter().position(|e| e.id == id.raw()));
    Ok(Batch { results })
}
