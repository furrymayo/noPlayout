//! `noplayout-oracle <dump-dir> --mode A|B [--rate 60000/1001] [--warmup 120] [--size WxH]`:
//! decode an output-process paint dump and judge it against PLAN §5.5. Prints one JSON report;
//! exits 0 on pass, 1 on fail, 2 on a usage or read error. The row's geometry is read from the
//! dump's frames (`--size` may only confirm it: refused when it disagrees or the frames are mixed,
//! and never used for an empty dump); it is part of the
//! row identity the D-038 exception is bound to (ADR 0110), never assumed.
//!
//! `noplayout-oracle receive --name "NOPLAYOUT Main" [--layout fill-alpha|fill-key]
//! [--fill shaped|unshaped] --mode A|B [--rate n/d] [--warmup 120] [--frames N] [--size WxH]
//! [--find-timeout S] [--lead-in-timeout S] [--frame-timeout S] [--stream FILE]
//! [--alpha-reference FILE]`: the same judgement at an NDI receiver (M2 task 7, ADR 0094)
//! plus the receiver checks; the report has the dump path's keys and a `receiver` object.
//! `--alpha-reference` is a report of this receiver's own run against `send-ref` (same
//! layout, fill, size and rate; refused otherwise) and makes the alpha round trip
//! differential (D-036, ADR 0103). Exit codes as above, and 3 when no NDI runtime is
//! installed (after printing `skipped: NDI runtime not found (searched …)`).
//!
//! `NOPLAYOUT_ORACLE_FIRST_AIR=1` (both paths): judge as a first-air run, which applies D-038
//! (ADR 0104) to the 1920 × 1080 mode A 60000/1001 row on a macOS arm64 judge (ADR 0110: the
//! geometry comes from the judged frames; any other geometry, or an unknown one, is strict) —
//! up to 3 single-frame repeats per 35,964 judged slots, `repeatBar`/`repeatCap`/`repeatAt`/
//! `partial` in the report; every other check is unchanged. Unset (tests, CI, the fault
//! checks): zero repeats everywhere.
//!
//! `noplayout-oracle send-ref [--name "NOPLAYOUT Reference"] [--layout fill-alpha|fill-key]
//! [--fill shaped|unshaped] [--rate n/d] [--size WxH] [--frames N]`: the plain reference
//! sender (the ideal frame-oracle picture, `tc(k)` on every frame, no noPlayout output code);
//! `--frames 0` (the default) sends until stdin ends. Exit 0, 2 on a usage or SDK error, 3
//! without a runtime.

use noplayout_frames::clock::Rate;
use noplayout_oracle::analyze::{Mode, Spec, analyze};
use noplayout_oracle::receiver::{self, AlphaReference, Fill, Layout, Options, RunError};
use noplayout_oracle::send_ref::{self, SendOptions};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

fn main() -> ExitCode {
    match run() {
        Ok(Verdict::Pass) => ExitCode::SUCCESS,
        Ok(Verdict::Fail) => ExitCode::from(1),
        Ok(Verdict::Skipped) => ExitCode::from(3),
        Err(e) => {
            eprintln!("noplayout-oracle: {e}");
            ExitCode::from(2)
        }
    }
}

enum Verdict {
    Pass,
    Fail,
    Skipped,
}

fn parse_mode(v: &str) -> Result<Mode, String> {
    match v {
        "A" | "a" => Ok(Mode::A),
        "B" | "b" => Ok(Mode::B),
        m => Err(format!("bad mode {m}")),
    }
}

fn parse_rate(v: &str, spec: &mut Spec) -> Result<(), String> {
    let (n, d) = v.split_once('/').unwrap_or((v, "1"));
    spec.num = n.parse().map_err(|_| format!("bad rate {v}"))?;
    spec.den = d.parse().map_err(|_| format!("bad rate {v}"))?;
    Ok(())
}

fn secs(v: &str, what: &str) -> Result<Duration, String> {
    v.parse::<f64>()
        .ok()
        .filter(|s| *s >= 0.0)
        .map(Duration::from_secs_f64)
        .ok_or(format!("bad {what} {v}"))
}

