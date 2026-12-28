use core::fmt::Write;

use super::{
    super::{SigningError, canonical::Chain, crypto, text::Text},
    plan::{CHECKSUM, CHUNK_FIELD, TRAILER_FIELD},
};

const EMPTY_SHA256: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

pub(super) struct Frame<'a> {
    prefix: Text,
    data: &'a [u8],
    offset: usize,
}

impl<'a> Frame<'a> {
    pub(super) fn new(
        chain: &mut Chain,
        timestamp: &str,
        data: &'a [u8],
        checksum: Option<&str>,
    ) -> Result<Self, SigningError> {
        let hash = crypto::sha256(data)?;
        let mut message = Text::new(320)?;
        write!(
            message,
            "AWS4-HMAC-SHA256-PAYLOAD\n{timestamp}\n{}\n{}\n{EMPTY_SHA256}\n{}",
            chain.scope.as_str(),
            chain.previous.as_str(),
            hash.as_str()
        )?;
        chain.previous = chain.key.sign(message.as_str())?;
        let mut prefix = Text::new(256)?;
        write!(
            prefix,
            "{:x}{CHUNK_FIELD}{}\r\n",
            data.len(),
            chain.previous.as_str()
        )?;
        if let Some(value) = checksum {
            let trailer = trailer_signature(chain, timestamp, CHECKSUM, value)?;
            write!(
                prefix,
                "{CHECKSUM}:{value}\r\n{TRAILER_FIELD}{}\r\n",
                trailer.as_str()
            )?;
        }
        Ok(Self {
            prefix,
            data,
            offset: 0,
        })
    }

    pub(super) fn copy(&mut self, output: &mut [u8]) -> Result<(usize, bool), SigningError> {
        let mut skipped = self.offset;
        let mut written = 0_usize;
        for segment in [self.prefix.as_str().as_bytes(), self.data, b"\r\n"] {
            if skipped >= segment.len() {
                skipped = skipped.saturating_sub(segment.len());
                continue;
            }
            let source = segment.get(skipped..).ok_or(SigningError::Encoding)?;
            skipped = 0;
            let destination = output.get_mut(written..).ok_or(SigningError::Encoding)?;
            let len = source.len().min(destination.len());
            destination
                .split_at_mut(len)
                .0
                .copy_from_slice(source.split_at(len).0);
            written = written.saturating_add(len);
            self.offset = self.offset.saturating_add(len);
            if len < source.len() {
                return Ok((written, false));
            }
        }
        Ok((written, true))
    }
}

fn trailer_signature(
    chain: &Chain,
    timestamp: &str,
    name: &str,
    value: &str,
) -> Result<Text, SigningError> {
    let mut trailer = Text::new(96)?;
    writeln!(trailer, "{name}:{value}")?;
    let hash = crypto::sha256(trailer.as_str().as_bytes())?;
    let mut message = Text::new(256)?;
    write!(
        message,
        "AWS4-HMAC-SHA256-TRAILER\n{timestamp}\n{}\n{}\n{}",
        chain.scope.as_str(),
        chain.previous.as_str(),
        hash.as_str()
    )?;
    chain.key.sign(message.as_str())
}

#[cfg(test)]
#[test]
fn published_aws_trailer_signature() -> Result<(), SigningError> {
    let mut previous = Text::new(64)?;
    previous.write_str("2ca2aba2005185cf7159c6277faf83795951dd77a3a99e6e65d5c9f85863f992")?;
    let mut scope = Text::new(64)?;
    scope.write_str("20130524/us-east-1/s3/aws4_request")?;
    let key = crypto::SigningKey::derive(
        b"wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY",
        "20130524",
        "us-east-1",
        "s3",
    )?;
    let chain = Chain {
        key,
        scope,
        previous,
    };
    let actual = trailer_signature(
        &chain,
        "20130524T000000Z",
        "x-amz-checksum-crc32c",
        "sOO8/Q==",
    )?;
    assert_eq!(
        actual.as_str(),
        "d81f82fc3505edab99d459891051a732e8730629a2e4a59689829ca17fe2e435"
    );
    Ok(())
}
