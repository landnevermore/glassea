//! Screenshot-Dateinamen: `Downloads\glassea-screenshot-YYYY-MM-DD-HHMMSS.png`.
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Rate-Limit pro Tab: mindestens 500 ms Abstand, höchstens 5 Captures pro Minute.
pub const MIN_INTERVAL_MS: u64 = 500;
pub const MAX_PER_MINUTE: usize = 5;
pub const WINDOW_SECS: u64 = 60;

/// Zeitstempel im Dateinamen: `YYYY-MM-DD-HHMMSS`.
pub fn file_stamp(year: u16, month: u16, day: u16, hour: u16, minute: u16, second: u16) -> String {
    format!("{year:04}-{month:02}-{day:02}-{hour:02}{minute:02}{second:02}")
}

pub fn file_name(stamp: &str) -> String {
    format!("glassea-screenshot-{stamp}.png")
}

/// Temporärer Pfad während des asynchronen Captures (`<ziel>.png.tmp`); erst nach
/// erfolgreichem Schreiben wird er auf den finalen Namen umbenannt.
pub fn temp_path(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_os_string();
    s.push(".tmp");
    PathBuf::from(s)
}

/// Freier Zielpfad in `dir`; bei Namenskollision (gleiche Sekunde) `-2`, `-3`, … vor `.png`.
pub fn unique_path(dir: &Path, stamp: &str, exists: impl Fn(&Path) -> bool) -> PathBuf {
    let first = dir.join(file_name(stamp));
    if !exists(&first) {
        return first;
    }
    let mut n = 2u32;
    loop {
        let p = dir.join(format!("glassea-screenshot-{stamp}-{n}.png"));
        if !exists(&p) {
            return p;
        }
        n += 1;
    }
}

/// Erlaubt einen Screenshot-Versuch?
/// - max. 1 pro 500 ms pro Tab,
/// - max. 5 in den letzten 60 s pro Tab.
///
/// `times` enthält die Zeitpunkte erfolgreicher Versuche; abgelehnte Versuche werden nicht
/// eingetragen (ein Spam-Fenster verlängert die Sperre also nicht).
pub fn allow_capture(times: &mut Vec<Instant>, now: Instant) -> bool {
    let window = Duration::from_secs(WINDOW_SECS);
    times.retain(|t| now.saturating_duration_since(*t) < window);
    if times.len() >= MAX_PER_MINUTE {
        return false;
    }
    if let Some(last) = times.last() {
        if now.saturating_duration_since(*last) < Duration::from_millis(MIN_INTERVAL_MS) {
            return false;
        }
    }
    times.push(now);
    true
}

/// Fallback ohne Known-Folder-API: `%USERPROFILE%\Downloads`, sonst Temp.
pub fn fallback_downloads_dir() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .map(|p| PathBuf::from(p).join("Downloads"))
        .unwrap_or_else(std::env::temp_dir)
}

/// Windows-Downloads-Ordner über `SHGetKnownFolderPath(FOLDERID_Downloads)`.
#[cfg(windows)]
fn known_downloads_dir() -> Result<PathBuf, String> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{FOLDERID_Downloads, KNOWN_FOLDER_FLAG, SHGetKnownFolderPath};
    let raw = unsafe { SHGetKnownFolderPath(&FOLDERID_Downloads, KNOWN_FOLDER_FLAG(0), None) }
        .map_err(|e| e.to_string())?;
    let text = unsafe { raw.to_string() };
    unsafe { CoTaskMemFree(Some(raw.as_ptr() as *const core::ffi::c_void)) };
    let text = text.map_err(|e| e.to_string())?;
    if text.is_empty() {
        return Err("Downloads-Ordner leer".into());
    }
    Ok(PathBuf::from(text))
}

/// Download-Zielordner: Known Folder `FOLDERID_Downloads`, sonst `%USERPROFILE%\Downloads`/Temp.
pub fn downloads_dir() -> PathBuf {
    #[cfg(windows)]
    if let Ok(dir) = known_downloads_dir() {
        return dir;
    }
    fallback_downloads_dir()
}

