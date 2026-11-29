//! One engine (with its output process and the real CEF renderer) for the conformance and pixel
//! runs, driven over the engine's own loopback control API exactly as `noplayout-engine ctl` is.

use noplayout_core::{client, ctl};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const TOKEN: &str = "conformance";

/// Where every engine's log is copied when it stops (`target/conformance/logs/`, which CI
/// uploads); `main` deletes the directory again when the whole run passes.
pub static LOGS: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Copy `log` into [`LOGS`] as `<engine dir>-<n>.log` (re-runs reuse a directory).
fn archive(log: &Path) {
    use std::sync::atomic::{AtomicU32, Ordering};
    static N: AtomicU32 = AtomicU32::new(0);
    let (Some(dir), true) = (LOGS.get(), log.exists()) else {
        return;
    };
    let name = log
        .parent()
        .and_then(Path::file_name)
        .map_or_else(|| "engine".into(), |n| n.to_string_lossy().into_owned());
    let n = N.fetch_add(1, Ordering::Relaxed);
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::copy(log, dir.join(format!("{name}-{n:03}.log")));
}

pub struct Engine {
    child: Child,
    port: u16,
    pub log: PathBuf,
}

pub struct Opts<'a> {
    pub bin: &'a Path,
    pub host: &'a Path,
    pub port: u16,
    pub dir: PathBuf,
    /// Extra environment for the engine (inherited by output and renderer).
    pub env: Vec<(String, String)>,
}

impl Engine {
    pub fn start(o: Opts) -> Result<Engine, String> {
        let _ = std::fs::remove_dir_all(&o.dir);
        std::fs::create_dir_all(&o.dir).map_err(|e| format!("{}: {e}", o.dir.display()))?;
        let log = o.dir.join("engine.log");
        let out = std::fs::File::create(&log).map_err(|e| e.to_string())?;
        let err = out.try_clone().map_err(|e| e.to_string())?;
        let exe = o
            .bin
            .join(format!("noplayout-engine{}", std::env::consts::EXE_SUFFIX));
        let mut cmd = Command::new(&exe);
        cmd.arg("--port")
            .arg(o.port.to_string())
            .env("NOPLAYOUT_DATA_DIR", o.dir.join("data"))
            .env("NOPLAYOUT_UI_TOKEN", TOKEN)
            .env("NOPLAYOUT_HOST_DIR", o.host)
            .stdin(Stdio::null())
            .stdout(out)
            .stderr(err);
        for (k, v) in &o.env {
            cmd.env(k, v);
        }
        let child = cmd
            .spawn()
            .map_err(|e| format!("cannot start {}: {e}", exe.display()))?;
        let mut e = Engine {
            child,
            port: o.port,
            log,
        };
        e.wait_ready()?;
        Ok(e)
    }

