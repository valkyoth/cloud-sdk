use super::*;

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Opening {
    Normal,
    WrongPeer,
    WrongSocket,
    Head(usize),
    ChangedPeer,
    WithoutAuth,
    Early(ConnectError),
    Failure(ConnectError),
    Status(u16),
    PauseBefore,
    PauseAfter,
}

#[derive(Clone, Copy)]
pub(super) enum Step<'a> {
    Text(&'a str),
    Bytes(&'a [u8]),
    Packet(Packet),
    Error(ReadError),
    Pending,
    Ping,
    Close,
}

#[derive(Default)]
pub(super) struct Counts {
    pub connects: AtomicUsize,
    pub headers: AtomicUsize,
    pub reads: AtomicUsize,
    pub aborts: AtomicUsize,
}

pub(super) struct Mock<'a> {
    pub origin: Option<Endpoint<'static>>,
    pub opening: Opening,
    pub counts: Arc<Counts>,
    pub steps: &'a [Step<'a>],
}

impl Origin for Mock<'_> {
    fn endpoint(&self) -> Option<Endpoint<'_>> {
        self.origin
    }
}

impl<'a> Mock<'a> {
    pub fn new(steps: &'a [Step<'a>]) -> Self {
        Self {
            origin: Some(endpoint()),
            opening: Opening::Normal,
            counts: Arc::default(),
            steps,
        }
    }

    pub fn opening(mode: Opening) -> Self {
        Self {
            opening: mode,
            ..Self::new(&[Step::Close])
        }
    }

    pub fn counts(&self, connects: usize, headers: usize, reads: usize, aborts: usize) {
        assert_eq!(self.counts.connects.load(SeqCst), connects);
        assert_eq!(self.counts.headers.load(SeqCst), headers);
        assert_eq!(self.counts.reads.load(SeqCst), reads);
        assert_eq!(self.counts.aborts.load(SeqCst), aborts);
    }

    fn open(
        &self,
        request: Upgrade<'_, impl Fn() -> Observation>,
    ) -> Result<Opened<MockSocket<'a>>, ConnectError> {
        self.counts.connects.fetch_add(1, SeqCst);
        let authority = request.endpoint();
        assert_eq!(authority, endpoint());
        assert_eq!(authority.scheme(), "wss");
        assert_eq!(authority.host(), HOST);
        assert_eq!(authority.port(), 443);
        assert_eq!(authority.tenant(), project());
        assert_eq!(authority.source(), logs());
        assert_eq!(request.operation().as_str(), "cockpit_log_tail");
        assert_eq!(request.method(), Method::Get);
        assert_eq!(request.grant(), Grant::ReadLogs);
        assert_eq!(request.limits().message_bytes, LIMITS.message_bytes);
        assert_eq!(request.limits().wire_bytes, LIMITS.wire_bytes);
        assert_eq!(MAX_RESPONSE_HEAD_BYTES, 16_384);
        assert_eq!(MAX_QUEUED_MESSAGES, 1);
        assert_eq!(request.target(), TARGET);
        assert_eq!(request.nonce(), 17);
        assert_eq!(request.generation(), 1);
        assert_eq!(request.deadline().monotonic.as_seconds(), 40);
        assert_eq!(request.deadline().utc.as_seconds(), 1_700_000_030);
        assert_eq!(
            request.deadline().latest_handoff.as_seconds(),
            1_700_000_005
        );

        if let Opening::Early(failure) = self.opening {
            return Err(failure);
        }
        if self.opening != Opening::WithoutAuth {
            let actual = if self.opening == Opening::WrongPeer {
                other_endpoint()
            } else {
                authority
            };
            request.with_authorization(actual, |name, value| {
                self.counts.headers.fetch_add(1, SeqCst);
                assert_eq!(name, "authorization");
                assert!(value.as_str() == "Bearer synthetic-token");
                assert!(!format!("{value:?}").contains("synthetic-token"));
            })?;
        }
        if let Opening::Failure(error) = self.opening {
            return Err(error);
        }
        Ok(Opened {
            response_head_bytes: if let Opening::Head(n) = self.opening {
                n
            } else {
                160
            },
            status: if let Opening::Status(n) = self.opening {
                n
            } else {
                101
            },
            socket: MockSocket {
                origin: if self.opening == Opening::WrongSocket {
                    other_endpoint()
                } else {
                    endpoint()
                },
                aborted: false,
                switch: self.opening == Opening::ChangedPeer,
                counts: Arc::clone(&self.counts),
                steps: self.steps,
            },
        })
    }

    async fn suspend(
        &self,
        request: Upgrade<'_, impl Fn() -> Observation>,
    ) -> Result<Opened<MockSocket<'a>>, ConnectError> {
        if self.opening == Opening::PauseBefore {
            pending::<()>().await;
        }
        let result = self.open(request);
        if self.opening == Opening::PauseAfter {
            pending::<()>().await;
        }
        result
    }
}