fn run() -> Result<Verdict, String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "receive") {
        return receive(&args[1..]);
    }
    if args.first().is_some_and(|a| a == "send-ref") {
        return send_reference(&args[1..]);
    }
    if args.first().is_some_and(|a| a == "watch") {
        return watch(&args[1..]);
    }
    let usage = "usage: noplayout-oracle <dump-dir> --mode A|B [--rate n/d] [--warmup N] | \
                 noplayout-oracle receive --name NAME … | noplayout-oracle send-ref … (see \
                 the crate docs)";
    let mut dir = None;
    let mut spec = Spec {
        mode: Mode::A,
        num: 60000,
        den: 1001,
        warmup: 120,
        first_air: noplayout_oracle::analyze::first_air_from_env(),
        width: None,
        height: None,
    };
    let mut size: Option<(u32, u32)> = None;
    let mut args = args.into_iter();
    while let Some(a) = args.next() {
        let mut value = || args.next().ok_or(format!("{a} needs a value"));
        match a.as_str() {
            "--size" => size = Some(parse_size(&value()?)?),
            "--print-crops" => {
                let v = value()?;
                let (w, h) = v
                    .split_once('x')
                    .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
                    .ok_or(format!("bad size {v}"))?;
                let c: Vec<String> = noplayout_oracle::layout::crops(w, h)
                    .iter()
                    .map(|r| format!("{},{},{},{}", r[0], r[1], r[2], r[3]))
                    .collect();
                println!("{}", c.join(";"));
                return Ok(Verdict::Pass);
            }
            "--mode" => spec.mode = parse_mode(&value()?)?,
            "--rate" => parse_rate(&value()?, &mut spec)?,
            "--warmup" => {
                let v = value()?;
                spec.warmup = v.parse().map_err(|_| format!("bad warmup {v}"))?;
            }
            s if !s.starts_with("--") && dir.is_none() => dir = Some(PathBuf::from(s)),
            _ => return Err(usage.into()),
        }
    }
    let dir = dir.ok_or(usage)?;
    (spec.width, spec.height) = row_identity(&dir, size)?;
    let (mut frames, mut key_tcs) = noplayout_oracle::dump::read(&dir)
        .map_err(|e| format!("cannot read the dump in {}: {e}", dir.display()))?;
    // The lead-in: slots before the page first painted a readable frame (loading). A dump that
    // never becomes readable is a failure, reported as all frames unreadable.
    let lead_in = frames.iter().position(|f| f.a.is_some()).unwrap_or(0);
    if let Some(first) = frames.get(lead_in) {
        let tc0 = first.tc_100ns;
        key_tcs.retain(|t| *t >= tc0);
    }
    frames.drain(..lead_in);
    let report = analyze(&spec, &frames, &key_tcs);
    eprintln!("noplayout-oracle: {lead_in} lead-in slots dropped");
    match noplayout_oracle::analyze::write_frames_sidecar(
        &frames[spec.warmup.min(frames.len())..],
        None,
    ) {
        Ok(Some(p)) => eprintln!("noplayout-oracle: judged frames written to {p}"),
        Ok(None) => {}
        Err(e) => eprintln!("noplayout-oracle: frames sidecar not written: {e}"),
    }
    println!(
        "{}",
        serde_json::to_string(&report).map_err(|e| e.to_string())?
    );
    Ok(if report.pass {
        Verdict::Pass
    } else {
        Verdict::Fail
    })
}

fn row_identity(
    dir: &Path,
    size: Option<(u32, u32)>,
) -> Result<(Option<u32>, Option<u32>), String> {
    let observed = noplayout_oracle::dump::geometry(dir)
        .map_err(|e| format!("cannot read the dump in {}: {e}", dir.display()))?;
    noplayout_oracle::dump::row_identity(observed, size)
}

fn parse_layout(v: &str) -> Result<Layout, String> {
    match v {
        "fill-alpha" => Ok(Layout::FillAlpha),
        "fill-key" => Ok(Layout::FillKey),
        l => Err(format!("bad layout {l} (fill-alpha | fill-key)")),
    }
}

fn parse_fill(v: &str) -> Result<Fill, String> {
    match v {
        "shaped" => Ok(Fill::Shaped),
        "unshaped" => Ok(Fill::Unshaped),
        f => Err(format!("bad fill {f} (shaped | unshaped)")),
    }
}

fn parse_size(v: &str) -> Result<(u32, u32), String> {
    v.split_once('x')
        .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
        .ok_or(format!("bad size {v}"))
}

/// `watch --name A [--name B …] --status FILE [--interval S]`: hold a receiver on each source
/// and rewrite FILE with what arrives until stdin closes (the show kit's NDI check).
fn watch(args: &[String]) -> Result<Verdict, String> {
    use noplayout_oracle::watch::{WatchOptions, missing_json, watch};
    let mut names = Vec::new();
    let mut status = None;
    let mut interval = Duration::from_millis(250);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = || it.next().cloned().ok_or(format!("{a} needs a value"));
        match a.as_str() {
            "--name" => names.push(value()?),
            "--status" => status = Some(PathBuf::from(value()?)),
            "--interval" => interval = secs(&value()?, "interval")?,
            _ => {
                return Err(
                    "usage: noplayout-oracle watch --name NAME [--name NAME …] --status FILE \
                     [--interval S]"
                        .into(),
                );
            }
        }
    }
    let status = status.ok_or("watch needs --status FILE")?;
    if names.is_empty() {
        return Err("watch needs at least one --name".into());
    }
    let rt = match noplayout_ndi::Grafton::new().detect_runtime() {
        Ok(rt) => rt,
        Err(m) => {
            std::fs::write(&status, missing_json(&m))
                .map_err(|e| format!("{}: {e}", status.display()))?;
            println!("{}", noplayout_ndi::skipped_line(&m));
            return Ok(Verdict::Skipped);
        }
    };
    watch(
        &WatchOptions {
            names,
            status,
            interval,
        },
        rt,
    )?;
    Ok(Verdict::Pass)
}

