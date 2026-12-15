use noplayout_oracle::m5::{self, Patch};
use std::{fs, process::Command};
#[test]
fn executable_combines_binding_lossless_with_differential_ndi_and_refuses_missing_reference() {
    let dir = std::env::temp_dir().join(format!("m5-cli-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let p = Patch {
        fixture: 1,
        revision: 1,
        action: 1,
        segment: 1,
        time_us: 0,
    };
    for (name, v) in [
        ("editor", 20),
        ("program", 22),
        ("ndi", 25),
        ("reference", 24),
    ] {
        let mut bytes = vec![v; 640 * 64 * 4];
        m5::paint_patch(&mut bytes, 640, 64, p).unwrap();
        fs::write(dir.join(format!("{name}.bgra")), bytes).unwrap();
    }
    let sample = serde_json::json!({"width":640,"height":64,"rateNum":60000,"rateDen":1001,"targetUs":0,"expected":p,"expectedEditorAction":p.action,"encoding":"premultiplied-bgra8","editor":"editor.bgra","program":"program.bgra","ndi":"ndi.bgra","reference":"reference.bgra"});
    fs::write(
        dir.join("sample.json"),
        serde_json::to_vec(&sample).unwrap(),
    )
    .unwrap();
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_m5-judge"))
            .arg(&dir)
            .output()
            .unwrap()
    };
    let good = run();
    assert!(
        good.status.success(),
        "{}",
        String::from_utf8_lossy(&good.stderr)
    );
    let result: serde_json::Value = serde_json::from_slice(&good.stdout).unwrap();
    assert_eq!(result["verdict"], "PASS");
    assert_eq!(result["ndi"]["absolute"]["passed"], false);
    fs::remove_file(dir.join("reference.bgra")).unwrap();
    assert!(!run().status.success());
    fs::remove_dir_all(dir).unwrap();
}
