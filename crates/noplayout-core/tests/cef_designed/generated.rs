//! Do not let the test-only probe adapter hide a production generator/runtime incompatibility.
use crate::cef_designed::{Engine, EngineOptions, case, check, write_probe_package};
use noplayout_core::editor::runtime::{RuntimeArtifact, hex_sha256};

#[tokio::test(flavor = "multi_thread")]
#[ignore = "real CEF; production export regression, included in the M5 recovery receipt"]
async fn item7_unwrapped_production_generated_module_loads_in_real_cef() {
    case(
        super::TARGET,
        "item7_unwrapped_production_generated_module_loads_in_real_cef",
        async {
            let e = Engine::start(
                "generated",
                EngineOptions {
                    standby: false,
                    checkpoint_interval_ms: 1500,
                    root: None,
                },
            )
            .await?;
            let package = e.root.join("unwrapped-package");
            write_probe_package(&package)?;
            let document = std::fs::read_to_string(package.join("document.json"))
                .map_err(|e| e.to_string())?;
            // No probe wrapper, no source rewriting: E's exact production generator and runtime.
            let module = RuntimeArtifact::embedded()
                .graphic_module(&document, &hex_sha256(document.as_bytes()));
            std::fs::write(package.join("graphic.mjs"), module).map_err(|e| e.to_string())?;
            let url = e.import(&package).await?;
            let result = e.ctl(&["load", crate::cef_designed::LAYER, &url]).await?;
            check(
                result["result"]["statusCode"] == 200,
                format!(
                    "production generated module failed to load: {result}; evidence at {}",
                    e.root.display()
                ),
            )?;
            e.ctl(&["dispose", crate::cef_designed::LAYER]).await?;
            e.stop().await?;
            Ok("unwrapped production generator + embedded runtime loaded in real CEF".into())
        },
    )
    .await;
}