fn receive(args: &[String]) -> Result<Verdict, String> {
    // The receiver fills the row's geometry in from the frames it actually received
    // (`receiver::judge`, ADR 0110); `--size` is what they must measure.
    let spec = Spec {
        mode: Mode::A,
        num: 60000,
        den: 1001,
        warmup: 120,
        first_air: noplayout_oracle::analyze::first_air_from_env(),
        width: None,
        height: None,
    };
    let mut name = None;
    let mut layout = Layout::FillAlpha;
    let mut fill = None;
    let mut alpha_reference = None;
    let mut o = Options::new(spec, "", layout);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = || it.next().cloned().ok_or(format!("{a} needs a value"));
        match a.as_str() {
            "--name" => name = Some(value()?),
            "--layout" => layout = parse_layout(&value()?)?,
            "--fill" => fill = Some(parse_fill(&value()?)?),
            "--mode" => o.spec.mode = parse_mode(&value()?)?,
            "--rate" => parse_rate(&value()?, &mut o.spec)?,
            "--warmup" => {
                let v = value()?;
                o.spec.warmup = v.parse().map_err(|_| format!("bad warmup {v}"))?;
            }
            "--frames" => {
                let v = value()?;
                o.frames = v.parse().map_err(|_| format!("bad frames {v}"))?;
            }
            "--size" => (o.width, o.height) = parse_size(&value()?)?,
            "--find-timeout" => o.find_timeout = secs(&value()?, "find-timeout")?,
            "--lead-in-timeout" => o.lead_in_timeout = secs(&value()?, "lead-in-timeout")?,
            "--frame-timeout" => o.frame_timeout = secs(&value()?, "frame-timeout")?,
            "--stream" => o.stream = Some(PathBuf::from(value()?)),
            "--alpha-reference" => alpha_reference = Some(PathBuf::from(value()?)),
            other => return Err(format!("receive: unknown argument {other}")),
        }
    }
    o.name = name.ok_or("receive needs --name")?;
    o.layout = layout;
    o.fill = fill.unwrap_or(layout.default_fill());
    // Checked against the options above before anything is received (D-036): a reference
    // for another layout, fill, size or rate is a usage error, exit 2.
    if let Some(p) = &alpha_reference {
        o.alpha_reference = Some(AlphaReference::load(p, &o)?);
    }
    match receiver::run(&o) {
        Ok(r) => {
            println!("{}", serde_json::to_string(&r).map_err(|e| e.to_string())?);
            Ok(if r.report.pass {
                Verdict::Pass
            } else {
                Verdict::Fail
            })
        }
        Err(RunError::RuntimeMissing(m)) => {
            println!("{}", noplayout_ndi::skipped_line(&m));
            Ok(Verdict::Skipped)
        }
        Err(RunError::Other(e)) => Err(e),
    }
}

fn send_reference(args: &[String]) -> Result<Verdict, String> {
    let mut o = SendOptions::new("NOPLAYOUT Reference", Layout::FillAlpha);
    let mut fill = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = || it.next().cloned().ok_or(format!("{a} needs a value"));
        match a.as_str() {
            "--name" => o.name = value()?,
            "--layout" => o.layout = parse_layout(&value()?)?,
            "--fill" => fill = Some(parse_fill(&value()?)?),
            "--rate" => {
                let mut spec = Spec {
                    mode: Mode::A,
                    num: 0,
                    den: 1,
                    warmup: 0,
                    first_air: false,
                    width: None,
                    height: None,
                };
                parse_rate(&value()?, &mut spec)?;
                o.rate = Rate {
                    num: spec.num,
                    den: spec.den,
                };
            }
            "--size" => (o.width, o.height) = parse_size(&value()?)?,
            "--frames" => {
                let v = value()?;
                o.frames = v.parse().map_err(|_| format!("bad frames {v}"))?;
            }
            other => return Err(format!("send-ref: unknown argument {other}")),
        }
    }
    o.fill = fill.unwrap_or(o.layout.default_fill());
    if o.rate.num == 0 || o.rate.den == 0 {
        return Err("send-ref: bad rate".into());
    }
    match send_ref::run(&o) {
        Ok(sent) => {
            println!(
                "{}",
                serde_json::json!({"sent": sent, "name": o.name, "layout": o.layout, "fill": o.fill})
            );
            Ok(Verdict::Pass)
        }
        Err(RunError::RuntimeMissing(m)) => {
            println!("{}", noplayout_ndi::skipped_line(&m));
            Ok(Verdict::Skipped)
        }
        Err(RunError::Other(e)) => Err(e),
    }
}
