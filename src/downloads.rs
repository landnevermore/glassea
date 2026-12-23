//! Download-Manager auf Basis der WebView2-Download-API (Progress, Pause/Resume, Cancel).
//! Abgeschlossene/fehlgeschlagene Downloads werden als JSON gespeichert und beim Start
//! wieder in die Liste geladen – so überleben Stats und „letzter Download“ einen Neustart.
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use tao::event_loop::EventLoopProxy;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2_4, ICoreWebView2DownloadOperation, COREWEBVIEW2_DOWNLOAD_STATE,
    COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED, COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS,
};
use webview2_com::{
    take_pwstr, BytesReceivedChangedEventHandler, DownloadStartingEventHandler,
    StateChangedEventHandler,
};
use windows_core::Interface;
use wry::{WebView, WebViewExtWindows};

use crate::UserEvent;

pub struct Download {
    pub id: u32,
    pub url: String,
    pub path: String,
    pub total: u64,
    pub received: u64,
    pub state: &'static str, // "progress" | "done" | "failed"
    pub paused: bool,
    pub can_resume: bool,
    pub speed: f64, // Bytes/s
    pub started: u64, // Unix-Zeit in Sekunden (Download-Beginn, für die Datumsgruppen)
    op: Option<ICoreWebView2DownloadOperation>,
    last_bytes: u64,
    last_time: Instant,
}

/// Abgeschlossener Download, wie er in downloads.json steht.
#[derive(Serialize, Deserialize)]
struct Saved {
    id: u32,
    url: String,
    path: String,
    total: u64,
    received: u64,
    state: String,
    #[serde(default)]
    started: u64,
}

#[derive(Default)]
pub struct Downloads {
    pub list: Vec<Download>,
    next_id: u32,
    path: Option<PathBuf>,
}

// Die WebView2-Getter sind Out-Parameter-Methoden (HRESULT-Stil) und alle unsafe.

fn uri_of(op: &ICoreWebView2DownloadOperation) -> String {
    let mut pw = Default::default();
    if unsafe { op.Uri(&mut pw) }.is_ok() { take_pwstr(pw) } else { String::new() }
}

fn bytes_of(op: &ICoreWebView2DownloadOperation) -> Option<u64> {
    let mut v = 0i64;
    unsafe { op.BytesReceived(&mut v) }.ok()?;
    Some(v.max(0) as u64)
}

fn total_of(op: &ICoreWebView2DownloadOperation) -> Option<u64> {
    let mut v = 0i64;
    unsafe { op.TotalBytesToReceive(&mut v) }.ok()?;
    Some(v.max(0) as u64)
}

fn can_resume(op: &ICoreWebView2DownloadOperation) -> bool {
    let mut v = Default::default();
    unsafe { op.CanResume(&mut v) }.is_ok() && v.as_bool()
}

fn state_of(op: &ICoreWebView2DownloadOperation) -> Option<COREWEBVIEW2_DOWNLOAD_STATE> {
    let mut v = COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS;
    unsafe { op.State(&mut v) }.ok()?;
    Some(v)
}

fn state_str(s: COREWEBVIEW2_DOWNLOAD_STATE) -> &'static str {
    if s == COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS {
        "progress"
    } else if s == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED {
        "done"
    } else {
        "failed"
    }
}

pub(crate) fn open(path: &str, reveal: bool) {
    if reveal {
        let _ = crate::hidden(std::process::Command::new("explorer"))
            .arg(format!("/select,\"{path}\""))
            .spawn();
    } else {
        crate::shell_open(path);
    }
}

impl Downloads {
    /// Lädt die gespeicherten abgeschlossenen Downloads; neue IDs starten über den alten.
    pub fn load(path: PathBuf) -> Downloads {
        let saved: Vec<Saved> = match std::fs::read_to_string(&path) {
            Ok(s) => match serde_json::from_str(&s) {
                Ok(v) => v,
                Err(_) => {
                    // Kaputte Datei nie still verwerfen: Original als .corrupt behalten.
                    let _ = std::fs::rename(&path, path.with_extension("json.corrupt"));
                    Vec::new()
                }
            },
            Err(_) => Vec::new(),
        };
        let mut next_id = 0;
        let list = saved
            .into_iter()
            .map(|s| {
                next_id = next_id.max(s.id);
                Download {
                    id: s.id,
                    url: s.url,
                    path: s.path,
                    total: s.total,
                    received: s.received,
                    state: if s.state == "done" { "done" } else { "failed" },
                    paused: false,
                    can_resume: false,
                    speed: 0.0,
                    started: s.started,
                    op: None,
                    last_bytes: 0,
                    last_time: Instant::now(),
                }
            })
            .collect();
        Downloads { list, next_id, path: Some(path) }
    }

