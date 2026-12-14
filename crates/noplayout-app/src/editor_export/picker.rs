//! D15: stock rfd, macOS sheet only. No picker deadline or native dismiss adapter.
#[cfg(target_os = "macos")]
pub(super) async fn choose(
    window: tauri::WebviewWindow,
    request_id: String,
) -> Result<Option<std::path::PathBuf>, super::ExportError> {
    use super::{
        ExportError,
        runtime::{self, ParentStatus},
    };
    use tauri::{Emitter, Manager};
    type Panel =
        std::pin::Pin<Box<dyn std::future::Future<Output = Option<rfd::FileHandle>> + Send>>;
    // Do not queue unsupported/bootstrap calls into a main loop that never started.
    if !runtime::is_app_running() {
        return Err(ExportError::new("pickerParent"));
    }
    let (tx, mut rx) = tauri::async_runtime::channel::<Result<Panel, ExportError>>(1);
    let dispatch = window.clone();
    dispatch.run_on_main_thread(move||{
        let result=runtime::with_parent(||{
            let parent=window.app_handle().get_webview_window(window.label());
            let live=parent.as_ref().is_some_and(|parent|{
                parent.label()=="main"&&parent.is_visible().unwrap_or(false)
                    &&parent.ns_window().is_ok_and(|pointer|!pointer.is_null())
            });
            // Executed inside NSApplication::run (owned Ready/Exit lifetime),
            // serialized with window destruction and the actual rfd constructor.
            runtime::validate_parent(ParentStatus{running:runtime::is_app_running(),present:parent.is_some(),live})?;
            parent.ok_or_else(||ExportError::new("pickerParent"))
        },|parent|->Result<Panel,ExportError>{
            parent.emit("noplayout-native-transfer",serde_json::json!({"requestId":request_id,"phase":"choosing","budgetMs":0}))
                .map_err(|_|ExportError::new("unavailable"))?;
            Ok(Box::pin(rfd::AsyncFileDialog::new().set_parent(&parent).pick_folder()))
        }).and_then(|result|result);
        let _=tx.try_send(result);
    }).map_err(|_|ExportError::new("pickerParent"))?;
    let panel = rx
        .recv()
        .await
        .ok_or_else(|| ExportError::new("pickerParent"))?;
    Ok(panel?.await.map(|handle| handle.path().to_owned()))
}
