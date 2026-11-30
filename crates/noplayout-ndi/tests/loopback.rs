//! Sender → receiver loopback on one machine with the real NDI runtime (A5): 120 frames of a
//! known pattern as Fill+Alpha (BGRA) and as FILL + KEY (BGRX, KEY R = G = B = A), received
//! back; size, FourCC, timecode steps, metadata and pixel equality are checked. Without a
//! runtime the test prints `skipped: NDI runtime not found (searched …)` and returns.
//!
//! Function check only, not a timing gate (the sender is paced by a plain sleep).

use noplayout_ndi::{
    Frame, Grafton, GraftonRuntime, PixelFormat, Runtime, SenderConfig, metadata_xml,
    parse_metadata, skipped_line,
};
use std::time::{Duration, Instant};

const W: u32 = 320;
const H: u32 = 180;
const FRAMES: u64 = 120;
const RATE: (u32, u32) = (60000, 1001);
const PERIOD_100NS: i64 = 166_833; // floor(1001·10⁷/60000)
const U0: i64 = 17_000_000_000_000_000;

fn tc(k: u64) -> i64 {
    U0 + ((k as i128 * 1001 * 10_000_000) / 60000) as i64
}

/// Premultiplied BGRA test picture for slot `k`: a diagonal alpha ramp and a moving bar.
fn paint(k: u64) -> Vec<u8> {
    let mut p = vec![0u8; (W * H * 4) as usize];
    for y in 0..H as usize {
        for x in 0..W as usize {
            let a = ((x + y) * 255 / (W + H) as usize) as u8;
            let bar = (k as usize * 3) % W as usize;
            let (b, g, r) = if (x / 8) == (bar / 8) {
                (a, 0, 0)
            } else {
                (0, a / 2, a)
            };
            let i = (y * W as usize + x) * 4;
            p[i..i + 4].copy_from_slice(&[b, g, r, a]);
        }
    }
    p
}

/// FILL (BGRX, straight RGB) and KEY (1 bpp) of `paint(k)`.
fn fill_key(k: u64) -> (Vec<u8>, Vec<u8>) {
    let src = paint(k);
    let mut fill = Vec::with_capacity(src.len());
    let mut key = Vec::with_capacity(src.len() / 4);
    for p in src.as_chunks::<4>().0 {
        let a = u32::from(p[3]);
        for &c in &p[..3] {
            fill.push(match a {
                0 => 0,
                a => ((u32::from(c) * 255 + a / 2) / a).min(255) as u8,
            });
        }
        fill.push(255);
        key.push(p[3]);
    }
    (fill, key)
}

fn expand_key(key: &[u8]) -> Vec<u8> {
    key.iter().flat_map(|&a| [a, a, a, 255]).collect()
}

struct Stats {
    received: u64,
    tc_steps_ok: u64,
    tc_steps_bad: u64,
    pixel_mismatch: u64,
    metadata_bad: u64,
    first_k: Option<u64>,
    last_k: Option<u64>,
    fourcc: u32,
    size: (u32, u32),
}

/// Send `FRAMES` frames named `name` in `format` (pixels from `pixels(k)`), receive them on a
/// receiver in the same process, and compare.
fn run_one(
    rt: &GraftonRuntime,
    name: &str,
    format: PixelFormat,
    pixels: &dyn Fn(u64) -> Vec<u8>,
) -> Stats {
    let cfg = SenderConfig {
        name: name.to_owned(),
        rate_num: RATE.0,
        rate_den: RATE.1,
    };
    let mut sender = rt.create_sender(&cfg).expect("sender");
    let source = rt
        .find_source(name, Duration::from_secs(10))
        .expect("finder")
        .unwrap_or_else(|| {
            panic!(
                "source {name:?} not found; visible: {:?}",
                rt.list_sources(Duration::from_secs(2)).unwrap_or_default()
            )
        });
    let rx = rt.receiver(source).expect("receiver");

    // Let the receiver connect: send a lead-in of frames until it reports a connection.
    let connect_deadline = Instant::now() + Duration::from_secs(15);
    let mut k = 0u64;
    let mut spare: Vec<Frame> = Vec::new();
    let send = |k: u64, spare: &mut Vec<Frame>, sender: &mut Box<dyn noplayout_ndi::Sender>| {
        let mut f = spare
            .pop()
            .filter(|f| f.fits(W, H, format))
            .unwrap_or_else(|| Frame::new(W, H, format, &cfg));
        f.data.copy_from_slice(&pixels(k));
        f.timecode_100ns = tc(k);
        f.metadata = metadata_xml(k, 1, k + 1000);
        if let Some(back) = sender.submit(f).expect("submit") {
            spare.push(back);
        }
    };
    while sender.connection_count().unwrap_or(0) == 0 {
        assert!(
            Instant::now() < connect_deadline,
            "{name}: receiver never connected"
        );
        send(k, &mut spare, &mut sender);
        k += 1;
        std::thread::sleep(Duration::from_millis(17));
    }
    // Drain whatever arrived during the lead-in, then the measured run.
    let lead_in_end = k;
    let mut st = Stats {
        received: 0,
        tc_steps_ok: 0,
        tc_steps_bad: 0,
        pixel_mismatch: 0,
        metadata_bad: 0,
        first_k: None,
        last_k: None,
        fourcc: 0,
        size: (0, 0),
    };
    let mut prev_tc: Option<i64> = None;
    let run_end = lead_in_end + FRAMES;
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut next_send = Instant::now();
    while Instant::now() < deadline && st.received < FRAMES {
        if k < run_end && Instant::now() >= next_send {
            send(k, &mut spare, &mut sender);
            k += 1;
            next_send += Duration::from_micros(16_683);
        }
        if let Some(f) = rx.capture_video(Duration::from_millis(5)).expect("capture") {
            let Some((rk, inc, paint_seq)) = f.metadata.as_deref().and_then(parse_metadata) else {
                st.metadata_bad += 1;
                continue;
            };
            if rk < lead_in_end {
                continue; // lead-in frame
            }
            if inc != 1 || paint_seq != rk + 1000 {
                st.metadata_bad += 1;
            }
            st.received += 1;
            st.fourcc = f.fourcc;
            st.size = (f.width, f.height);
            st.first_k.get_or_insert(rk);
            st.last_k = Some(rk);
            if f.timecode_100ns != tc(rk) {
                st.tc_steps_bad += 1;
            } else if let Some(p) = prev_tc {
                // Steps are exactly one period or one period ± 1 tick (floor arithmetic).
                let d = f.timecode_100ns - p;
                let per = d / PERIOD_100NS.max(1);
                let rem = d - per * PERIOD_100NS;
                if per >= 1 && (0..=per).contains(&rem) {
                    st.tc_steps_ok += 1;
                } else {
                    st.tc_steps_bad += 1;
                }
            }
            prev_tc = Some(f.timecode_100ns);
            if f.data != pixels(rk) {
                st.pixel_mismatch += 1;
            }
        }
    }
    sender.reclaim();
    st
}

