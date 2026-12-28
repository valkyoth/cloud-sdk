use super::QueueUrl;
use crate::messaging::{Error, Protected, QueueArn, Scope, number, render};
use alloc::string::String;
use cloud_sdk::incremental_json::{
    IncrementalJsonDecoder, IncrementalJsonError, IncrementalJsonEvent as Event,
    IncrementalJsonLimits, IncrementalJsonVisitor, VisitControl,
};

/// Explicit update of the queue's dead-letter routing. Omission is distinct
/// from clearing the existing policy.
#[derive(Clone, Copy, Debug)]
pub enum Redrive<'a> {
    /// Set a same-type, same-project, same-region dead-letter queue.
    Set {
        /// Destination, which must differ from the source.
        dead_letter: &'a QueueArn,
        /// Delivery attempts before redrive, from 1 through 1000.
        max_receive_count: u16,
    },
    /// Remove an existing redrive policy; not valid during creation.
    Clear,
}

impl Redrive<'_> {
    pub(super) fn value(
        self,
        scope: Scope,
        source: &str,
        create: bool,
    ) -> Result<Protected, Error> {
        match self {
            Self::Set {
                dead_letter,
                max_receive_count,
            } => {
                validate(scope, source, dead_letter, max_receive_count)?;
                // Both fields have closed grammars; the ARN alphabet contains
                // no JSON delimiters, backslashes or control characters.
                let value = render(
                    format_args!(
                        "{{\"deadLetterTargetArn\":\"{}\",\"maxReceiveCount\":{max_receive_count}}}",
                        dead_letter.as_str()
                    ),
                    512,
                )?;
                Ok(Protected::from_owned(value))
            }
            Self::Clear if !create => Protected::new("", 0),
            Self::Clear => Err(Error::Invalid),
        }
    }
}

fn validate(scope: Scope, source: &str, destination: &QueueArn, count: u16) -> Result<(), Error> {
    scope.check(destination.scope())?;
    if source == destination.name()
        || source.ends_with(".fifo") != destination.name().ends_with(".fifo")
    {
        return Err(Error::Scope);
    }
    if !(1..=1000).contains(&count) {
        return Err(Error::Invalid);
    }
    Ok(())
}

/// Checked response policy, never an arbitrary JSON value.
#[derive(Debug)]
pub struct RedrivePolicy {
    /// Bound destination.
    pub dead_letter: QueueArn,
    /// Receive threshold.
    pub max_receive_count: u16,
}

impl RedrivePolicy {
    pub(super) fn parse(source: &QueueUrl, input: &str) -> Result<Self, Error> {
        let limits = IncrementalJsonLimits::DEFAULT
            .with_input_bytes(2048)
            .and_then(|v| v.with_depth(1))
            .and_then(|v| v.with_fields(2))
            .and_then(|v| v.with_tokens(5))
            .and_then(|v| v.with_number_bytes(4))
            .and_then(|v| v.with_string_bytes(512))
            .map_err(|_| Error::Limit)?;
        let mut decoder = IncrementalJsonDecoder::with_limits(limits);
        let mut visitor = PolicyVisitor::default();
        decoder
            .push(input.as_bytes(), &mut visitor)
            .map_err(map_error)?;
        decoder.finish(&mut visitor).map_err(map_error)?;
        let count = visitor.count.ok_or(Error::Response)?;
        let dead_letter = QueueArn::parse(source.scope(), &visitor.arn)?;
        validate(source.scope(), source.name(), &dead_letter, count)?;
        Ok(Self {
            dead_letter,
            max_receive_count: count,
        })
    }
}

fn map_error(err: IncrementalJsonError<Error>) -> Error {
    match err {
        IncrementalJsonError::Allocation => Error::Allocation,
        IncrementalJsonError::DuplicateKey => Error::Duplicate,
        IncrementalJsonError::Visitor(e) => e,
        _ => Error::Response,
    }
}

#[derive(Default)]
struct PolicyVisitor {
    reading_count: bool,
    string_count: String,
    count: Option<u16>,
    arn: String,
}

impl IncrementalJsonVisitor for PolicyVisitor {
    type Error = Error;

    fn visit(&mut self, event: Event<'_>) -> Result<VisitControl, Error> {
        match event {
            Event::StartObject | Event::EndObject | Event::StringStart => {}
            Event::Key("deadLetterTargetArn") => self.reading_count = false,
            Event::Key("maxReceiveCount") => self.reading_count = true,
            Event::StringFragment(fragment) => {
                let target = if self.reading_count {
                    &mut self.string_count
                } else {
                    &mut self.arn
                };
                target
                    .try_reserve(fragment.len())
                    .map_err(|_| Error::Allocation)?;
                target.push_str(fragment);
            }
            Event::StringEnd if self.reading_count => {
                if self.string_count.len() > 4 {
                    return Err(Error::Response);
                }
                self.count = Some(number(&self.string_count)?);
            }
            Event::StringEnd => {}
            Event::Number(token) if self.reading_count => self.count = Some(number(token)?),
            _ => return Err(Error::Response),
        }
        Ok(VisitControl::Continue)
    }
}
