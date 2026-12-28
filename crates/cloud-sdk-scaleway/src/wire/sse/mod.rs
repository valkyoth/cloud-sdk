//! Incremental, strict UTF-8 server-sent event framing.
//!
//! Each call consumes at most one event. Leave protocol markers, typed data,
//! cancellation and any retry decision to the operation consuming the event.
//! EOF never implicitly dispatches an unfinished event.
//!
//! ```
//! use cloud_sdk_scaleway::wire::sse::{Decoder, Limits};
//!
//! let limits = Limits {
//!     max_line_bytes: 32, max_event_bytes: 64, max_events: 2, max_stream_bytes: 256
//! };
//! let mut scratch = [0; 160];
//! let mut decoder = Decoder::new(&mut scratch, limits)?;
//! let mut complete = false;
//! for mut chunk in [b"data: [DO".as_slice(), b"NE]\r\n\r\n"] {
//!     while let Some(event) = decoder.next_event(&mut chunk)? {
//!         assert!(!complete);
//!         complete = event.event == "message" && event.data == "[DONE]";
//!     }
//! }
//! decoder.finish()?;
//! assert!(complete);
//! # Ok::<(), cloud_sdk_scaleway::wire::CodecError>(())
//! ```

mod scratch;

use super::CodecError;
use core::fmt;
use scratch::Scratch;

/// Independent line, frame, event-count and total wire budgets.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Limits {
    /// Maximum bytes per line before its terminator, including any leading BOM.
    pub max_line_bytes: usize,
    /// Maximum bytes per frame including comments and ignored fields, counting
    /// each nonblank line terminator as one byte. Excludes the blank separator.
    pub max_event_bytes: usize,
    /// Maximum number of dispatched events, including empty data events.
    pub max_events: usize,
    /// Maximum raw bytes on the wire, including all terminators and padding.
    pub max_stream_bytes: usize,
}

impl Limits {
    /// Storage for one line, event type, persistent ID and joined data.
    pub fn scratch_bytes(self) -> Result<usize, CodecError> {
        self.max_line_bytes
            .checked_mul(3)
            .and_then(|n| n.checked_add(self.max_event_bytes))
            .ok_or(CodecError::Limit)
    }
}

/// A complete event borrowed until the next decoder operation.
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Event<'a> {
    /// Event type, defaulting to `message` for an absent or empty event field.
    pub event: &'a str,
    /// Joined data lines, without the final framing newline.
    pub data: &'a str,
    /// Last accepted ID, initially the empty string. Not a trusted header.
    pub last_event_id: &'a str,
}

impl fmt::Debug for Event<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Event([redacted])")
    }
}

/// One stream. All scratch storage is cleared on drop. Errors are terminal.
pub struct Decoder<'a> {
    limits: Limits,
    line: Scratch<'a>,
    kind: Scratch<'a>,
    id: Scratch<'a>,
    data: Scratch<'a>,
    retry: Option<u64>,
    stream_bytes: usize,
    frame_bytes: usize,
    dispatched: usize,
    first_line: bool,
    after_cr: bool,
    has_data: bool,
    pending: bool,
    closed: bool,
}

impl<'a> Decoder<'a> {
    /// Split caller storage according to [Limits::scratch_bytes].
    pub fn new(storage: &'a mut [u8], limits: Limits) -> Result<Self, CodecError> {
        let short = CodecError::BufferTooSmall;
        if storage.len() < limits.scratch_bytes()? {
            return Err(short);
        }
        let (line, rest) = storage
            .split_at_mut_checked(limits.max_line_bytes)
            .ok_or(short)?;
        let (kind, rest) = rest
            .split_at_mut_checked(limits.max_line_bytes)
            .ok_or(short)?;
        let (id, data) = rest
            .split_at_mut_checked(limits.max_line_bytes)
            .ok_or(short)?;
        Ok(Self {
            limits,
            line: Scratch::new(line),
            kind: Scratch::new(kind),
            id: Scratch::new(id),
            data: Scratch::new(data),
            retry: None,
            stream_bytes: 0,
            frame_bytes: 0,
            dispatched: 0,
            first_line: true,
            after_cr: false,
            has_data: false,
            pending: false,
            closed: false,
        })
    }

