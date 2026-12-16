//! Producer UNIT controls; these tiny buffers are never acquisition evidence.
use super::*;

#[test]
fn long_outside_window_span_never_latches_raw_retention_and_caps_refuse() {
    let root = std::env::temp_dir().join(format!("m5-buffer-unit-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    struct Remove(PathBuf);
    impl Drop for Remove {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let _remove = Remove(root.clone());
    let mut stream = fs::File::create(root.join("unit.jsonl")).unwrap();
    let mut buffer = Buffer::default();
    // More slots than the complete 65 s interval: outside-window frames produce
    // no raw spool, and transient ahead-KEY storage never grows with the span.
    for tc in 0..4000 {
        buffer
            .push(0, tc, vec![0; 4], Value::Null, false, (&root, &mut stream))
            .unwrap();
        buffer
            .push(1, tc, vec![0; 4], Value::Null, false, (&root, &mut stream))
            .unwrap();
        assert!(buffer.keys.len() <= 1);
        assert_eq!(buffer.count, 0);
    }
    assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
    assert!(
        buffer
            .push(0, 1, vec![], Value::Null, false, (&root, &mut stream))
            .unwrap_err()
            .contains("regressing")
    );
    let mut full = Buffer {
        count: 128,
        ..Buffer::default()
    };
    assert!(
        full.save("FILL", 0, &[], Value::Null, &root, &mut stream)
            .unwrap_err()
            .contains("128-frame cap")
    );
    let mut ahead = Buffer::default();
    for tc in 0..128 {
        ahead
            .push(1, tc, vec![0; 4], Value::Null, false, (&root, &mut stream))
            .unwrap();
    }
    assert!(
        ahead
            .push(1, 128, vec![0; 4], Value::Null, false, (&root, &mut stream))
            .unwrap_err()
            .contains("memory")
    );
}

#[test]
fn generated_patch_buffering_uses_only_existing_window_union_and_never_qualifies() {
    let mut pixels = vec![0; 1920 * 1080 * 4];
    let mut patch = m5::Patch {
        fixture: 4,
        revision: 1,
        action: 7,
        segment: 1,
        time_us: 0,
    };
    let plan = json!({"fixture":4,"revision":1,"segment":1,"durationUs":65000000,"targets":[0,10000000,65000000],"rateNum":60000,"rateDen":1001});
    for (time, expected) in [
        (250000, true),
        (250001, false),
        (5000000, false),
        (9983316, false),
        (9983317, true),
        (10250000, true),
        (10250001, false),
        (64983317, true),
        (65000000, true),
        (65000001, false),
    ] {
        patch.time_us = time;
        m5::paint_patch(&mut pixels, 1920, 1080, patch).unwrap();
        assert_eq!(eligible(&pixels, &plan).unwrap(), expected, "{time}");
    }
    patch.fixture = 5;
    patch.time_us = 0;
    m5::paint_patch(&mut pixels, 1920, 1080, patch).unwrap();
    assert!(!eligible(&pixels, &plan).unwrap());
}

#[test]
fn completion_waits_for_the_first_exact_candidate_key_not_a_later_better_pair() {
    let patch = m5::Patch {
        fixture: 1,
        revision: 1,
        action: 7,
        segment: 1,
        time_us: 1000000,
    };
    let mut buffer = Buffer::default();
    assert!(!buffer.complete(&[]));
    buffer.fills = vec![(patch, 10), (patch, 11)];
    buffer.paired_keys.insert(11);
    assert!(
        !buffer.complete(&[patch]),
        "later candidate cannot repair the first KEY"
    );
    buffer.paired_keys.insert(10);
    assert!(buffer.complete(&[patch]));
    assert!(!buffer.complete(&[m5::Patch { action: 8, ..patch }]));
    assert!(!buffer.complete(&[m5::Patch {
        time_us: 999999,
        ..patch
    }]));
}

#[test]
#[cfg(unix)]
fn pending_first_key_is_preserved_before_fill_without_outside_window_spool() {
    let root = std::env::temp_dir().join(format!("m5-buffer-pair-unit-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    struct Remove(PathBuf);
    impl Drop for Remove {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let _remove = Remove(root.clone());
    let mut log = fs::File::create(root.join("UNIT-frames.jsonl")).unwrap();
    let patch = m5::Patch {
        fixture: 4,
        revision: 1,
        action: 7,
        segment: 1,
        time_us: 10_000_000,
    };
    let mut fill = vec![0; 1920 * 1080 * 4];
    m5::paint_patch(&mut fill, 1920, 1080, patch).unwrap();
    let key = vec![21; 1920 * 1080 * 4];
    let mut buffer = Buffer::default();
    buffer
        .push(1, 10, key.clone(), Value::Null, false, (&root, &mut log))
        .unwrap();
    buffer
        .push(
            1,
            10,
            vec![99; key.len()],
            Value::Null,
            false,
            (&root, &mut log),
        )
        .unwrap();
    assert_eq!(buffer.count, 0);
    assert!(!buffer.complete(&[patch]));
    buffer
        .push(0, 10, fill, Value::Null, true, (&root, &mut log))
        .unwrap();
    assert_eq!(buffer.count, 2);
    assert!(buffer.complete(&[patch]));
    assert_eq!(fs::read(root.join("00000001.raw")).unwrap(), key);
}

#[test]
#[cfg(unix)]
fn held_load_and_end_identities_retain_only_first_fill_and_its_original_key() {
    let root = std::env::temp_dir().join(format!("m5-held-unit-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    struct Remove(PathBuf);
    impl Drop for Remove {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let _remove = Remove(root.clone());
    let mut stream = fs::File::create(root.join("frames.jsonl")).unwrap();
    let mut buffer = Buffer::default();
    let mut pixels = vec![0; 1920 * 1080 * 4];
    for (phase, (action, time_us)) in [(1, 0), (7, 65_000_000)].into_iter().enumerate() {
        let patch = m5::Patch {
            fixture: 4,
            revision: 1,
            action,
            segment: 1,
            time_us,
        };
        m5::paint_patch(&mut pixels, 1920, 1080, patch).unwrap();
        for n in 0..140 {
            let tc = (phase * 140 + n) as i64;
            buffer
                .push(
                    0,
                    tc,
                    pixels.clone(),
                    Value::Null,
                    true,
                    (&root, &mut stream),
                )
                .unwrap();
            buffer
                .push(
                    1,
                    tc,
                    vec![0; pixels.len()],
                    Value::Null,
                    false,
                    (&root, &mut stream),
                )
                .unwrap();
        }
        assert!(buffer.complete(&[patch]));
    }
    assert_eq!(buffer.count, 4);
    assert_eq!(fs::read_dir(&root).unwrap().count(), 5);
    assert_eq!(
        fs::read_to_string(root.join("frames.jsonl"))
            .unwrap()
            .lines()
            .count(),
        4
    );
}
