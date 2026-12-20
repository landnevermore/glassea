//! Torrent-Downloads über librqbit (Magnet-Links aus der Adressleiste).
//!
//! Schutz-Defaults: kein eingehender TCP-Listener, kein UPnP, LSD aus. Ist ein
//! SOCKS5-Proxy gesetzt, wird DHT komplett abgeschaltet (DHT spricht UDP und
//! würde am Proxy vorbei die echte IP zeigen). Der Proxy deckt Peer-TCP-
//! Verbindungen ab; für vollständigen Schutz bleibt ein systemweites VPN nötig.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use librqbit::{
    AddTorrent, AddTorrentOptions, ConnectionOptions, DhtSessionConfig, Session, SessionOptions,
    TorrentStatsState, api::TorrentIdOrHash,
};
use tao::event_loop::EventLoopProxy;

use crate::UserEvent;
use crate::downloads::open;

pub struct Torrent {
    pub id: u32,
    pub url: String,
    pub name: String,
    pub path: String,
    pub total: u64,
    pub received: u64,
    pub state: &'static str, // "progress" | "done" | "failed" | "paused"
    pub speed: f64,         // Bytes/s
    pub error: Option<String>,
    tid: Option<usize>, // Torrent-ID in der librqbit-Session
}

struct Inner {
    session: Option<Arc<Session>>,
    creating: bool, // Session wird gerade im Runtime gestartet
    list: Vec<Torrent>,
    next_id: u32,
    proxy: String,
}

pub struct Torrents {
    // Lazy: Tokio-Runtime und Worker-Threads entstehen erst beim ersten Torrent.
    rt: std::sync::OnceLock<tokio::runtime::Runtime>,
    inner: Arc<Mutex<Inner>>,
    base: PathBuf,
    evproxy: EventLoopProxy<UserEvent>,
}

/// Aktualisiert Fortschritt/Status aller Einträge aus der Session (kurz gelockt, rein synchron).
fn refresh(g: &mut Inner) {
    let Some(session) = g.session.clone() else { return };
    for e in &mut g.list {
        let Some(tid) = e.tid else { continue };
        let Some(h) = session.get(TorrentIdOrHash::Id(tid)) else {
            e.state = "failed";
            e.error = Some("Torrent nicht mehr in der Session".into());
            continue;
        };
        let st = h.stats();
        e.total = st.total_bytes;
        e.received = st.progress_bytes;
        if let Some(n) = h.name() {
            e.name = n;
        }
        e.speed = h
            .live()
            .map(|l| l.down_speed_estimator().mbps() as f64 * 1048576.0)
            .unwrap_or(0.0);
        e.state = if st.finished {
            "done"
        } else {
            match st.state {
                TorrentStatsState::Initializing { .. } | TorrentStatsState::Live => "progress",
                TorrentStatsState::Paused => "paused",
                TorrentStatsState::Error => "failed",
            }
        };
        e.error = st.error;
    }
}

/// Session-Optionen: ohne Proxy DHT an, mit Proxy DHT aus (DHT spricht UDP und
/// würde den SOCKS5-Proxy umgehen). Kein eingehender Listener, kein UPnP, LSD aus.
fn session_options(proxy: &str) -> SessionOptions {
    SessionOptions {
        dht: if proxy.is_empty() {
            Some(DhtSessionConfig { persistence: None, ..Default::default() })
        } else {
            None
        },
        disable_local_service_discovery: true,
        connect: Some(ConnectionOptions {
            proxy_url: (!proxy.is_empty()).then(|| proxy.to_string()),
            enable_tcp: true,
            peer_opts: None,
        }),
        ..Default::default()
    }
}

