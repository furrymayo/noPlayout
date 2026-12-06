//! Framing and the command grammar (ADR 0127 §1–3, §5). Pure: bytes in, [`Parsed`] out.
//!
//! Framing: CRLF, LF or CR terminate a line (CRLF is one terminator, even split across two
//! segments); a line longer than [`MAX_LINE`] is dropped and reported once, and the buffer
//! resyncs at the next terminator; bytes without a terminator are never a line.
//!
//! Grammar: `VERB` or `VERB arg[:arg[:arg]]`, exactly one space, no trailing space. Verbs are
//! case-sensitive uppercase as XPression's; `NOOP`/`noop` are the keepalives. Numbers are base
//! 10 (zero padding allowed, never octal); Take IDs, framebuffers and GPI numbers are
//! unsigned, layers may be negative. Values saturate rather than wrap.

/// Longest line accepted, in bytes, terminator excluded (ADR 0127 §1).
pub const MAX_LINE: usize = 4096;

/// Longest verb echoed in a log line.
const VERB_LOG_LEN: usize = 32;

/// One complete line, or the one-time report of an overlong line being dropped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Frame {
    Line(Vec<u8>),
    Overlong,
}

/// Per-connection framing state.
#[derive(Debug, Default)]
pub struct Framer {
    buf: Vec<u8>,
    /// Dropping an overlong line until its terminator.
    discarding: bool,
    /// The last byte was a CR: a following LF belongs to it.
    after_cr: bool,
}

impl Framer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feed bytes; every complete line comes back, terminator stripped.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<Frame> {
        let mut out = Vec::new();
        for &b in bytes {
            let was_after_cr = std::mem::take(&mut self.after_cr);
            match b {
                b'\n' if was_after_cr => {}
                b'\r' | b'\n' => {
                    self.after_cr = b == b'\r';
                    if self.discarding {
                        self.discarding = false;
                    } else {
                        out.push(Frame::Line(std::mem::take(&mut self.buf)));
                    }
                }
                _ if self.discarding => {}
                _ => {
                    if self.buf.len() == MAX_LINE {
                        self.buf.clear();
                        self.discarding = true;
                        out.push(Frame::Overlong);
                    } else {
                        self.buf.push(b);
                    }
                }
            }
        }
        out
    }
}

/// What one line meant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Parsed {
    /// An empty line (a bare terminator): a no-op, not logged.
    Empty,
    /// `NOOP` / `noop`: a keepalive, never logged.
    Noop,
    Command(Command),
    Unknown(Unknown),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unknown {
    pub kind: UnknownKind,
    /// The verb as received, ASCII only, at most 32 bytes (for the log line).
    pub verb: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnknownKind {
    /// Not a verb noPlayout acts on (lowercase, `SWAP`, `CHAN*`, …).
    Verb,
    /// A known verb with the wrong number or shape of arguments.
    Args,
    /// The line had a byte outside ASCII (invalid UTF-8 included).
    NotAscii,
}

/// The XPression commands noPlayout acts on (ADR 0127 §5). Numbers are as parsed: the
/// executor applies the ranges (Take ID 1–9999, layer 1–998, framebuffer → channel).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// `CUE` (the selected item), `CUE id`, `CUE id:fb`, `CUE id:fb:layer`.
    Cue {
        take_id: Option<u64>,
        fb: Option<u64>,
        layer: Option<i64>,
    },
    /// `TAKE id[:fb[:layer]]`: cue with the override, then take.
    Take {
        take_id: u64,
        fb: Option<u64>,
        layer: Option<i64>,
    },
    /// `SEQI id[:layer]`: take on the item's own channel.
    Seqi {
        take_id: u64,
        layer: Option<i64>,
    },
    /// `SEQO id`: OUT.
    Seqo {
        take_id: u64,
    },
    /// `READ`: TAKE the selected item.
    Read,
    /// `NEXT`: TAKE & ADVANCE.
    Next,
    /// `UP` / `DOWN`: move the selection.
    Up,
    Down,
    /// `FOCUS id` / `UPNEXT id`: select (cue) by Take ID.
    Focus {
        take_id: u64,
    },
    UpNext {
        take_id: u64,
    },
    /// `CLFB fb` (clear the channel) / `CLFB fb:layer` (OUT that layer).
    Clfb {
        fb: u64,
        layer: Option<i64>,
    },
    /// `LAYEROFF fb:layer` / `LAYEROFF fb:from:to`.
    LayerOff {
        fb: u64,
        from: i64,
        to: Option<i64>,
    },
    /// `CLRA`; `alias` for Companion 3.0–3.3's `CRLA`.
    Clra {
        alias: bool,
    },
    Uncue {
        take_id: u64,
    },
    UncueAll,
    /// `GPI n[:state]`.
    Gpi {
        n: u64,
        state: Option<u64>,
    },
}