pub(super) fn other_endpoint() -> Endpoint<'static> {
    let tenant = ok(ProjectId::new(OTHER));
    let source = ok(Source::new(
        tenant,
        Region::FrPar,
        CockpitKind::Logs,
        ok(ResourceId::new(SOURCE)),
    ));
    ok(Endpoint::verify(
        ok(LogSource::new(source, tenant)),
        "wss",
        HOST,
        443,
        "/",
    ))
}

impl<'a> BlockingConnector for Mock<'a> {
    type Socket = MockSocket<'a>;
    fn connect(
        &self,
        r: Upgrade<'_, impl Fn() -> Observation>,
    ) -> Result<Opened<Self::Socket>, ConnectError> {
        self.open(r)
    }
}
impl<'a> AsyncConnector for Mock<'a> {
    type Socket = MockSocket<'a>;
    async fn connect_async(
        &self,
        r: Upgrade<'_, impl Fn() -> Observation + Sync>,
    ) -> Result<Opened<Self::Socket>, ConnectError> {
        self.suspend(r).await
    }
}
impl<'a> LocalConnector for Mock<'a> {
    type Socket = MockSocket<'a>;
    async fn connect_local_async(
        &self,
        r: Upgrade<'_, impl Fn() -> Observation>,
    ) -> Result<Opened<Self::Socket>, ConnectError> {
        self.suspend(r).await
    }
}

pub(super) struct MockSocket<'a> {
    origin: Endpoint<'static>,
    counts: Arc<Counts>,
    switch: bool,
    steps: &'a [Step<'a>],
    aborted: bool,
}
impl Origin for MockSocket<'_> {
    fn endpoint(&self) -> Option<Endpoint<'_>> {
        Some(self.origin)
    }
}
impl Socket for MockSocket<'_> {
    fn abort(&mut self) {
        if !self.aborted {
            self.aborted = true;
            self.counts.aborts.fetch_add(1, SeqCst);
        }
    }
}
impl Drop for MockSocket<'_> {
    fn drop(&mut self) {
        self.abort();
    }
}
impl MockSocket<'_> {
    fn step(&mut self, budget: Allowance, output: &mut [u8]) -> Result<Packet, ReadError> {
        assert_eq!(budget.deadline.utc.as_seconds(), 1_700_000_030);
        assert!(budget.frames > 0 && budget.wire_bytes >= output.len());
        assert!(!self.aborted);
        cleared(output);
        self.counts.reads.fetch_add(1, SeqCst);
        if self.switch {
            self.origin = other_endpoint();
        }
        let Some((step, rest)) = self.steps.split_first() else {
            unreachable!("extra socket read");
        };
        self.steps = rest;
        let bytes = match step {
            Step::Text(v) => v.as_bytes(),
            Step::Bytes(v) => v,
            Step::Packet(packet) => return Ok(*packet),
            Step::Error(cause) => return Err(*cause),
            Step::Ping => {
                return Ok(Packet {
                    incoming: Incoming::Control,
                    wire_bytes: 3,
                    frames: 1,
                });
            }
            Step::Close => {
                return Ok(Packet {
                    incoming: Incoming::Closed,
                    wire_bytes: 4,
                    frames: 1,
                });
            }
            Step::Pending => unreachable!("pending in blocking mode"),
        };
        output
            .get_mut(..bytes.len())
            .ok_or(ReadError::Limit)?
            .copy_from_slice(bytes);
        Ok(Packet {
            incoming: Incoming::Text(bytes.len()),
            wire_bytes: bytes.len().checked_add(6).ok_or(ReadError::Limit)?,
            frames: 2,
        })
    }
    async fn suspend(&mut self, budget: Allowance, buf: &mut [u8]) -> Result<Packet, ReadError> {
        if matches!(self.steps.first(), Some(Step::Pending)) {
            self.counts.reads.fetch_add(1, SeqCst);
            buf.fill(77);
            pending::<()>().await;
        }
        self.step(budget, buf)
    }
}
impl BlockingSocket for MockSocket<'_> {
    fn read(&mut self, b: Allowance, out: &mut [u8]) -> Result<Packet, ReadError> {
        self.step(b, out)
    }
}
impl AsyncSocket for MockSocket<'_> {
    async fn read_async(&mut self, b: Allowance, out: &mut [u8]) -> Result<Packet, ReadError> {
        self.suspend(b, out).await
    }
}
impl LocalSocket for MockSocket<'_> {
    async fn read_local_async(
        &mut self,
        b: Allowance,
        out: &mut [u8],
    ) -> Result<Packet, ReadError> {
        self.suspend(b, out).await
    }
}