impl Torrents {
    /// Runtime (und Watchdog) erst beim ersten Torrent starten – sonst zahlen Nutzer,
    /// die nie einen Magnet öffnen, Threads und IO-Treiber beim Start.
    fn runtime(&self) -> &tokio::runtime::Runtime {
        self.rt.get_or_init(|| {
            // Hält das Downloads-Badge aktuell, auch wenn nur Torrents laufen.
            let inner = Arc::clone(&self.inner);
            let evproxy = self.evproxy.clone();
            std::thread::spawn(move || {
                let mut last = 0usize;
                loop {
                    std::thread::sleep(Duration::from_secs(1));
                    let n = {
                        let mut g = inner.lock().unwrap();
                        if g.session.is_none() {
                            0
                        } else {
                            refresh(&mut g);
                            g.list.iter().filter(|e| e.state == "progress").count()
                        }
                    };
                    if n != last {
                        last = n;
                        let _ = evproxy.send_event(UserEvent::Downloads);
                    }
                }
            });
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .expect("tokio runtime")
        })
    }

    pub fn new(dir: &std::path::Path, evproxy: EventLoopProxy<UserEvent>) -> Self {
        let _ = std::fs::create_dir_all(dir.join("Downloads"));
        let proxy = std::fs::read_to_string(dir.join("torrent-proxy.txt"))
            .unwrap_or_default()
            .trim()
            .to_string();
        let inner = Arc::new(Mutex::new(Inner { session: None, creating: false, list: Vec::new(), next_id: 0, proxy }));
        Self { rt: std::sync::OnceLock::new(), inner, base: dir.to_path_buf(), evproxy }
    }

    /// Liefert die Session, startet sie beim ersten Mal aber im Runtime statt unter dem Mutex:
    /// Session-Start (DHT-Sockets, Storage) kann hunderte ms dauern und blockierte sonst
    /// den Event-Loop und jede andere Torrent-Operation.
    async fn ensure_session(inner: &Mutex<Inner>, base: &std::path::Path) -> Option<Arc<Session>> {
        let mut start = false;
        {
            let mut g = inner.lock().unwrap();
            if let Some(s) = &g.session {
                return Some(s.clone());
            }
            if !g.creating {
                g.creating = true;
                start = true;
            }
        }
        if start {
            let proxy = inner.lock().unwrap().proxy.clone();
            let res = Session::new_with_opts(base.to_path_buf(), session_options(&proxy)).await;
            let mut g = inner.lock().unwrap();
            g.creating = false;
            match res {
                Ok(s) => g.session = Some(s),
                Err(e) => {
                    eprintln!("torrents: Session-Start fehlgeschlagen: {e:#}");
                    return None;
                }
            }
        } else {
            // Ein anderer Torrent startet die Session gerade: kurz warten statt doppelt zu starten.
            loop {
                tokio::time::sleep(Duration::from_millis(50)).await;
                let g = inner.lock().unwrap();
                if !g.creating {
                    return g.session.clone();
                }
            }
        }
        inner.lock().unwrap().session.clone()
    }

    pub fn add(&self, url: &str) -> Option<u32> {
        let id = {
            let mut g = self.inner.lock().unwrap();
            g.next_id += 1;
            let id = g.next_id;
            g.list.push(Torrent {
                id,
                url: url.to_string(),
                name: String::new(),
                path: self.base.join("Downloads").display().to_string(),
                total: 0,
                received: 0,
                state: "progress",
                speed: 0.0,
                error: None,
                tid: None,
            });
            id
        };
        let inner = Arc::clone(&self.inner);
        let evproxy = self.evproxy.clone();
        let url = url.to_string();
        let base = self.base.join("Downloads");
        self.runtime().spawn(async move {
            let Some(session) = Self::ensure_session(&inner, &base).await else {
                let mut g = inner.lock().unwrap();
                if let Some(e) = g.list.iter_mut().find(|e| e.id == id) {
                    e.state = "failed";
                    e.error = Some("Torrent-Session nicht verfügbar".into());
                }
                drop(g);
                let _ = evproxy.send_event(UserEvent::Downloads);
                return;
            };
            let res = session
                .add_torrent(
                    AddTorrent::from_url(url),
                    Some(AddTorrentOptions { overwrite: true, ..Default::default() }),
                )
                .await;
            {
                let mut g = inner.lock().unwrap();
                if let Some(e) = g.list.iter_mut().find(|e| e.id == id) {
                    match res {
                        Ok(r) => match r.into_handle() {
                            Some(h) => {
                                e.tid = Some(h.id());
                                e.name = h.name().unwrap_or_default();
                                e.path = h.output_folder().display().to_string();
                            }
                            None => {
                                e.state = "failed";
                                e.error = Some("Torrent ohne Handle".into());
                            }
                        },
                        Err(err) => {
                            e.state = "failed";
                            e.error = Some(format!("{err:#}"));
                        }
                    }
                }
                // Gleicher Torrent doppelt hinzugefügt: neuen Eintrag verwerfen, der alte steuert weiter.
                if let Some(tid) = g.list.iter().find(|e| e.id == id).and_then(|e| e.tid) {
                    if g.list.iter().filter(|e| e.tid == Some(tid)).count() > 1 {
                        g.list.retain(|e| e.id != id);
                    }
                }
            }
            let _ = evproxy.send_event(UserEvent::Downloads);
        });
        Some(id)
    }

