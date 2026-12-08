//! The engine's first-air timing profile reaches a spawned child through the real launch path
//! (ADR 0109): `children::launch` → `launch_inner`, the one place every initial launch and
//! every respawn / standby / replacement launch goes through (the supervisor's `respawn_output`
//! is `children::launch` on a clone of the initial `Launch` with extra arguments, which is what
//! the second launch here does).
//!
//! The child is this test executable itself, run with a filter that selects
//! [`fake_child_records_its_environment`]: it writes the two timing variables as it sees them
//! to the file named by `NOPLAYOUT_TEST_CHILD_ENV_OUT` and exits without a `Hello`, so each
//! launch ends in `LaunchError::EarlyExit` after the file exists. A process that is not a
//! launched child (no `NOPLAYOUT_IPC_TOKEN`) never acts as the fake child, so this binary's own
//! run of that test is a no-op. This is the smallest honest mechanism: a real process, the real
//! `launch_inner`, the real environment it was given.
//!
//! Expectations are literal per platform (no call into the profile module), so the test says
//! on its own what a child must see: on macOS arm64 an absent knob is the first-air value
//! (`tc-pacer`, pin `1` set explicitly: D-049); explicit values are never overridden; every other
//! platform keeps today's bare defaults (nothing injected).

use noplayout_core::children::{self, Kind, Launch, LaunchError};
use noplayout_core::health::ChildHealth;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

const OUT: &str = "NOPLAYOUT_TEST_CHILD_ENV_OUT";
const RT: &str = "NOPLAYOUT_RT_POLICY";
const PIN: &str = "NOPLAYOUT_CEF_PIN_FRAMES";
const ABSENT: &str = "<absent>";

/// The fake child (see the module doc). In the parent run `NOPLAYOUT_IPC_TOKEN` is not set and
/// this returns at once.
#[test]
fn fake_child_records_its_environment() {
    let (Ok(out), Ok(_token)) = (
        std::env::var(OUT),
        std::env::var(noplayout_proto::ENV_IPC_TOKEN),
    ) else {
        return;
    };
    let line = |k: &str| {
        format!(
            "{k}={}\n",
            std::env::var(k).unwrap_or_else(|_| ABSENT.to_owned())
        )
    };
    std::fs::write(&out, format!("{}{}", line(RT), line(PIN))).unwrap();
}

fn spec(env_remove: Vec<&'static str>) -> Launch {
    Launch {
        kind: Kind::Output,
        exe: std::env::current_exe().unwrap(),
        args: vec![
            "fake_child_records_its_environment".into(),
            "--exact".into(),
            "--test-threads=1".into(),
        ],
        output_format: None,
        env_remove,
        monitor: None,
    }
}

/// Launch `spec` through the real path and return what the child saw as `(rt, pin)`.
async fn child_sees(spec: Launch, out: &PathBuf) -> (String, String) {
    let _ = std::fs::remove_file(out);
    let slot = Arc::new(RwLock::new(ChildHealth::starting()));
    let err = children::launch(spec, slot)
        .await
        .expect_err("the fake child exits without a Hello, so the launch must end in an error");
    assert!(
        matches!(err, LaunchError::EarlyExit { .. }),
        "expected EarlyExit (the child ran and exited), got {err}"
    );
    let text = std::fs::read_to_string(out)
        .unwrap_or_else(|e| panic!("the child did not record its environment: {e}"));
    let get = |k: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(&format!("{k}=")))
            .unwrap_or_else(|| panic!("no {k} line in {text:?}"))
            .to_owned()
    };
    (get(RT), get(PIN))
}

#[tokio::test]
async fn the_timing_profile_reaches_the_child_on_initial_launch_and_respawn() {
    let first_air_host = cfg!(all(target_os = "macos", target_arch = "aarch64"));
    let out = std::env::temp_dir().join(format!(
        "noplayout-launch-env-{}-{}.txt",
        std::process::id(),
        noplayout_core::new_token()
    ));
    // This binary has exactly one spawning test, and the fake child only acts when it also
    // holds a launch token, so the process-wide variables below race with nothing.
    unsafe {
        std::env::set_var(OUT, &out);
    }

    // 1. Absent on the engine side (removed for the child): the initial launch.
    let absent = spec(vec![RT, PIN]);
    let (rt, pin) = child_sees(absent.clone(), &out).await;
    let want = if first_air_host {
        ("tc-pacer".to_owned(), "1".to_owned())
    } else {
        (ABSENT.to_owned(), ABSENT.to_owned())
    };
    assert_eq!((rt, pin), want, "initial launch, knobs absent");

    // 2. A respawn: the supervisor relaunches a clone of the same spec with extra arguments
    //    (`respawn_output` adds `--phase-ns … --generation …`); the profile must be applied
    //    again, not only on the first launch. The extra arguments here are ones the test
    //    harness in the fake child accepts.
    let mut respawn = absent.clone();
    respawn
        .args
        .extend(["--nocapture".into(), "--color".into(), "never".into()]);
    let (rt, pin) = child_sees(respawn, &out).await;
    assert_eq!((rt, pin), want, "respawn, knobs absent");

    // 3. Explicit values on the engine side are inherited unchanged on every platform.
    unsafe {
        std::env::set_var(RT, "qos");
        std::env::set_var(PIN, "0");
    }
    let (rt, pin) = child_sees(spec(vec![]), &out).await;
    assert_eq!(
        (rt, pin),
        ("qos".to_owned(), "0".to_owned()),
        "explicit qos / 0"
    );

    // 4. Per knob: an explicit policy with the pin absent defaults only the pin.
    unsafe {
        std::env::set_var(RT, "tc-both");
    }
    let (rt, pin) = child_sees(spec(vec![PIN]), &out).await;
    let want_pin = if first_air_host { "1" } else { ABSENT };
    assert_eq!(
        (rt, pin),
        ("tc-both".to_owned(), want_pin.to_owned()),
        "explicit rt, absent pin"
    );

    // 5. D-049: the pin is on by default, but an explicit `0` (the D-048 profile, diagnostics)
    //    reaches the child unchanged, with the absent policy defaulted on the first-air host.
    unsafe {
        std::env::set_var(PIN, "0");
    }
    let (rt, pin) = child_sees(spec(vec![RT]), &out).await;
    let want_rt = if first_air_host { "tc-pacer" } else { ABSENT };
    assert_eq!(
        (rt, pin),
        (want_rt.to_owned(), "0".to_owned()),
        "absent rt, explicit pin 0"
    );

    unsafe {
        std::env::remove_var(RT);
        std::env::remove_var(PIN);
        std::env::remove_var(OUT);
    }
    let _ = std::fs::remove_file(&out);
}
