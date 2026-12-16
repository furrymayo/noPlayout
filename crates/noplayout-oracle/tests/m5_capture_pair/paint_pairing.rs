//! Unit vectors only; never acceptance pixels. Same ten-second live bound.
use super::*;
fn vector(keys: &[(u64, u64, u64)], expected: Option<u64>) {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let root = std::env::temp_dir().join(format!(
        "m5-paint-pair-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    fs::create_dir(&root).unwrap();
    struct Remove(std::path::PathBuf);
    impl Drop for Remove {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let _remove = Remove(root.clone());
    fs::create_dir(root.join("fill")).unwrap();
    fs::create_dir(root.join("key")).unwrap();
    fs::write(
        root.join("epoch.json"),
        "{\"monoNs\":7,\"utc100ns\":9,\"rateNum\":60000,\"rateDen\":1001}",
    )
    .unwrap();
    let fill =
        json!({"k":10,"tc":100,"inc":1,"paintSeq":4,"paintedAt":77,"width":1,"height":1,"bpp":4});
    fs::write(root.join("fill/00000010.raw"), [0, 0, 0, 255]).unwrap();
    let lines:Vec<String>=keys.iter().map(|(k,seq,at)| {
        fs::write(root.join(format!("key/{k:08}.raw")),[255]).unwrap();
        json!({"k":k,"tc":k*10,"inc":1,"paintSeq":seq,"paintedAt":at,"width":1,"height":1,"bpp":1}).to_string()
    }).collect();
    fs::write(root.join("key.jsonl"), lines.join("\n") + "\n").unwrap();
    let result = save_pair(&root, &root, &fill, "selected");
    match expected {
        Some(k) => {
            let m = result.unwrap();
            assert_eq!(m["key"]["k"], k);
            assert_eq!(m["fill"]["k"], 10);
            assert_eq!(
                m["pairing"]["slotDelta"].as_i64(),
                Some(i64::try_from(k).unwrap() - 10)
            );
        }
        None => assert!(result.is_err()),
    }
}
#[test]
fn same_slot_wins() {
    vector(&[(9, 4, 77), (10, 4, 77), (11, 4, 77)], Some(10));
}
#[test]
fn nearest_same_paint_key() {
    vector(&[(8, 4, 77), (9, 4, 77), (12, 4, 77)], Some(9));
}
#[test]
fn equal_distance_earlier_key() {
    vector(&[(9, 4, 77), (11, 4, 77)], Some(9));
}
#[test]
fn same_sequence_different_painted_at_is_not_a_pair() {
    vector(&[(10, 4, 78)], None);
}
#[test]
fn different_sequence_is_not_a_pair() {
    vector(&[(10, 5, 77)], None);
}
#[test]
fn no_match_stops_with_original_bound() {
    vector(&[], None);
}

#[test]
fn normalization_uses_verified_paint_join_without_mutating_raw_timecodes() {
    let root = std::env::temp_dir().join(format!("m5-paint-normalization-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    struct Remove(std::path::PathBuf);
    impl Drop for Remove {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let _remove = Remove(root.clone());
    let fill: Vec<u8> = [80, 40, 20, 255].repeat(1920 * 1080);
    let key = vec![137; 1920 * 1080];
    fs::write(root.join("program.fill"), &fill).unwrap();
    fs::write(root.join("program.key"), &key).unwrap();
    let f = json!({"k":10,"tc":100,"inc":1,"paintSeq":4,"paintedAt":77,"width":1920,"height":1080,"bpp":4,"crop":[[0,0,1920,1080]]});
    let mut k = f.clone();
    k["k"] = json!(9);
    k["tc"] = json!(90);
    k["bpp"] = json!(1);
    let epoch = json!({"monoNs":7,"utc100ns":9,"rateNum":60000,"rateDen":1001});
    let binding = super::super::paint_pair::receipt(&f, &k, &epoch).unwrap();
    let meta = json!({"fill":f,"key":k,"pairing":binding});
    let original = meta.clone();
    let (pixels, _, _) = super::super::program(&root, &meta).unwrap();
    let key_bgra: Vec<u8> = key.iter().flat_map(|v| [*v, *v, *v, 255]).collect();
    let expected = m5::normalize(
        Pixels {
            bgra: &fill,
            width: 1920,
            height: 1080,
        },
        Some(Pixels {
            bgra: &key_bgra,
            width: 1920,
            height: 1080,
        }),
        true,
        false,
        100,
        Some(100),
    )
    .unwrap();
    assert_eq!(pixels, expected);
    assert_eq!(meta, original);
    let mut bad = meta.clone();
    bad["key"]["k"] = json!(10);
    bad["key"]["tc"] = json!(100);
    assert!(super::super::program(&root, &bad).is_err());
    let mut bad = meta.clone();
    bad["key"]["paintedAt"] = json!(78);
    assert!(super::super::program(&root, &bad).is_err());
}