#[test]
fn sender_to_receiver_loopback_fill_alpha_and_fill_key() {
    let rt = match Grafton::new().detect_runtime() {
        Ok(rt) => rt,
        Err(m) => {
            println!("{}", skipped_line(&m));
            return;
        }
    };
    println!("NDI runtime {}", rt.version());
    let tag = std::process::id();

    // Fill + Alpha: one BGRA source, premultiplied as rendered (Shaped row; the pixel check
    // is byte equality either way).
    let name = format!("NOPLAYOUT loopback {tag}");
    let fa = run_one(&rt, &name, PixelFormat::Bgra, &paint);
    println!(
        "FillAlpha: received {} of {FRAMES} ({}x{}, fourcc {:#x}), k {:?}..{:?}, tc steps ok {} bad {}, \
         pixel mismatches {}, metadata bad {}",
        fa.received,
        fa.size.0,
        fa.size.1,
        fa.fourcc,
        fa.first_k,
        fa.last_k,
        fa.tc_steps_ok,
        fa.tc_steps_bad,
        fa.pixel_mismatch,
        fa.metadata_bad
    );
    assert_eq!(fa.size, (W, H));
    assert_eq!(fa.fourcc, PixelFormat::Bgra.fourcc(), "BGRA on the wire");
    assert!(
        fa.received >= FRAMES * 9 / 10,
        "most frames arrive on loopback"
    );
    assert_eq!(fa.tc_steps_bad, 0);
    assert_eq!(
        fa.pixel_mismatch, 0,
        "BGRA pixels are received byte for byte"
    );
    assert_eq!(fa.metadata_bad, 0);

    // Separate FILL and KEY: two BGRX sources; KEY is R = G = B = A, X = 255.
    let fill_name = format!("NOPLAYOUT loopback {tag} FILL");
    let key_name = format!("NOPLAYOUT loopback {tag} KEY");
    let fill = run_one(&rt, &fill_name, PixelFormat::Bgrx, &|k| fill_key(k).0);
    let key = run_one(&rt, &key_name, PixelFormat::Bgrx, &|k| {
        expand_key(&fill_key(k).1)
    });
    for (label, s) in [("FILL", &fill), ("KEY", &key)] {
        println!(
            "{label}: received {} of {FRAMES} ({}x{}, fourcc {:#x}), k {:?}..{:?}, tc steps ok {} bad {}, \
             pixel mismatches {}, metadata bad {}",
            s.received,
            s.size.0,
            s.size.1,
            s.fourcc,
            s.first_k,
            s.last_k,
            s.tc_steps_ok,
            s.tc_steps_bad,
            s.pixel_mismatch,
            s.metadata_bad
        );
        assert_eq!(s.size, (W, H));
        assert_eq!(
            s.fourcc,
            PixelFormat::Bgrx.fourcc(),
            "{label}: BGRX on the wire"
        );
        assert!(s.received >= FRAMES * 9 / 10, "{label}: most frames arrive");
        assert_eq!(s.tc_steps_bad, 0, "{label}");
        assert_eq!(s.pixel_mismatch, 0, "{label}: pixels byte for byte");
        assert_eq!(s.metadata_bad, 0, "{label}");
    }
    // KEY R = G = B = A, X = 255 as expanded: check one frame's bytes directly.
    let k1 = expand_key(&fill_key(7).1);
    for p in k1.as_chunks::<4>().0 {
        assert!(p[0] == p[1] && p[1] == p[2] && p[3] == 255);
    }
}
