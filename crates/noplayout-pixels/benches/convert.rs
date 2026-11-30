//! `cargo bench -p noplayout-pixels`: ms per frame for each of M2-D1's four conversion rows
//! at 1080p and 2160p, single-threaded and with the two-thread split, plus the KEY expansion
//! and the monitor helper. A plain `harness = false` bench on `std::time::Instant` (ADR 0081:
//! no criterion in the graph). Budget (PLAN §2.10.1): ≤ 3 ms per 1080p frame per row on
//! Apple Silicon.
//!
//! `cargo bench -p noplayout-pixels -- --iterations 300` changes the sample count.

use noplayout_pixels::monitor::Monitor;
use noplayout_pixels::{FillType, Layout, SPLIT_PIXELS, convert_with, expand_key};
use std::time::Instant;

fn source(w: u32, h: u32) -> Vec<u8> {
    // A moving-graphic-like mix: transparent background, opaque areas, antialiased edges.
    let mut src = vec![0u8; (w * h * 4) as usize];
    for (i, px) in src.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let a = match i % 7 {
            0..=2 => 0u8,
            3..=5 => 255,
            _ => 128,
        };
        px.copy_from_slice(&[a / 2, a / 3, a / 4, a]);
    }
    src
}

fn stats(mut t: Vec<f64>) -> (f64, f64, f64) {
    t.sort_by(f64::total_cmp);
    let q = |p: f64| t[((t.len() - 1) as f64 * p).round() as usize];
    (q(0.5), q(0.95), q(1.0))
}

fn time(iters: usize, mut f: impl FnMut()) -> (f64, f64, f64) {
    // Warm up (page in the LUT and the output allocation path).
    for _ in 0..3 {
        f();
    }
    let mut v = Vec::with_capacity(iters);
    for _ in 0..iters {
        let t = Instant::now();
        f();
        v.push(t.elapsed().as_secs_f64() * 1e3);
    }
    stats(v)
}

fn line(name: &str, (p50, p95, max): (f64, f64, f64)) {
    println!("{name:<52} {p50:>8.3} {p95:>8.3} {max:>8.3}");
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut iters = 200usize;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "--iterations"
            && let Some(n) = it.next()
        {
            iters = n.parse().expect("--iterations N");
        }
        // `cargo bench` passes `--bench`; ignore it and anything else.
    }
    let rows = [
        (
            "FillAlpha + Unshaped",
            Layout::FillAlpha,
            FillType::Unshaped,
        ),
        ("FillAlpha + Shaped", Layout::FillAlpha, FillType::Shaped),
        ("FillKey + Shaped", Layout::FillKey, FillType::Shaped),
        (
            "FillKey + Unshaped (M1 dump path)",
            Layout::FillKey,
            FillType::Unshaped,
        ),
    ];
    println!(
        "noplayout-pixels bench: {iters} iterations, ms per frame (p50 / p95 / max); \
         SPLIT_PIXELS = {SPLIT_PIXELS}"
    );
    for (w, h) in [(1920u32, 1080u32), (3840, 2160)] {
        let src = source(w, h);
        let default_split = (w * h) as usize >= SPLIT_PIXELS;
        println!();
        println!(
            "{:<52} {:>8} {:>8} {:>8}",
            format!(
                "{w}x{h} (default: {})",
                if default_split { "split" } else { "1 thread" }
            ),
            "p50",
            "p95",
            "max"
        );
        for (name, layout, ft) in rows {
            let t1 = time(iters, || {
                std::hint::black_box(convert_with(&src, w, h, w * 4, layout, ft, false));
            });
            line(&format!("{name} [1 thread]"), t1);
            if ft == FillType::Unshaped {
                let t2 = time(iters, || {
                    std::hint::black_box(convert_with(&src, w, h, w * 4, layout, ft, true));
                });
                line(&format!("{name} [2 threads]"), t2);
            }
        }
        if (w, h) == (1920, 1080) {
            let key: Vec<u8> = src.as_chunks::<4>().0.iter().map(|p| p[3]).collect();
            let mut out = vec![0u8; key.len() * 4];
            let t = time(iters, || {
                expand_key(&key, &mut out);
                std::hint::black_box(&out);
            });
            line("KEY expand to BGRX (sender thread)", t);
            let mut m = Monitor::new(480, 270, 80);
            let t = time(iters, || {
                std::hint::black_box(m.encode(&src, w, h).unwrap());
            });
            line("Monitor: checkerboard + 480x270 + JPEG q80", t);
        }
    }
}