    /// Ready = the program page has registered on the host bus, plus one heartbeat. (A command
    /// sent earlier is delivered live at registration, ADR 0062; the harness still waits so a
    /// case's timing starts with a running page.)
    fn wait_ready(&mut self) -> Result<(), String> {
        let t0 = Instant::now();
        while t0.elapsed() < Duration::from_secs(30) {
            if let Ok(Some(st)) = self.child.try_wait() {
                return Err(format!(
                    "engine exited during start-up ({st}); see {}",
                    self.log.display()
                ));
            }
            if let Ok(v) = self.ctl(&["inspect"])
                && v["pages"].as_array().is_some_and(|p| !p.is_empty())
            {
                std::thread::sleep(Duration::from_millis(500));
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        Err(format!(
            "no program page after 30 s; see {}",
            self.log.display()
        ))
    }

    pub fn ctl(&self, args: &[&str]) -> Result<Value, String> {
        let args: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
        let (_, req) = ctl::parse(&args)?;
        let body = client::post_ctl(self.port, TOKEN, &req, Duration::from_secs(20))
            .map_err(|e| e.to_string())?;
        serde_json::from_str(&body).map_err(|e| format!("{body}: {e}"))
    }

    /// A `ctl` whose answer may never come (an action that hangs the page): run it on a thread.
    pub fn ctl_in_background(
        &self,
        args: &[&str],
    ) -> std::thread::JoinHandle<Result<Value, String>> {
        let args: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
        let port = self.port;
        std::thread::spawn(move || {
            let (_, req) = ctl::parse(&args)?;
            let body = client::post_ctl(port, TOKEN, &req, Duration::from_secs(20))
                .map_err(|e| e.to_string())?;
            serde_json::from_str(&body).map_err(|e| format!("{body}: {e}"))
        })
    }

    /// `import` → the manifest URL.
    pub fn import(&self, dir: &Path) -> Result<String, String> {
        let v = self.ctl(&["import", &dir.to_string_lossy()])?;
        v["manifestUrl"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| format!("import {}: {v}", dir.display()))
    }

    /// The engine's HTTP/WebSocket port.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// The supervisor's view from `/api/v1/health` (M1 task 8).
    pub fn supervisor(&self) -> Result<Value, String> {
        let h = client::get_health(self.port, Duration::from_secs(5)).map_err(|e| e.to_string())?;
        h.supervisor.ok_or_else(|| "no supervisor in health".into())
    }

    /// The supervisor's recovery records so far as `K2g/warm` labels (D-024); none if the
    /// engine does not answer (a dead engine fails its case on its own).
    pub fn recoveries(&self) -> Vec<String> {
        self.supervisor()
            .map(|v| crate::inconclusive::labels(&v))
            .unwrap_or_default()
    }

    /// Bytes of the engine log so far, to cut out one graphic's console messages.
    pub fn log_len(&self) -> u64 {
        std::fs::metadata(&self.log).map(|m| m.len()).unwrap_or(0)
    }

    /// For a failure message: the supervisor's records and the engine's last WARN/ERROR lines.
    pub fn diagnose(&self) -> String {
        let sup = self
            .supervisor()
            .map(|v| v["records"].to_string())
            .unwrap_or_else(|e| e);
        let text = std::fs::read(&self.log).unwrap_or_default();
        let text = String::from_utf8_lossy(&text);
        let warn: Vec<&str> = text
            .lines()
            .filter(|l| {
                ((l.contains(" WARN ") || l.contains(" ERROR ")) && !l.contains("console"))
                    || l.contains("fault-inject")
                    || l.starts_with("noplayout-output:")
            })
            .collect();
        let tail = warn[warn.len().saturating_sub(12)..].join("\n         ");
        format!("supervisor records {sup}\n         {tail}")
    }

    /// Console errors the program page logged since `from` (a [`Engine::log_len`]).
    pub fn console_errors(&self, from: u64) -> Vec<String> {
        let text = std::fs::read(&self.log).unwrap_or_default();
        let from = (from as usize).min(text.len());
        String::from_utf8_lossy(&text[from..])
            .lines()
            .filter_map(|l| l.split_once("console error: ").map(|(_, m)| m.to_owned()))
            .collect()
    }

    pub fn stop(mut self) -> Result<(), String> {
        self.shut()
    }

    /// Stop the engine in place (idempotent); the value is then only good for dropping. Used
    /// where a fresh engine replaces this one, so the two never run at once (C6, ADR 0070).
    pub fn shut(&mut self) -> Result<(), String> {
        if let Ok(Some(st)) = self.child.try_wait() {
            return if st.success() {
                Ok(())
            } else {
                Err(format!("engine exited with {st}"))
            };
        }
        let _ = client::post_shutdown(self.port, TOKEN, Duration::from_secs(5));
        let t0 = Instant::now();
        while t0.elapsed() < Duration::from_secs(15) {
            if let Ok(Some(st)) = self.child.try_wait() {
                return if st.success() {
                    Ok(())
                } else {
                    Err(format!("engine exited with {st}"))
                };
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let _ = self.child.kill();
        Err("engine did not stop within 15 s".into())
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        if let Ok(None) = self.child.try_wait() {
            let _ = client::post_shutdown(self.port, TOKEN, Duration::from_secs(2));
            std::thread::sleep(Duration::from_secs(2));
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        archive(&self.log);
    }
}
