//! The command map (ADR 0127 §3–6): one parsed [`Command`] → one or more `PlayoutHandle`
//! ops. Playout logic stays in D1; this module only maps numbers and verbs. Nothing here
//! writes to the client: the outcome is for the connection's log.

use super::parser::Command;
use crate::playout::{CueOverride, Direction, PlayoutError, PlayoutHandle, Selector};

/// What one command came to, for the log line (never sent back).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The op ran.
    Done,
    /// The op ran and left a note worth an info line (`NEXT` at the last item, a CLEAR ALL
    /// with channels that refused, a `LAYEROFF` summary).
    Note(String),
    /// Ignored by design: logged at debug.
    Ignored(&'static str),
    /// The engine or this map refused it: a plain message, logged at info.
    Refused(String),
}

impl From<Result<(), PlayoutError>> for Outcome {
    fn from(r: Result<(), PlayoutError>) -> Self {
        match r {
            Ok(()) => Self::Done,
            Err(e) => Self::Refused(e.message),
        }
    }
}

/// User-facing words this module adds. UI.md has none for these; `// WORDING` marks them.
pub mod wording {
    /// `{layer}` is the wire value.
    pub const LAYER_OUT_OF_RANGE: &str = "Layer {layer} isn't between 1 and 998."; // WORDING: Usopp to confirm
    /// `LAYEROFF fb:from:to` with `to` below `from`.
    pub const LAYER_RANGE_REVERSED: &str = "The layer range ends before it starts."; // WORDING: Usopp to confirm
    /// `UNCUE` / `UNCUEALL` (D1 has no uncue op).
    pub const NOT_SUPPORTED: &str = "This RossTalk command isn't supported by noPlayout."; // WORDING: Usopp to confirm
    /// `LAYEROFF` summary: `{off}` layers taken off, `{empty}` had nothing on them.
    pub const LAYERS_OFF: &str = "{off} layer(s) taken off, {empty} empty"; // WORDING: Usopp to confirm
    /// The engine is still starting (no playout actor yet).
    pub const ENGINE_STARTING: &str = "noPlayout is still starting."; // WORDING: Usopp to confirm
}

/// Wire framebuffer `b` addresses channel `b + 1` (ADR 0108; ADR 0127 §4). Carbonite's base
/// is unverified pending a capture: the mapping lives here and nowhere else.
pub fn channel_of_framebuffer(fb: u64) -> String {
    fb.saturating_add(1).to_string()
}

/// The GPI rule (ADR 0127 §6, gap G3): `GPI n` with any state but `0` means TAKE Take ID `n`;
/// `GPI n:0` is ignored. One place, so a configurable table can replace it.
pub fn gpi_take_id(n: u64, state: Option<u64>) -> Option<u64> {
    match state {
        Some(0) => None,
        _ => Some(n),
    }
}

/// A Take ID that D1 can answer (it logs the unknown ones in Health). Values beyond `u16`
/// get the same words here, since no item can have them.
pub fn take_id(n: u64) -> Result<u16, String> {
    u16::try_from(n).map_err(|_| {
        crate::playout::wording::fill(
            crate::playout::wording::NO_ITEM_IN_SHOW,
            &[("n", &n.to_string())],
        )
    })
}

/// An item layer: 1–998 as the API accepts (ADR 0108 §3); anything else is refused here.
pub fn layer(l: i64) -> Result<u32, String> {
    if (1..=998).contains(&l) {
        Ok(l as u32)
    } else {
        Err(crate::playout::wording::fill(
            wording::LAYER_OUT_OF_RANGE,
            &[("layer", &l.to_string())],
        ))
    }
}

fn override_of(fb: Option<u64>, layer_: Option<i64>) -> Result<Option<CueOverride>, String> {
    if fb.is_none() && layer_.is_none() {
        return Ok(None);
    }
    Ok(Some(CueOverride {
        channel_id: fb.map(channel_of_framebuffer),
        layer: layer_.map(layer).transpose()?,
    }))
}

/// Run one command. Every await goes through the handle (its own 10 s timeout).
pub async fn execute(cmd: &Command, playout: &PlayoutHandle) -> Outcome {
    match run(cmd, playout).await {
        Ok(o) => o,
        Err(message) => Outcome::Refused(message),
    }
}