impl Command {
    /// The verb as it was on the wire (log lines name what the client sent).
    pub fn verb(&self) -> &'static str {
        match self {
            Self::Cue { .. } => "CUE",
            Self::Take { .. } => "TAKE",
            Self::Seqi { .. } => "SEQI",
            Self::Seqo { .. } => "SEQO",
            Self::Read => "READ",
            Self::Next => "NEXT",
            Self::Up => "UP",
            Self::Down => "DOWN",
            Self::Focus { .. } => "FOCUS",
            Self::UpNext { .. } => "UPNEXT",
            Self::Clfb { .. } => "CLFB",
            Self::LayerOff { .. } => "LAYEROFF",
            Self::Clra { alias: false } => "CLRA",
            Self::Clra { alias: true } => "CRLA",
            Self::Uncue { .. } => "UNCUE",
            Self::UncueAll => "UNCUEALL",
            Self::Gpi { .. } => "GPI",
        }
    }
}

/// Parse one line (terminator already stripped).
pub fn parse(line: &[u8]) -> Parsed {
    if line.is_empty() {
        return Parsed::Empty;
    }
    let verb_bytes = line.split(|b| *b == b' ').next().unwrap_or(&[]);
    let verb_log = log_verb(verb_bytes);
    if !line.is_ascii() {
        return unknown(UnknownKind::NotAscii, verb_log);
    }
    let text = std::str::from_utf8(line).expect("ASCII is UTF-8");
    let (verb, rest) = match text.split_once(' ') {
        Some((v, r)) => (v, Some(r)),
        None => (text, None),
    };
    if matches!(verb, "NOOP" | "noop") {
        return match rest {
            None => Parsed::Noop,
            Some(_) => unknown(UnknownKind::Args, verb_log),
        };
    }
    let Some(parsed) = command(verb, rest) else {
        return unknown(UnknownKind::Verb, verb_log);
    };
    match parsed {
        Some(c) => Parsed::Command(c),
        None => unknown(UnknownKind::Args, verb_log),
    }
}

fn unknown(kind: UnknownKind, verb: String) -> Parsed {
    Parsed::Unknown(Unknown { kind, verb })
}

/// Bounded copy of the verb for a log line: its printable-ASCII prefix, at most 32 bytes.
fn log_verb(verb: &[u8]) -> String {
    verb.iter()
        .take_while(|b| b.is_ascii_graphic())
        .take(VERB_LOG_LEN)
        .map(|&b| b as char)
        .collect()
}

/// The verbs noPlayout acts on (ADR 0127 §5), as XPression spells them.
const VERBS: [&str; 18] = [
    "CUE", "TAKE", "SEQI", "SEQO", "FOCUS", "UPNEXT", "UNCUE", "READ", "NEXT", "UP", "DOWN",
    "UNCUEALL", "CLRA", "CRLA", "CLFB", "LAYEROFF", "GPI", "NOOP",
];

/// `None`: not a verb we know. `Some(None)`: known verb, malformed arguments.
fn command(verb: &str, rest: Option<&str>) -> Option<Option<Command>> {
    if !VERBS.contains(&verb) {
        return None;
    }
    Some(arguments(verb, rest))
}

