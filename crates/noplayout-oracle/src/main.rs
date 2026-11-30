//! `noplayout-oracle <dump-dir> --mode A|B [--rate 60000/1001] [--warmup 120]`: decode an
//! output-process paint dump and judge it against PLAN §5.5. Prints one JSON report; exits 0
//! on pass, 1 on fail, 2 on a usage or read error.
//!
//! `noplayout-oracle receive --name "NOPLAYOUT Main" [--layout fill-alpha|fill-key]
//! [--fill shaped|unshaped] --mode A|B [--rate n/d] [--warmup 120] [--frames N] [--size WxH]
//! [--find-timeout S] [--lead-in-timeout S] [--frame-timeout S] [--stream FILE]`: the same
//! judgement at an NDI receiver (M2 task 7, ADR 0094) plus the receiver checks; the report
//! has the dump path's keys and a `receiver` object. Exit codes as above, and 3 when no NDI
//! runtime is installed (after printing `skipped: NDI runtime not found (searched …)`).

use noplayout_oracle::analyze::{Mode, Spec, analyze};
use noplayout_oracle::receiver::{self, Fill, Layout, Options, RunError};
use std::path::PathBuf;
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
    let usage = "usage: noplayout-oracle <dump-dir> --mode A|B [--rate n/d] [--warmup N] | \
                 noplayout-oracle receive --name NAME … (see the crate docs)";
    let mut dir = None;
    let mut spec = Spec {
        mode: Mode::A,
        num: 60000,
        den: 1001,
        warmup: 120,
    };
    let mut args = args.into_iter();
    while let Some(a) = args.next() {
        let mut value = || args.next().ok_or(format!("{a} needs a value"));
        match a.as_str() {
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

fn receive(args: &[String]) -> Result<Verdict, String> {
    let spec = Spec {
        mode: Mode::A,
        num: 60000,
        den: 1001,
        warmup: 120,
    };
    let mut name = None;
    let mut layout = Layout::FillAlpha;
    let mut fill = None;
    let mut o = Options::new(spec, "", layout);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = || it.next().cloned().ok_or(format!("{a} needs a value"));
        match a.as_str() {
            "--name" => name = Some(value()?),
            "--layout" => {
                layout = match value()?.as_str() {
                    "fill-alpha" => Layout::FillAlpha,
                    "fill-key" => Layout::FillKey,
                    l => return Err(format!("bad layout {l} (fill-alpha | fill-key)")),
                }
            }
            "--fill" => {
                fill = Some(match value()?.as_str() {
                    "shaped" => Fill::Shaped,
                    "unshaped" => Fill::Unshaped,
                    f => return Err(format!("bad fill {f} (shaped | unshaped)")),
                })
            }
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
            "--size" => {
                let v = value()?;
                (o.width, o.height) = v
                    .split_once('x')
                    .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
                    .ok_or(format!("bad size {v}"))?;
            }
            "--find-timeout" => o.find_timeout = secs(&value()?, "find-timeout")?,
            "--lead-in-timeout" => o.lead_in_timeout = secs(&value()?, "lead-in-timeout")?,
            "--frame-timeout" => o.frame_timeout = secs(&value()?, "frame-timeout")?,
            "--stream" => o.stream = Some(PathBuf::from(value()?)),
            other => return Err(format!("receive: unknown argument {other}")),
        }
    }
    o.name = name.ok_or("receive needs --name")?;
    o.layout = layout;
    o.fill = fill.unwrap_or(layout.default_fill());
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