    /// Nur fertige Downloads sichern, die letzten 50.
    fn save(&self) {
        let Some(path) = &self.path else { return };
        let mut done: Vec<Saved> = self
            .list
            .iter()
            .filter(|d| d.state != "progress")
            .map(|d| Saved {
                id: d.id,
                url: d.url.clone(),
                path: d.path.clone(),
                total: d.total,
                received: d.received,
                started: d.started,
                state: d.state.to_string(),
            })
            .collect();
        if done.len() > 50 {
            done.drain(..done.len() - 50);
        }
        if let Ok(json) = serde_json::to_string_pretty(&done) {
            let _ = crate::write_atomic(path, json.as_bytes());
        }
    }

    pub fn json(&self) -> String {
        self.json_where(|_| true)
    }

    /// Nur laufende/pausierte Downloads für die Quickview in der Leiste.
    pub fn active_json(&self) -> String {
        self.json_where(|d| d.state == "progress")
    }

    fn json_where(&self, keep: impl Fn(&Download) -> bool) -> String {
        let arr: Vec<serde_json::Value> = self
            .list
            .iter()
            .filter(|d| keep(d))
            .map(|d| {
                serde_json::json!({
                    "id": d.id, "url": d.url, "path": d.path,
                    "name": std::path::Path::new(&d.path).file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default(),
                    "total": d.total, "received": d.received, "state": d.state,
                    "paused": d.paused, "canResume": d.can_resume, "speed": d.speed.round(), "started": d.started,
                })
            })
            .collect();
        serde_json::Value::Array(arr).to_string()
    }

    pub fn active_count(&self) -> usize {
        self.list.iter().filter(|d| d.state == "progress").count()
    }

    pub fn command(&mut self, cmd: &str, id: u32) {
        let Some(d) = self.list.iter_mut().find(|d| d.id == id) else { return };
        match cmd {
            "pause" if d.state == "progress" => {
                if let Some(op) = &d.op {
                    unsafe {
                        let _ = op.Pause();
                    }
                }
                d.paused = true;
            }
            "resume" if d.state == "progress" && d.can_resume => {
                if let Some(op) = &d.op {
                    unsafe {
                        let _ = op.Resume();
                    }
                }
                d.paused = false;
            }
            "cancel" => {
                if let Some(op) = &d.op {
                    unsafe {
                        let _ = op.Cancel();
                    }
                }
            }
            "open" => open(&d.path, false),
            "show" => open(&d.path, true),
            _ => {}
        }
    }
}

pub fn attach(webview: &WebView, downloads: Arc<Mutex<Downloads>>, proxy: EventLoopProxy<UserEvent>) {
    if let Err(e) = attach_inner(webview, downloads, proxy) {
        eprintln!("download-manager: {e:?}");
    }
}