/// Aktuelle lokale Zeit als Dateiname-Stempel (nur Windows, wird im Browser ohnehin nur dort gebaut).
#[cfg(windows)]
pub fn local_now() -> String {
    #[repr(C)]
    struct SystemTime {
        year: u16,
        month: u16,
        day_of_week: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        milliseconds: u16,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetLocalTime(lpSystemTime: *mut SystemTime);
    }
    let mut st: SystemTime = unsafe { std::mem::zeroed() };
    unsafe { GetLocalTime(&mut st) };
    file_stamp(st.year, st.month, st.day, st.hour, st.minute, st.second)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamp_and_name_format() {
        let stamp = file_stamp(2026, 12, 26, 9, 5, 7);
        assert_eq!(stamp, "2026-12-26-090507");
        assert_eq!(file_name(&stamp), "glassea-screenshot-2026-12-26-090507.png");
        // Windows-Dateinamen dürfen keine ':' enthalten – der Stempel trennt nur mit '-'.
        assert!(!stamp.contains(':') && !stamp.contains('/') && !stamp.contains('\\'));
    }

    #[test]
    fn local_now_matches_filename_pattern() {
        let s = local_now();
        assert_eq!(s.len(), 17, "YYYY-MM-DD-HHMMSS erwartet, got {s}");
        for (i, c) in s.chars().enumerate() {
            if i == 4 || i == 7 || i == 10 {
                assert_eq!(c, '-', "Trennstrich an Position {i}: {s}");
            } else {
                assert!(c.is_ascii_digit(), "Ziffer an Position {i}: {s}");
            }
        }
    }

    #[test]
    fn downloads_dir_is_absolute() {
        let dir = downloads_dir();
        assert!(dir.is_absolute(), "Downloads-Ordner erwartet, got {}", dir.display());
        assert!(fallback_downloads_dir().is_absolute() || fallback_downloads_dir().starts_with(std::env::temp_dir()));
    }

    #[test]
    fn unique_path_avoids_overwriting_same_second() {
        let dir = Path::new(r"C:\Users\test\Downloads");
        let stamp = "2026-12-26-090507";
        let none = unique_path(dir, stamp, |_| false);
        assert_eq!(none, dir.join("glassea-screenshot-2026-12-26-090507.png"));
        let taken2 = unique_path(dir, stamp, |p| {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            name == "glassea-screenshot-2026-12-26-090507.png"
                || name == "glassea-screenshot-2026-12-26-090507-2.png"
        });
        assert_eq!(taken2, dir.join("glassea-screenshot-2026-12-26-090507-3.png"));
        assert_eq!(
            temp_path(&none),
            dir.join("glassea-screenshot-2026-12-26-090507.png.tmp")
        );
    }

    #[test]
    fn rate_limit_blocks_burst_and_caps_per_minute() {
        let t0 = Instant::now();
        let mut times: Vec<Instant> = Vec::new();
        // 1. sofort erlaubt
        assert!(allow_capture(&mut times, t0));
        // 2. unter 500 ms still verworfen, kein Eintrag
        assert!(!allow_capture(&mut times, t0 + Duration::from_millis(499)));
        // 3.-6. im 500-ms-Raster bis 5 pro Minute erlaubt
        for ms in [500u64, 1000, 1500, 2000] {
            assert!(allow_capture(&mut times, t0 + Duration::from_millis(ms)), "ms={ms}");
        }
        // 6. Versuch innerhalb des 60-s-Fensters trotz Abstand >500 ms verworfen
        assert!(!allow_capture(&mut times, t0 + Duration::from_millis(2500)));
        assert!(!allow_capture(&mut times, t0 + Duration::from_millis(10_000)));
        // Nach Ablauf des ersten Eintrags (60,5 s: t0+500ms ist raus) ist wieder Platz
        assert!(allow_capture(&mut times, t0 + Duration::from_millis(60_500)));
    }

    #[test]
    fn rust_capture_wiring() {
        let src = include_str!("main.rs");
        assert!(src.contains("CapturePreviewCompletedHandler"));
        assert!(src.contains("COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG"));
        assert!(src.contains("fn screenshot_tab"));
        assert!(src.contains("UserEvent::Screenshot("));
        assert!(src.contains("SHCreateStreamOnFileEx"));
        // Known-Folder-Pfad wird auch vom Lesezeichen-Export genutzt.
        let export = src.split("fn export_bookmarks").nth(1).unwrap_or("");
        let export_body = export.split("fn import_bookmarks").next().unwrap_or(export);
        assert!(export_body.contains("screenshot::downloads_dir()"));
        assert!(src.contains("SHCreateStreamOnFileEx"));
    }

    #[test]
    fn shortcut_and_palette_wiring() {
        let act = crate::shortcuts::action("view.screenshot").expect("Screenshot-Shortcut fehlt");
        assert_eq!(act.default, "Ctrl+Shift+S");
        assert!(crate::PALETTE_COMMAND_IDS.contains(&"view.screenshot"));
        assert!(crate::PALETTE_COMMAND_IDS.contains(&"view.pip"));
        assert!(crate::CHROME_HTML.contains("id: 'view.screenshot'"));
        assert!(crate::CHROME_HTML.contains("id: 'view.pip'"));
        assert!(crate::CHROME_HTML.contains("case 'view.screenshot': send('screenshot'); break;"));
        assert!(crate::CHROME_HTML.contains("send('screenshot ' + tabEl.dataset.tabid)"));
        assert!(crate::CONTENT_JS.contains("'view.screenshot': 'screenshot'"));
        // Content-Shortcut sendet nur bei aktiver Nutzeraktivierung.
        assert!(crate::CONTENT_JS.contains("navigator.userActivation"));
        assert!(crate::CONTENT_JS.contains("isActive"));
    }

    #[test]
    fn content_media_and_pip_wiring() {
        // Media-Tasten: JS-Listener für die DOM-Keys; PiP nur über die echte Browser-API.
        let js = crate::CONTENT_JS;
        assert!(js.contains("MediaPlayPause"));
        assert!(js.contains("MediaTrackNext"));
        assert!(js.contains("MediaTrackPrevious"));
        assert!(js.contains("__profoxLargestMedia"));
        assert!(js.contains("__profoxTogglePip"));
        assert!(js.contains("document.pictureInPictureEnabled"));
        assert!(js.contains("requestPictureInPicture"));
        assert!(js.contains("__profoxPipPending"));
        // Media-Tasten bleiben bewusst reiner JS-Listener (kein WM_APPCOMMAND-Pfad im Fenster).
        assert!(!include_str!("main.rs").contains("WM_APPCOMMAND"));
    }

    #[test]
    fn docs_mention_media_key_limit_and_content_ipc() {
        let docs = include_str!("../docs/SAFETY.md");
        assert!(docs.contains("WM_APPCOMMAND"));
        assert!(docs.contains("Bild-in-Bild"));
        assert!(docs.contains("akzeptierte Content-IPC"));
        assert!(docs.contains("500 ms"));
        assert!(!docs.contains("Nur auf explizite Nutzeraktion"));
    }

    #[test]
    fn js_media_and_pip_behaviour_via_node() {
        let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("scripts")
            .join("test-media.mjs");
        match std::process::Command::new("node").arg(&script).output() {
            Ok(out) => assert!(
                out.status.success(),
                "Node-Medien-Test fehlgeschlagen:\n{}\n{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            ),
            Err(_) => {}
        }
    }
}
