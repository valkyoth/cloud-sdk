use super::{ControlError, EdgeNodes, IpAddr};
use alloc::vec::Vec;
use cloud_sdk::incremental_json::{
    IncrementalJsonDecoder, IncrementalJsonError, IncrementalJsonEvent as Event,
    IncrementalJsonProgress, IncrementalJsonVisitor, VisitControl,
};
use cloud_sdk_sanitization::{SecretString, SecretStringAppendError, try_append_secret_string};

#[derive(Default, Clone, Copy, PartialEq)]
enum State {
    #[default]
    Start,
    List,
    Total,
    Nodes,
    Array,
    Node,
    Ip,
    Address,
    EndNode,
    End,
}

#[derive(Default)]
struct Reader {
    state: State,
    total: Option<usize>,
    started: bool,
    nodes: Vec<IpAddr>,
    text: Option<SecretString>,
}

enum Error {
    Invalid,
    Limit,
    Allocation,
}

impl IncrementalJsonVisitor for Reader {
    type Error = Error;
    fn visit(&mut self, event: Event<'_>) -> Result<VisitControl, Error> {
        use State::*;
        self.state = match (self.state, event) {
            (Start, Event::StartObject) => List,
            (List, Event::Key("nodes")) => Nodes,
            (List, Event::Key("total_count")) => Total,
            (Total, Event::Number(text)) => {
                self.total = Some(text.parse::<usize>().map_err(|_| Error::Invalid)?);
                List
            }
            (Nodes, Event::StartArray) => {
                self.started = true;
                Array
            }
            (Array, Event::StartObject) if self.nodes.len() >= 4096 => return Err(Error::Limit),
            (Array, Event::StartObject) => Node,
            (Node, Event::Key("ip")) => Ip,
            (Ip, Event::StringStart) => {
                self.text = Some(SecretString::empty());
                Address
            }
            (Address, Event::StringFragment(text)) => {
                try_append_secret_string(self.text.as_mut().ok_or(Error::Invalid)?, text, 45)
                    .map_err(|e| match e {
                        SecretStringAppendError::Allocation => Error::Allocation,
                        _ => Error::Limit,
                    })?;
                Address
            }
            (Address, Event::StringEnd) => {
                let text = self.text.take().ok_or(Error::Invalid)?;
                let ip = text
                    .try_with_secret(str::parse::<IpAddr>)
                    .map_err(|_| Error::Invalid)?
                    .map_err(|_| Error::Invalid)?;
                self.nodes.try_reserve(1).map_err(|_| Error::Allocation)?;
                self.nodes.push(ip);
                EndNode
            }
            (EndNode, Event::EndObject) => Array,
            (Array, Event::EndArray) => List,
            (List, Event::EndObject) if self.started && self.total == Some(self.nodes.len()) => End,
            _ => return Err(Error::Invalid),
        };
        Ok(VisitControl::Continue)
    }
}

fn classify<E>(error: IncrementalJsonError<Error>) -> ControlError<E> {
    use IncrementalJsonError::*;
    match error {
        Visitor(Error::Limit)
        | InputLimit
        | FieldLimit
        | TokenLimit
        | NumberLimit
        | StringLimit
        | DepthLimit
        | ObjectFieldLimit
        | ExponentLimit => ControlError::Limit,
        Allocation | Visitor(Error::Allocation) => ControlError::Allocation,
        _ => ControlError::Document,
    }
}

pub(super) fn nodes<E>(bytes: &[u8]) -> Result<EdgeNodes, ControlError<E>> {
    let mut reader = Reader::default();
    let mut decoder = IncrementalJsonDecoder::new();
    decoder.push(bytes, &mut reader).map_err(classify)?;
    let progress = decoder.finish(&mut reader).map_err(classify)?;
    if progress != IncrementalJsonProgress::Complete || reader.state != State::End {
        return Err(ControlError::Document);
    }
    Ok(EdgeNodes(reader.nodes))
}
