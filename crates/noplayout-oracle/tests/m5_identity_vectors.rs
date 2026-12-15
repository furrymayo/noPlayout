use noplayout_oracle::m5::{self, Patch, Pixels};
use serde_json::Value;

#[test]
fn shared_identity_vectors_equal_the_rust_encoder_every_cell_and_pixel() {
    let rows: Vec<Value> = serde_json::from_str(include_str!(
        "../../../fixtures/designed/identity/patch-vectors.json"
    ))
    .unwrap();
    for row in rows {
        let expected: Vec<u8> = row["packetHex"]
            .as_str()
            .unwrap()
            .as_bytes()
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
            .collect();
        assert_eq!(expected.len(), 32);
        let patch = Patch {
            fixture: row["fixture"].as_u64().unwrap().try_into().unwrap(),
            revision: row["revision"].as_u64().unwrap().try_into().unwrap(),
            action: row["action"].as_u64().unwrap().try_into().unwrap(),
            segment: row["segment"].as_u64().unwrap().try_into().unwrap(),
            time_us: row["timeUs"].as_str().unwrap().parse().unwrap(),
        };
        let mut bgra = vec![0; 512 * 32 * 4];
        m5::paint_patch(&mut bgra, 512, 32, patch).unwrap();
        for y in 0..32 {
            for x in 0..512 {
                let n = y / 8 * 64 + x / 8;
                let level = if expected[n / 8] & (1 << (n % 8)) == 0 {
                    0
                } else {
                    255
                };
                assert_eq!(
                    &bgra[(y * 512 + x) * 4..][..4],
                    &[level, level, level, 255],
                    "{} x={x} y={y}",
                    row["name"]
                );
            }
        }
        assert_eq!(
            m5::decode_patch(Pixels {
                bgra: &bgra,
                width: 512,
                height: 32
            })
            .unwrap(),
            patch
        );
    }
}
#[test]
fn unregistered_fixture_zero_is_decodable_but_never_an_expected_judge_identity() {
    let patch = Patch {
        fixture: 0,
        revision: 1,
        action: 1,
        segment: 0,
        time_us: 0,
    };
    let mut bgra = vec![0; 513 * 33 * 4];
    m5::paint_patch(&mut bgra, 513, 33, patch).unwrap();
    let pixels = Pixels {
        bgra: &bgra,
        width: 513,
        height: 33,
    };
    assert_eq!(m5::decode_patch(pixels).unwrap(), patch);
    assert!(
        m5::judge(
            pixels,
            pixels,
            Some(pixels),
            patch,
            patch.action,
            0,
            60000,
            1001
        )
        .is_err()
    );
}