fn attach_inner(
    webview: &WebView,
    downloads: Arc<Mutex<Downloads>>,
    proxy: EventLoopProxy<UserEvent>,
) -> Result<(), Box<dyn std::error::Error>> {
    // DownloadStarting lebt auf ICoreWebView2_4, nicht auf der Basis-Schnittstelle.
    let core: ICoreWebView2_4 = webview.webview().cast()?;
    let handler = DownloadStartingEventHandler::create(Box::new(move |_sender, args| {
        let Some(args) = args else { return Ok(()) };
        let op = unsafe { args.DownloadOperation() }?;
        let mut pw = Default::default();
        unsafe { args.ResultFilePath(&mut pw) }?;
        let path = take_pwstr(pw);
        let url = uri_of(&op);

        let id = {
            let mut d = downloads.lock().unwrap();
            d.next_id += 1;
            let id = d.next_id;
            d.list.push(Download {
                id,
                url,
                path,
                total: total_of(&op).unwrap_or(0),
                received: bytes_of(&op).unwrap_or(0),
                state: "progress",
                paused: false,
                can_resume: can_resume(&op),
                speed: 0.0,
                started: std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|x| x.as_secs())
                    .unwrap_or(0),
                op: Some(op.clone()),
                last_bytes: 0,
                last_time: Instant::now(),
            });
            id
        };

        let dl_b = Arc::clone(&downloads);
        let proxy_b = proxy.clone();
        let bytes_handler = BytesReceivedChangedEventHandler::create(Box::new(move |op, _| {
            if let Some(op) = op {
                if let Some(recv) = bytes_of(&op) {
                    let mut d = dl_b.lock().unwrap();
                    if let Some(e) = d.list.iter_mut().find(|e| e.id == id) {
                        let now = Instant::now();
                        let dt = now.duration_since(e.last_time).as_secs_f64();
                        if dt >= 0.2 {
                            e.speed = recv.saturating_sub(e.last_bytes) as f64 / dt;
                            e.last_bytes = recv;
                            e.last_time = now;
                        }
                        e.received = recv;
                        if let Some(t) = total_of(&op) {
                            e.total = t;
                        }
                    }
                }
            }
            let _ = proxy_b.send_event(UserEvent::Downloads);
            Ok(())
        }));
        let mut token = Default::default();
        unsafe { op.add_BytesReceivedChanged(&bytes_handler, &mut token) }?;

        let dl_c = Arc::clone(&downloads);
        let proxy_c = proxy.clone();
        let state_handler = StateChangedEventHandler::create(Box::new(move |op, _| {
            if let Some(op) = op {
                if let Some(state) = state_of(&op) {
                    let mut d = dl_c.lock().unwrap();
                    let mut done = None;
                    if let Some(e) = d.list.iter_mut().find(|e| e.id == id) {
                        let was = e.state;
                        e.state = state_str(state);
                        e.can_resume = can_resume(&op);
                        if let Some(r) = bytes_of(&op) {
                            e.received = r;
                        }
                        if e.state != "progress" {
                            e.paused = false;
                            e.speed = 0.0;
                        }
                        // Nur der Übergang von läuft -> fertig erzeugt einen Toast.
                        if was == "progress" && e.state != "progress" {
                            let name = std::path::Path::new(&e.path)
                                .file_name()
                                .map(|f| f.to_string_lossy().to_string())
                                .unwrap_or_else(|| e.url.clone());
                            done = Some((e.id, name, e.state));
                        }
                    }
                    if done.is_some() {
                        d.save();
                    }
                    drop(d);
                    if let Some((id, name, st)) = done {
                        let _ = proxy_c.send_event(UserEvent::DownloadDone(id, name, st));
                    }
                }
            }
            let _ = proxy_c.send_event(UserEvent::Downloads);
            Ok(())
        }));
        let mut token = Default::default();
        unsafe { op.add_StateChanged(&state_handler, &mut token) }?;

        // Edge-eigenen Download-Dialog unterdrücken - unser Manager übernimmt.
        unsafe { args.SetHandled(true.into()) }?;
        let _ = proxy.send_event(UserEvent::Downloads);
        Ok(())
    }));
    let mut token = Default::default();
    unsafe { core.add_DownloadStarting(&handler, &mut token)? };
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finished_downloads_survive_reload() {
        let p = std::env::temp_dir().join("profox-downloads-test.json");
        let _ = std::fs::remove_file(&p);
        let mut d = Downloads::load(p.clone());
        d.next_id = 3;
        d.list.push(Download {
            id: 3,
            url: "https://ex.com/a.zip".into(),
            path: "C:\\tmp\\a.zip".into(),
            total: 10,
            received: 10,
            state: "done",
            paused: false,
            can_resume: false,
            speed: 0.0,
            started: 0,
            op: None,
            last_bytes: 0,
            last_time: Instant::now(),
        });
        d.save();
        let re = Downloads::load(p.clone());
        assert_eq!(re.list.len(), 1);
        assert_eq!(re.list[0].state, "done");
        assert_eq!(re.next_id, 3); // neue Downloads bekommen keine kollidierenden IDs
        assert!(re.json().contains("a.zip"));
        let _ = std::fs::remove_file(&p);
    }
}
