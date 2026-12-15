//! Additive M5 judge (ADR 0167). Pixels only; no NDI metadata or monitor JPEGs.
//! All buffers are tightly packed premultiplied BGRA after explicit normalization.
use serde::{Deserialize, Serialize};

pub const LSB: u8 = 2;
pub const PATCH_WIDTH: u32 = 512;
pub const PATCH_HEIGHT: u32 = 32;

#[derive(Clone, Copy)]
pub struct Pixels<'a> {
    pub bgra: &'a [u8],
    pub width: u32,
    pub height: u32,
}
impl Pixels<'_> {
    fn validate(self) -> Result<(), String> {
        let count = u64::from(self.width) * u64::from(self.height);
        if count == 0 || count > 16_777_216 || count * 4 != self.bgra.len() as u64 {
            return Err("empty, oversized or truncated BGRA raster".into());
        }
        Ok(())
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Patch {
    pub fixture: u8,
    pub revision: u32,
    pub action: u32,
    pub segment: u8,
    pub time_us: u64,
}
fn crc(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for b in bytes {
        crc ^= u32::from(*b);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb88320u32.wrapping_mul(crc & 1));
        }
    }
    !crc
}
fn packet(patch: Patch) -> [u8; 32] {
    let mut b = [0; 32];
    b[..4].copy_from_slice(b"M5T1");
    b[4] = patch.fixture;
    b[5] = patch.segment;
    b[6..10].copy_from_slice(&patch.revision.to_le_bytes());
    b[10..14].copy_from_slice(&patch.action.to_le_bytes());
    b[14..22].copy_from_slice(&patch.time_us.to_le_bytes());
    let sum = crc(&b[..28]);
    b[28..].copy_from_slice(&sum.to_le_bytes());
    b
}
/// Reference encoder for test-only observers. R must call from its single evaluation sample.
/// Never injected into ordinary exports. Fixed exclusion is [0,0,512,32], no custom masks.
pub fn paint_patch(bytes: &mut [u8], width: u32, height: u32, patch: Patch) -> Result<(), String> {
    Pixels {
        bgra: bytes,
        width,
        height,
    }
    .validate()?;
    if width < PATCH_WIDTH || height < PATCH_HEIGHT {
        return Err("raster cannot hold timeline patch".into());
    }
    for (i, b) in packet(patch).iter().enumerate() {
        for bit in 0..8 {
            let n = i * 8 + bit;
            let level = if b & (1 << bit) == 0 { 0 } else { 255 };
            for dy in 0..8 {
                for dx in 0..8 {
                    let pos = (((n / 64 * 8 + dy) * width as usize) + n % 64 * 8 + dx) * 4;
                    bytes[pos..pos + 4].copy_from_slice(&[level, level, level, 255]);
                }
            }
        }
    }
    Ok(())
}
pub fn decode_patch(pixels: Pixels<'_>) -> Result<Patch, String> {
    pixels.validate()?;
    if pixels.width < PATCH_WIDTH || pixels.height < PATCH_HEIGHT {
        return Err("raster cannot hold timeline patch".into());
    }
    let mut b = [0u8; 32];
    for n in 0..256 {
        let mut sum = 0u32;
        for dy in 2..6 {
            for dx in 2..6 {
                let pos = (((n / 64 * 8 + dy) * pixels.width as usize) + n % 64 * 8 + dx) * 4;
                sum += pixels.bgra[pos..pos + 3]
                    .iter()
                    .map(|v| u32::from(*v))
                    .sum::<u32>();
            }
        }
        let mean = sum / 48;
        if mean > 192 {
            b[n / 8] |= 1 << (n % 8);
        } else if mean >= 64 {
            return Err("ambiguous timeline patch cell".into());
        }
    }
    if &b[..4] != b"M5T1"
        || b[22..28] != [0; 6]
        || crc(&b[..28]) != u32::from_le_bytes(b[28..32].try_into().unwrap())
    {
        return Err("timeline patch magic/version/checksum mismatch".into());
    }
    Ok(Patch {
        fixture: b[4],
        segment: b[5],
        revision: u32::from_le_bytes(b[6..10].try_into().unwrap()),
        action: u32::from_le_bytes(b[10..14].try_into().unwrap()),
        time_us: u64::from_le_bytes(b[14..22].try_into().unwrap()),
    })
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Comparison {
    pub passed: bool,
    pub max_error: u8,
    pub failed_components: u64,
    pub compared_components: u64,
}
/// Literal ±2 per component, including edges/alpha. The ONLY omitted region is the fixed patch.
pub fn compare(reference: Pixels<'_>, actual: Pixels<'_>) -> Result<Comparison, String> {
    reference.validate()?;
    actual.validate()?;
    if (reference.width, reference.height) != (actual.width, actual.height) {
        return Err("raster mismatch".into());
    }
    if reference.width <= PATCH_WIDTH && reference.height <= PATCH_HEIGHT {
        return Err("no content outside patch".into());
    }
    let mut report = Comparison {
        passed: true,
        max_error: 0,
        failed_components: 0,
        compared_components: 0,
    };
    for (i, (r, a)) in reference.bgra.iter().zip(actual.bgra).enumerate() {
        let pixel = i / 4;
        if pixel % (reference.width as usize) < PATCH_WIDTH as usize
            && pixel / (reference.width as usize) < PATCH_HEIGHT as usize
        {
            continue;
        }
        let d = r.abs_diff(*a);
        report.max_error = report.max_error.max(d);
        report.compared_components += 1;
        report.failed_components += u64::from(d > LSB);
    }
    report.passed = report.failed_components == 0 && report.compared_components > 0;
    Ok(report)
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Judgement {
    pub absolute: Comparison,
    pub differential: Option<Comparison>,
    pub identity_matches: bool,
    pub time_matches: bool,
    pub target_us: u64,
    pub actual_us: u64,
    pub distance_us: u64,
    pub decoded: Patch,
    /// D-063: differential is binding at NDI; absolute stays informational there.
    /// This does not replace the separate lossless preview/program comparison.
    pub ndi_verdict: &'static str,
}
impl Judgement {
    /// Use only with a lossless program paint as `received`, not an NDI capture.
    pub fn lossless_passed(&self) -> bool {
        self.absolute.passed && self.identity_matches && self.time_matches
    }
}
#[allow(clippy::too_many_arguments)]
pub fn judge(
    editor: Pixels<'_>,
    received: Pixels<'_>,
    plain_sender_received: Option<Pixels<'_>>,
    expected: Patch,
    expected_editor_action: u32,
    target_us: u64,
    rate_num: u32,
    rate_den: u32,
) -> Result<Judgement, String> {
    if !(1..=8).contains(&expected.fixture) {
        return Err("expected fixture must be registered (1..8)".into());
    }
    if rate_num == 0 || rate_den == 0 {
        return Err("invalid nominal frame rate".into());
    }
    let decoded = decode_patch(received)?;
    let editor_patch = decode_patch(editor)?;
    // Editor must be sought to ACTUAL decoded time, not the named target or nearest nice picture.
    let identity_matches = Patch {
        time_us: expected.time_us,
        ..decoded
    } == expected
        && editor_patch
            == Patch {
                action: expected_editor_action,
                ..decoded
            };
    let distance_us = decoded.time_us.abs_diff(target_us);
    let differential = if let Some(reference) = plain_sender_received {
        if decode_patch(reference)? != decoded {
            return Err("plain sender sample identity differs".into());
        }
        Some(compare(reference, received)?)
    } else {
        None
    };
    let time_matches =
        u128::from(distance_us) * u128::from(rate_num) <= u128::from(rate_den) * 1_000_000;
    let ndi_verdict = match &differential {
        Some(comparison) if comparison.passed && identity_matches && time_matches => "PASS",
        Some(_) => "FAIL",
        None => "NOT_YET_EXERCISED",
    };
    Ok(Judgement {
        absolute: compare(editor, received)?,
        differential,
        identity_matches,
        time_matches,
        target_us,
        actual_us: decoded.time_us,
        distance_us,
        decoded,
        ndi_verdict,
    })
}
/// Pair separate KEY by exact timecode, then use its grey channel as alpha. Never invent KEY.
pub fn normalize(
    fill: Pixels<'_>,
    key: Option<Pixels<'_>>,
    separate: bool,
    shaped: bool,
    fill_tc: i64,
    key_tc: Option<i64>,
) -> Result<Vec<u8>, String> {
    fill.validate()?;
    if separate {
        let key = key.ok_or("missing KEY")?;
        key.validate()?;
        if key_tc != Some(fill_tc) || (fill.width, fill.height) != (key.width, key.height) {
            return Err("KEY geometry/timecode mismatch".into());
        }
    } else if key.is_some() || key_tc.is_some() {
        return Err("unexpected separate KEY".into());
    }
    let mut out = fill.bgra.to_vec();
    for (n, px) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let a = if separate {
            key.unwrap().bgra[n * 4]
        } else {
            px[3]
        };
        if !shaped {
            for c in &mut px[..3] {
                *c = ((u16::from(*c) * u16::from(a) + 127) / 255) as u8;
            }
        }
        px[3] = a;
    }
    Ok(out)
}