async fn run(cmd: &Command, playout: &PlayoutHandle) -> Result<Outcome, String> {
    use Command::*;
    let done = |r: Result<(), PlayoutError>| Ok(Outcome::from(r));
    match cmd {
        Cue {
            take_id: None,
            fb: _,
            layer: _,
        } => done(playout.cue_selected().await.map(drop)),
        Cue {
            take_id: Some(n),
            fb,
            layer: l,
        } => {
            let n = take_id(*n)?;
            let over = override_of(*fb, *l)?.unwrap_or_default();
            done(playout.takeid_cue_at(n, over).await.map(drop))
        }
        Take {
            take_id: n,
            fb,
            layer: l,
        } => {
            let n = take_id(*n)?;
            let over = override_of(*fb, *l)?;
            done(playout.takeid_take_at(n, over).await.map(drop))
        }
        Seqi {
            take_id: n,
            layer: l,
        } => {
            let n = take_id(*n)?;
            let over = override_of(None, *l)?;
            done(playout.takeid_take_at(n, over).await.map(drop))
        }
        Seqo { take_id: n } => {
            let n = take_id(*n)?;
            done(playout.takeid_out(n).await.map(drop))
        }
        Read => done(playout.take(Selector::Selected).await.map(drop)),
        Next => match playout.take_and_advance(Selector::Selected).await {
            Ok(outcome) => Ok(match outcome.advanced {
                Ok(_) => Outcome::Done,
                Err(e) => Outcome::Note(e.message),
            }),
            Err(e) => Ok(Outcome::Refused(e.message)),
        },
        Up => done(playout.select_adjacent(Direction::Previous).await.map(drop)),
        Down => done(playout.select_adjacent(Direction::Next).await.map(drop)),
        Focus { take_id: n } | UpNext { take_id: n } => {
            let n = take_id(*n)?;
            done(playout.takeid_cue(n, None).await.map(drop))
        }
        Clfb { fb, layer: None } => {
            let channel = channel_of_framebuffer(*fb);
            done(playout.instance_clear(&channel, None, None).await.map(drop))
        }
        Clfb { fb, layer: Some(l) } => {
            let channel = channel_of_framebuffer(*fb);
            let l = layer(*l)?;
            done(playout.out_layer(&channel, l).await.map(drop))
        }
        LayerOff { fb, from, to } => {
            let channel = channel_of_framebuffer(*fb);
            let from_ = layer(*from)?;
            let to_ = match to {
                Some(t) => layer(*t)?,
                None => from_,
            };
            if to_ < from_ {
                return Err(wording::LAYER_RANGE_REVERSED.into());
            }
            if to.is_none() {
                return done(playout.out_layer(&channel, from_).await.map(drop));
            }
            let (mut off, mut empty) = (0u32, 0u32);
            for l in from_..=to_ {
                match playout.out_layer(&channel, l).await {
                    Ok(_) => off += 1,
                    Err(e) if e.kind == crate::playout::ErrorKind::NotOnAir => empty += 1,
                    // A channel that is held, not running or gone: the same for every layer.
                    Err(e) => return Ok(Outcome::Refused(e.message)),
                }
            }
            Ok(Outcome::Note(crate::playout::wording::fill(
                wording::LAYERS_OFF,
                &[("off", &off.to_string()), ("empty", &empty.to_string())],
            )))
        }
        Clra { .. } => match playout.clear_all().await {
            Ok(outcome) if outcome.failed.is_empty() => Ok(Outcome::Done),
            Ok(outcome) => Ok(Outcome::Note(
                outcome
                    .failed
                    .iter()
                    .map(|(ch, note)| format!("Channel {ch}: {note}"))
                    .collect::<Vec<_>>()
                    .join("; "),
            )),
            Err(e) => Ok(Outcome::Refused(e.message)),
        },
        Uncue { .. } | UncueAll => Ok(Outcome::Ignored(wording::NOT_SUPPORTED)),
        Gpi { n, state } => match gpi_take_id(*n, *state) {
            None => Ok(Outcome::Ignored("GPI state 0")),
            Some(n) => {
                let n = take_id(n)?;
                done(playout.takeid_take_at(n, None).await.map(drop))
            }
        },
    }
}