/// A known verb's arguments; `None` when they are malformed.
fn arguments(verb: &str, rest: Option<&str>) -> Option<Command> {
    use Command::*;
    // Argument fields split on ':'; a verb with no arguments must have no space at all.
    let fields: Option<Vec<&str>> = rest.map(|r| r.split(':').collect());
    let count = fields.as_ref().map_or(0, Vec::len);
    let field = |i: usize| fields.as_ref().and_then(|f| f.get(i).copied());
    let uns = |i: usize| field(i).and_then(unsigned);
    let int = |i: usize| field(i).and_then(signed);
    match verb {
        "CUE" => match count {
            0 => Some(Cue {
                take_id: None,
                fb: None,
                layer: None,
            }),
            1..=3 => Some(Cue {
                take_id: Some(uns(0)?),
                fb: opt(count > 1, uns(1))?,
                layer: opt(count > 2, int(2))?,
            }),
            _ => None,
        },
        "TAKE" => match count {
            1..=3 => Some(Take {
                take_id: uns(0)?,
                fb: opt(count > 1, uns(1))?,
                layer: opt(count > 2, int(2))?,
            }),
            _ => None,
        },
        "SEQI" => match count {
            1..=2 => Some(Seqi {
                take_id: uns(0)?,
                layer: opt(count > 1, int(1))?,
            }),
            _ => None,
        },
        "SEQO" => one(count, uns(0)).map(|take_id| Seqo { take_id }),
        "FOCUS" => one(count, uns(0)).map(|take_id| Focus { take_id }),
        "UPNEXT" => one(count, uns(0)).map(|take_id| UpNext { take_id }),
        "UNCUE" => one(count, uns(0)).map(|take_id| Uncue { take_id }),
        "READ" => none(count, Read),
        "NEXT" => none(count, Next),
        "UP" => none(count, Up),
        "DOWN" => none(count, Down),
        "UNCUEALL" => none(count, UncueAll),
        "CLRA" => none(count, Clra { alias: false }),
        "CRLA" => none(count, Clra { alias: true }),
        "CLFB" => match count {
            1..=2 => Some(Clfb {
                fb: uns(0)?,
                layer: opt(count > 1, int(1))?,
            }),
            _ => None,
        },
        "LAYEROFF" => match count {
            2..=3 => Some(LayerOff {
                fb: uns(0)?,
                from: int(1)?,
                to: opt(count > 2, int(2))?,
            }),
            _ => None,
        },
        "GPI" => match count {
            1..=2 => Some(Gpi {
                n: uns(0)?,
                state: opt(count > 1, uns(1))?,
            }),
            _ => None,
        },
        _ => None,
    }
}

/// Exactly one argument.
fn one<T>(count: usize, v: Option<T>) -> Option<T> {
    if count == 1 { v } else { None }
}

/// No argument at all.
fn none(count: usize, c: Command) -> Option<Command> {
    if count == 0 { Some(c) } else { None }
}

/// An optional field: present → it must parse; absent → `None`.
fn opt<T>(present: bool, v: Option<T>) -> Option<Option<T>> {
    if present { v.map(Some) } else { Some(None) }
}

/// Base-10 digits only (padding allowed), saturating at `u64::MAX`.
fn unsigned(s: &str) -> Option<u64> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(s.bytes().fold(0u64, |acc, b| {
        acc.saturating_mul(10).saturating_add(u64::from(b - b'0'))
    }))
}

/// Optional leading `-`, then digits; saturating at the `i64` bounds.
fn signed(s: &str) -> Option<i64> {
    let (negative, digits) = match s.strip_prefix('-') {
        Some(d) => (true, d),
        None => (false, s),
    };
    let magnitude = unsigned(digits)?;
    Some(if negative {
        i64::try_from(magnitude).map(|m| -m).unwrap_or(i64::MIN)
    } else {
        i64::try_from(magnitude).unwrap_or(i64::MAX)
    })
}