    /// Last syntactically valid retry hint in milliseconds. This does not
    /// reconnect, wait, authorize a retry or override the operation policy.
    #[must_use]
    pub const fn retry_millis(&self) -> Option<u64> {
        self.retry
    }

    /// Consume bytes through the next data event. On `Ok(None)` the entire
    /// supplied chunk was consumed. Drain remaining bytes before calling
    /// [Self::finish], including any LF still pending after a CR.
    pub fn next_event(&mut self, input: &mut &[u8]) -> Result<Option<Event<'_>>, CodecError> {
        if self.closed {
            return Err(CodecError::Closed);
        }
        self.closed = true;
        if !self.pending {
            self.data.clear();
            self.kind.clear();
        }
        while let Some((&byte, rest)) = input.split_first() {
            self.stream_bytes = self.stream_bytes.checked_add(1).ok_or(CodecError::Limit)?;
            if self.stream_bytes > self.limits.max_stream_bytes {
                return Err(CodecError::Limit);
            }
            *input = rest;
            if self.consume(byte)? {
                let kind = self.kind.text()?;
                let data = self.data.text()?;
                let last_event_id = self.id.text()?;
                self.closed = false;
                return Ok(Some(Event {
                    event: if kind.is_empty() { "message" } else { kind },
                    data,
                    last_event_id,
                }));
            }
        }
        self.closed = false;
        Ok(None)
    }

    /// End the stream. Unterminated lines and fields missing their blank
    /// separator are errors. A service requiring a terminal marker must check
    /// for it independently, even when this returns success.
    pub fn finish(&mut self) -> Result<(), CodecError> {
        if self.closed {
            return Err(CodecError::Closed);
        }
        self.closed = true;
        let line = self.line.text()?;
        if self.pending || !(line.is_empty() || (self.first_line && line == "\u{feff}")) {
            return Err(CodecError::Truncated);
        }
        Ok(())
    }
}

impl Decoder<'_> {
    fn count_frame_byte(&mut self) -> Result<(), CodecError> {
        self.frame_bytes = self.frame_bytes.checked_add(1).ok_or(CodecError::Limit)?;
        if self.frame_bytes > self.limits.max_event_bytes {
            return Err(CodecError::Limit);
        }
        Ok(())
    }

    fn consume(&mut self, byte: u8) -> Result<bool, CodecError> {
        let skip = self.after_cr && byte == b'\n';
        self.after_cr = byte == b'\r';
        if skip {
            return Ok(false);
        }
        if !matches!(byte, b'\r' | b'\n') {
            self.count_frame_byte()?;
            self.line.push(&[byte])?;
            return Ok(false);
        }
        // A CR alone terminates a line immediately. Suppress its optional LF
        // on the next iteration, even if it arrives in another chunk.
        if !self.line.is_empty() {
            self.count_frame_byte()?;
        }
        let dispatch = self.end_line()?;
        self.line.clear();
        Ok(dispatch)
    }

    fn end_line(&mut self) -> Result<bool, CodecError> {
        let mut line = self.line.text()?;
        if self.first_line {
            self.first_line = false;
            line = line.strip_prefix('\u{feff}').unwrap_or(line);
        }
        if line.is_empty() {
            self.frame_bytes = 0;
            self.pending = false;
            if !self.has_data {
                self.kind.clear();
                return Ok(false);
            }
            self.has_data = false;
            self.dispatched = self.dispatched.checked_add(1).ok_or(CodecError::Limit)?;
            if self.dispatched > self.limits.max_events {
                return Err(CodecError::Limit);
            }
            return Ok(true);
        }
        if line.starts_with(':') {
            return Ok(false);
        }
        self.pending = true;
        let (field, value) = line.split_once(':').unwrap_or((line, ""));
        let value = value.strip_prefix(' ').unwrap_or(value);
        match field {
            "data" => {
                if self.has_data {
                    self.data.push(b"\n")?;
                }
                self.data.push(value.as_bytes())?;
                self.has_data = true;
            }
            "event" => self.kind.replace(value)?,
            "id" if !value.contains('\0') => self.id.replace(value)?,
            "retry" if !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()) => {
                self.retry = Some(value.parse().map_err(|_| CodecError::Limit)?);
            }
            _ => {}
        }
        Ok(false)
    }
}

impl fmt::Debug for Decoder<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Decoder([redacted])")
    }
}
