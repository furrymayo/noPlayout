//! `noplayout-oracle send-ref`: the plain reference sender for the differential alpha round
//! trip (D-036, ADR 0103). It puts the ideal frame-oracle picture on the wire through grafton
//! and the NDI runtime, with no noPlayout output code in the path: the pixels come from
//! [`crate::layout::paint`] (the receiver's own reference encoder) converted to the layout's
//! wire rows here, the timecode is `tc(k)` like noPlayout's so the receiver's pairing and
//! judged-frame logic run unchanged, and the pacing is a sleep-until-deadline loop whose
//! quality is not judged (the receiver's rows on a reference run are informational; only its
//! alpha round trip is used).
//!
//! Frame `k` carries paint `n = k + 1` with `s = k · P` µs (one paint per slot, mode A), so a
//! reference run also reads as a clean run on the dump path's rows.

use crate::layout;
use crate::receiver::{Fill, Layout, RunError};
use noplayout_frames::clock::{self, Rate};
use noplayout_ndi::{Frame, Grafton, PixelFormat, Runtime as _, Sender, SenderConfig};
use std::io::Read;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

/// How a reference run is made.
#[derive(Debug, Clone)]
pub struct SendOptions {
    /// The source name (`<name>` for Fill+Alpha, `<name> FILL` / `<name> KEY` for FILL + KEY).
    pub name: String,
    pub layout: Layout,
    pub fill: Fill,
    pub rate: Rate,
    pub width: u32,
    pub height: u32,
    /// Frames to send; 0 = until stdin reaches EOF (or the process is interrupted).
    pub frames: u64,
}

impl SendOptions {
    pub fn new(name: &str, layout: Layout) -> Self {
        SendOptions {
            name: name.to_owned(),
            layout,
            fill: layout.default_fill(),
            rate: Rate::P5994,
            width: 1920,
            height: 1080,
            frames: 0,
        }
    }
}

/// `c / a` back to the straight colour, rounded (the oracle's own arithmetic, not
/// noPlayout's LUT): the ramp's white is exact, `255`, at every `a > 0`.
fn unpremultiply(c: u8, a: u8) -> u8 {
    let (c, a) = (u32::from(c), u32::from(a));
    (c * 255 + a / 2)
        .checked_div(a)
        .map_or(0, |v| v.min(255) as u8)
}

/// The wire pixels of paint `(n, s_us)`: the FILL (or Fill+Alpha) plane and, for FILL + KEY,
/// the KEY plane (BGRX, R = G = B = A, M2-D1).
pub fn wire_frames(
    layout: Layout,
    fill: Fill,
    w: u32,
    h: u32,
    n: u32,
    s_us: u64,
) -> (Vec<u8>, Option<Vec<u8>>) {
    let mut p = vec![0u8; (w * h * 4) as usize];
    layout::paint(&mut p, w, h, n, s_us, n);
    let key = match layout {
        Layout::FillAlpha => None,
        Layout::FillKey => Some(
            p.as_chunks::<4>()
                .0
                .iter()
                .flat_map(|px| [px[3], px[3], px[3], 255])
                .collect(),
        ),
    };
    for px in p.as_chunks_mut::<4>().0 {
        let a = px[3];
        if fill == Fill::Unshaped {
            for c in &mut px[..3] {
                *c = unpremultiply(*c, a);
            }
        }
        if layout == Layout::FillKey {
            px[3] = 255;
        }
    }
    (p, key)
}

/// Send the reference until `frames` are out or stdin ends; returns the frames sent per plane.
/// Prints progress to stderr.
pub fn run(opts: &SendOptions) -> Result<u64, RunError> {
    let rt = Grafton::new()
        .detect_runtime()
        .map_err(RunError::RuntimeMissing)?;
    let other = RunError::Other;
    let format = match opts.layout {
        Layout::FillAlpha => PixelFormat::Bgra,
        Layout::FillKey => PixelFormat::Bgrx,
    };
    let cfg = |name: String| SenderConfig {
        name,
        rate_num: opts.rate.num,
        rate_den: opts.rate.den,
    };
    let names = opts.layout.sources(&opts.name);
    let mut senders: Vec<Box<dyn Sender>> = Vec::new();
    for n in &names {
        senders.push(
            rt.create_sender(&cfg(n.clone()))
                .map_err(|e| other(e.to_string()))?,
        );
    }
    eprintln!(
        "noplayout-oracle: send-ref {names:?} {:?} {:?} {}x{} at {}/{} (NDI runtime {})",
        opts.layout,
        opts.fill,
        opts.width,
        opts.height,
        opts.rate.num,
        opts.rate.den,
        rt.version()
    );

    let stop = Arc::new(AtomicBool::new(false));
    if opts.frames == 0 {
        // Until stdin ends: the harness closes the pipe when its receiver is done.
        let stop = stop.clone();
        std::thread::spawn(move || {
            let mut sink = [0u8; 256];
            while matches!(std::io::stdin().lock().read(&mut sink), Ok(n) if n > 0) {}
            stop.store(true, Ordering::Relaxed);
        });
    }
    let u0_100ns = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| (d.as_nanos() / 100) as i64);
    let epoch = Instant::now();
    let mut k = 0u64;
    let mut last_progress = Instant::now();
    while !stop.load(Ordering::Relaxed) && (opts.frames == 0 || k < opts.frames) {
        let deadline = epoch + Duration::from_nanos(clock::t_k(0, k, opts.rate));
        if let Some(wait) = deadline.checked_duration_since(Instant::now()) {
            std::thread::sleep(wait);
        }
        let n = (k + 1) as u32;
        let s_us = (u128::from(k) * u128::from(opts.rate.den) * 1_000_000
            / u128::from(opts.rate.num)) as u64;
        let (fill, key) = wire_frames(opts.layout, opts.fill, opts.width, opts.height, n, s_us);
        let tc = clock::tc_k(u0_100ns, k, opts.rate);
        for (sender, data) in senders.iter_mut().zip([Some(fill), key]) {
            let Some(data) = data else { continue };
            // One fresh paint per frame; the displaced frame the SDK hands back is dropped
            // (simplicity over reuse here) and no metadata is attached.
            let frame = Frame {
                width: opts.width,
                height: opts.height,
                format,
                rate_num: opts.rate.num,
                rate_den: opts.rate.den,
                timecode_100ns: tc,
                metadata: String::new(),
                data,
            };
            sender
                .submit(frame)
                .map_err(|e| other(format!("submit of frame {k}: {e}")))?;
        }
        k += 1;
        if last_progress.elapsed() > Duration::from_secs(10) {
            last_progress = Instant::now();
            eprintln!(
                "noplayout-oracle: send-ref {k} frames sent, {:.1} s",
                epoch.elapsed().as_secs_f64()
            );
        }
    }
    // Drain the SDK so the frame it holds is released before the senders are dropped.
    for sender in &mut senders {
        let _ = sender.reclaim();
    }
    eprintln!(
        "noplayout-oracle: send-ref done, {k} frames per plane in {:.1} s",
        epoch.elapsed().as_secs_f64()
    );
    Ok(k)
}
