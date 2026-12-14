//! Editor-only pixel provenance strip. It is outside the document and cropped before relay/PNG.
//! A console observation alone cannot prove that CEF's asynchronous paint contains that rAF.
pub const ROWS: u32 = 8;
const BITS: usize = 88;
const MAGIC: u32 = 0x4e5035;

/// Read a same-paint ticket, never a latest observation. Reject malformed/transparent strips.
pub fn ticket(bgra: &[u8], width: u32, document_height: u32) -> Option<u64> {
    let start = usize::try_from(u64::from(width) * u64::from(document_height) * 4).ok()?;
    let strip = bgra.get(start..)?;
    let mut signature = 0u32;
    let mut seq = 0u64;
    for index in 0..BITS {
        let p = strip.get(index * 4..index * 4 + 4)?;
        let bit = match p {
            [b, g, r, 255] if *b < 16 && *g < 16 && *r < 16 => 0,
            [b, g, r, 255] if *b > 239 && *g > 239 && *r > 239 => 1,
            _ => return None,
        };
        if index < 24 {
            signature |= (bit as u32) << index;
        } else {
            seq |= (bit as u64) << (index - 24);
        }
    }
    (signature == MAGIC && seq != 0).then_some(seq)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_ticket_physically_in_this_paint_is_read() {
        let mut pixels = vec![0; 16 * 10 * 4];
        let seq = 0x1234_5678_9abc_def0u64;
        for index in 0..BITS {
            let value = if index < 24 {
                (u64::from(MAGIC) >> index) & 1
            } else {
                (seq >> (index - 24)) & 1
            };
            pixels[(16 * 2 + index) * 4..(16 * 2 + index) * 4 + 4].copy_from_slice(&[
                if value == 1 { 255 } else { 0 },
                if value == 1 { 255 } else { 0 },
                if value == 1 { 255 } else { 0 },
                255,
            ]);
        }
        assert_eq!(ticket(&pixels, 16, 2), Some(seq));
        assert_ne!(ticket(&pixels, 16, 2), Some(seq + 1));
        assert!(
            pixels[..16 * 2 * 4].iter().all(|v| *v == 0),
            "no document pixel is modified"
        );
        pixels[16 * 2 * 4 + 3] = 0;
        assert_eq!(ticket(&pixels, 16, 2), None);
        assert_eq!(ticket(&[], 16, 2), None);
    }
}