    pub fn command(&self, cmd: &str, id: u32) {
        let (session, tid) = {
            let mut g = self.inner.lock().unwrap();
            let Some(idx) = g.list.iter().position(|e| e.id == id) else { return };
            match cmd {
                "open" | "show" => {
                    open(&g.list[idx].path, cmd == "show");
                    return;
                }
                "cancel" => {
                    let e = g.list.remove(idx);
                    if let (Some(s), Some(t)) = (g.session.clone(), e.tid) {
                        self.runtime().spawn(async move {
                            let _ = s.delete(TorrentIdOrHash::Id(t), false).await;
                        });
                    }
                    return;
                }
                "pause" => g.list[idx].state = "paused",
                "resume" => g.list[idx].state = "progress",
                _ => return,
            }
            let tid = g.list[idx].tid;
            (g.session.clone(), tid)
        };
        let (Some(session), Some(tid)) = (session, tid) else { return };
        match cmd {
            "pause" => {
                self.runtime().spawn(async move {
                    if let Some(h) = session.get(TorrentIdOrHash::Id(tid)) {
                        let _ = session.pause(&h).await;
                    }
                });
            }
            "resume" => {
                self.runtime().spawn(async move {
                    if let Some(h) = session.get(TorrentIdOrHash::Id(tid)) {
                        let _ = session.unpause(&h).await;
                    }
                });
            }
            _ => {}
        }
    }

    pub fn json(&self) -> String {
        let mut g = self.inner.lock().unwrap();
        refresh(&mut g);
        let arr: Vec<serde_json::Value> = g
            .list
            .iter()
            .map(|e| {
                serde_json::json!({
                    "id": e.id, "url": e.url, "name": e.name, "path": e.path,
                    "total": e.total, "received": e.received, "state": e.state,
                    "speed": e.speed.round(), "error": e.error,
                })
            })
            .collect();
        serde_json::Value::Array(arr).to_string()
    }

    pub fn active_count(&self) -> usize {
        let mut g = self.inner.lock().unwrap();
        refresh(&mut g);
        g.list.iter().filter(|e| e.state == "progress").count()
    }

    pub fn proxy(&self) -> String {
        self.inner.lock().unwrap().proxy.clone()
    }

    pub fn set_proxy(&self, url: &str) {
        let url = url.trim().to_string();
        self.inner.lock().unwrap().proxy = url.clone();
        let _ = std::fs::write(self.base.join("torrent-proxy.txt"), url);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proxy_disables_dht() {
        let o = session_options("socks5h://127.0.0.1:9050");
        assert!(o.dht.is_none(), "DHT muss mit Proxy aus sein (UDP umgeht den Proxy)");
        assert_eq!(
            o.connect.as_ref().unwrap().proxy_url.as_deref(),
            Some("socks5h://127.0.0.1:9050")
        );
        assert!(o.disable_local_service_discovery);

        let o = session_options("");
        assert!(o.dht.is_some());
        assert!(o.connect.as_ref().unwrap().proxy_url.is_none());
    }
}
