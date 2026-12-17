fn main() {
    // The UI is embedded at compile time from web/dist/ui (`cargo xtask web`). On a fresh clone
    // without a Node toolchain, give `cargo build --workspace` a placeholder page instead of a
    // hard error, and say so.
    let dist = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/dist/ui");
    let index = dist.join("index.html");
    println!("cargo::rerun-if-changed={}", index.display());
    if !index.exists() {
        println!(
            "cargo::warning=web/dist/ui is missing; embedding a placeholder page. \
             Run `cargo xtask web` (or `npm ci && npm run build` in web/) for the real UI."
        );
        std::fs::create_dir_all(&dist).expect("create web/dist/ui");
        std::fs::write(
            &index,
            "<!doctype html><title>noPlayout</title>\
             <p>The noPlayout UI was not built. Run <code>cargo xtask web</code>, then rebuild.</p>\n",
        )
        .expect("write placeholder index.html");
    }
    println!("cargo::rerun-if-env-changed=CARGO_FEATURE_M5_ACCEPTANCE");
    let acceptance = std::env::var_os("CARGO_FEATURE_M5_ACCEPTANCE").is_some();
    let html = std::fs::read_to_string(&index).expect("read embedded UI");
    assert_eq!(
        html.contains("name=\"noplayout-m5-acceptance\""),
        acceptance,
        "UI/app feature mismatch: rebuild Vite with --mode m5-acceptance ONLY for the m5-acceptance app feature"
    );
    tauri_build::build();
}
