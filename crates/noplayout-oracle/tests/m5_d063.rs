use noplayout_oracle::m5::{self, Judgement, Patch, Pixels};
fn result(offset: u8, reference: Option<u8>) -> Judgement {
    let patch = Patch {
        fixture: 1,
        revision: 1,
        action: 1,
        segment: 1,
        time_us: 0,
    };
    let make = |v| {
        let mut bytes = vec![v; 640 * 64 * 4];
        m5::paint_patch(&mut bytes, 640, 64, patch).unwrap();
        bytes
    };
    let a = make(20);
    let b = make(20 + offset);
    let c = reference.map(|v| make(20 + v));
    let p = |bgra| Pixels {
        bgra,
        width: 640,
        height: 64,
    };
    m5::judge(
        p(&a),
        p(&b),
        c.as_deref().map(p),
        patch,
        patch.action,
        0,
        60000,
        1001,
    )
    .unwrap()
}
#[test]
fn d063_receiver_uses_differential_absolute_is_information_only() {
    let report = result(5, Some(4));
    assert!(!report.absolute.passed);
    assert_eq!(report.ndi_verdict, "PASS");
    assert_eq!(result(5, Some(1)).ndi_verdict, "FAIL");
    assert_eq!(result(0, None).ndi_verdict, "NOT_YET_EXERCISED");
}
#[test]
fn d063_lossless_is_binding_even_if_ndi_passes() {
    let report = result(5, Some(4));
    assert!(!report.lossless_passed());
    assert!(result(2, Some(2)).lossless_passed());
}
