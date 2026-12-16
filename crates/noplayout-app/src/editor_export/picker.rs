//! D16 controlled picker; keep the D15 parent seam and untimed Choosing lifetime.
#[cfg(any(target_os = "macos", target_os = "windows"))]
use super::ExportError;
#[cfg(any(target_os = "macos", target_os = "windows"))]
use std::sync::{Arc, Mutex};
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(super) enum Selection {
    Picked(std::path::PathBuf),
    Cancelled,
    Dismissed,
}
#[cfg(any(target_os = "macos", target_os = "windows"))]
fn map_result(
    result: Result<rfd::controlled::PickOutcome, rfd::controlled::PickError>,
) -> Result<Selection, ExportError> {
    use rfd::controlled::{PickErrorKind, PickOutcome};
    match result {
        Ok(PickOutcome::Picked(handle)) => Ok(Selection::Picked(handle.path().to_owned())),
        Ok(PickOutcome::Cancelled) => Ok(Selection::Cancelled),
        Ok(PickOutcome::Dismissed) => Ok(Selection::Dismissed),
        Err(error) => {
            let code = match error.kind {
                PickErrorKind::NoParent | PickErrorKind::SheetUnavailable => "pickerUnavailable",
                PickErrorKind::Platform | PickErrorKind::ThreadLost => "pickerFailed",
            };
            let stage = match error.stage {
                "parent" | "sheet" | "running" | "dispatch" | "result" | "build" | "setOptions"
                | "setFolder" | "setTitle" | "show" | "getResult" | "displayName"
                | "coInitializeEx" | "spawn" | "completion" => error.stage,
                _ => "unknown",
            };
            let mut result = ExportError::new(code);
            result.stage = Some(stage);
            result.platform_code = error.code;
            Err(result)
        }
    }
}
#[cfg(any(target_os = "macos", target_os = "windows"))]
#[derive(Default)]
struct Slot {
    callback: Option<Arc<dyn Fn() + Send + Sync>>,
    active: bool,
    requested: bool,
    generation: u64,
}
#[cfg(any(target_os = "macos", target_os = "windows"))]
#[derive(Clone, Default)]
struct Choosing(Arc<Mutex<Slot>>);
#[cfg(any(target_os = "macos", target_os = "windows"))]
#[derive(Clone)]
struct Guard(Arc<Lease>);
#[cfg(any(target_os = "macos", target_os = "windows"))]
struct Lease {
    owner: Choosing,
    generation: u64,
}
#[cfg(any(target_os = "macos", target_os = "windows"))]
impl Choosing {
    fn begin(&self) -> Guard {
        let mut slot = self.0.lock().unwrap();
        slot.generation += 1;
        slot.active = true;
        slot.requested = false;
        slot.callback = None;
        Guard(Arc::new(Lease {
            owner: self.clone(),
            generation: slot.generation,
        }))
    }
    fn window_event(&self, label: &str) {
        if label == "main" {
            self.exit();
        }
    }
    fn exit(&self) {
        let callback = {
            let mut slot = self.0.lock().unwrap();
            if !slot.active || slot.requested {
                return;
            }
            slot.requested = true;
            slot.callback.clone()
        };
        if let Some(callback) = callback {
            callback();
        }
    }
}
#[cfg(any(target_os = "macos", target_os = "windows"))]
impl Guard {
    fn attach(&self, callback: Arc<dyn Fn() + Send + Sync>) {
        let requested = {
            let mut slot = self.0.owner.0.lock().unwrap();
            if slot.generation != self.0.generation {
                return;
            }
            slot.callback = Some(callback.clone());
            slot.requested
        };
        if requested {
            callback();
        }
    }
    async fn resolve(
        self,
        future: impl std::future::Future<
            Output = Result<rfd::controlled::PickOutcome, rfd::controlled::PickError>,
        >,
    ) -> Result<Selection, ExportError> {
        map_result(future.await)
    }
}
#[cfg(any(target_os = "macos", target_os = "windows"))]
impl Drop for Lease {
    fn drop(&mut self) {
        let mut slot = self.owner.0.lock().unwrap();
        if slot.generation == self.generation {
            slot.active = false;
            slot.callback = None;
        }
    }
}
#[cfg(any(target_os = "macos", target_os = "windows"))]
fn choosing() -> &'static Choosing {
    static SLOT: std::sync::OnceLock<Choosing> = std::sync::OnceLock::new();
    SLOT.get_or_init(Choosing::default)
}
pub(crate) fn dismiss_for_window(label: &str) {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    choosing().window_event(label);
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let _ = label;
}
pub(crate) fn dismiss_on_exit() {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    choosing().exit();
}
#[cfg(all(test, any(target_os = "macos", target_os = "windows")))]
#[path = "picker_tests.rs"]
mod tests;
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(super) async fn choose(
    window: tauri::WebviewWindow,
    request_id: String,
) -> Result<Selection, super::ExportError> {
    use super::{
        ExportError,
        runtime::{self, ParentStatus},
    };
    use tauri::{Emitter, Manager};
    type Panel = std::pin::Pin<
        Box<
            dyn std::future::Future<
                    Output = Result<rfd::controlled::PickOutcome, rfd::controlled::PickError>,
                > + Send,
        >,
    >;
    // Do not queue unsupported/bootstrap calls into a main loop that never started.
    if !runtime::is_app_running() {
        return Err(ExportError::new("pickerParent"));
    }
    let (tx, mut rx) = tauri::async_runtime::channel::<Result<Panel, ExportError>>(1);
    let dispatch = window.clone();
    let guard = choosing().begin();
    let registration = guard.clone();
    dispatch.run_on_main_thread(move||{
        let result=runtime::with_parent(||{
            let parent=window.app_handle().get_webview_window(window.label());
            let live=parent.as_ref().is_some_and(|parent|{
                #[cfg(target_os="macos")] let handle=parent.ns_window().is_ok_and(|pointer|!pointer.is_null());
                #[cfg(target_os="windows")] let handle=parent.hwnd().is_ok_and(|handle|!handle.0.is_null());
                parent.label()=="main"&&parent.is_visible().unwrap_or(false)&&handle
            });
            // Executed inside NSApplication::run (owned Ready/Exit lifetime),
            // serialized with window destruction and the actual rfd constructor.
            runtime::validate_parent(ParentStatus{running:runtime::is_app_running(),present:parent.is_some(),live})?;
            parent.ok_or_else(||ExportError::new("pickerParent"))
        },|parent|->Result<Panel,ExportError>{
            parent.emit("noplayout-native-transfer",serde_json::json!({"requestId":request_id,"phase":"choosing","budgetMs":0}))
                .map_err(|_|ExportError::new("unavailable"))?;
            let(handle,future)=rfd::AsyncFileDialog::new().set_parent(&parent).pick_folder_controlled().map_err(|error|map_result(Err(error)).err().unwrap())?;
            registration.attach(Arc::new(move||{handle.dismiss();}));
            Ok(Box::pin(future))
        }).and_then(|result|result);
        let _=tx.try_send(result);
    }).map_err(|_|ExportError::new("pickerParent"))?;
    let panel = rx
        .recv()
        .await
        .ok_or_else(|| ExportError::new("pickerParent"))?;
    guard.resolve(panel?).await
}
