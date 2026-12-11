//! System media integration.
//!
//! On Windows this talks to the System Media Transport Controls (SMTC) —
//! the same pipeline the volume flyout uses — so every app that exposes
//! system media controls (Spotify, Chrome, players, …) shows up in the
//! widget with title/artist/app, transport controls and a seekable
//! timeline. On other platforms the command surface still exists but
//! reports "unsupported".

use serde::Serialize;
use std::sync::Mutex;
use tauri::State;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaInfo {
    pub title: String,
    pub artist: String,
    pub app: String,
    pub playing: bool,
    pub position_sec: f64,
    pub duration_sec: f64,
}

/// Last state sent to the UI, so a freshly loaded page can catch up.
#[derive(Debug, Clone, Serialize)]
pub struct Snapshot {
    pub info: Option<MediaInfo>,
    /// Album art as a data URL.
    pub art: Option<String>,
}

static LATEST: Mutex<Snapshot> = Mutex::new(Snapshot {
    info: None,
    art: None,
});

#[tauri::command]
pub fn media_snapshot() -> Snapshot {
    LATEST.lock().map(|s| s.clone()).unwrap_or(Snapshot {
        info: None,
        art: None,
    })
}

#[cfg(windows)]
mod smtc {
    use super::{MediaInfo, LATEST};
    use base64::Engine as _;
    use std::sync::Mutex;
    use std::time::Duration;
    use tauri::{AppHandle, Emitter, Manager};
    use windows::Foundation::TimeSpan;
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus,
    };
    pub use windows::Media::Control::GlobalSystemMediaTransportControlsSession;
    use windows_collections::IVectorView;

    const POLL_INTERVAL: Duration = Duration::from_millis(1000);

    /// The session the widget is currently bound to; commands act on it.
    #[derive(Default)]
    pub struct MediaHandle(pub Mutex<Option<GlobalSystemMediaTransportControlsSession>>);

    fn hstring_str(h: &windows::core::HSTRING) -> String {
        h.to_string_lossy()
    }

    fn seconds(t: TimeSpan) -> f64 {
        t.Duration as f64 / 10_000_000.0
    }

    /// "Microsoft.ZuneMusic_8wekyb3d8bbwe!App" -> "ZuneMusic"; "chrome" -> "Chrome".
    fn pretty_app(aumid: &str) -> String {
        let base = aumid.split('!').next().unwrap_or(aumid);
        let name = base.split('_').next().unwrap_or(base);
        let leaf = name.rsplit(['.', '\\', '/']).next().unwrap_or(name);
        let mut chars = leaf.chars();
        match chars.next() {
            Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
            None => String::new(),
        }
    }

    /// Picks the active session: the playing one if any, else the first.
    fn pick_session(
        sessions: &IVectorView<GlobalSystemMediaTransportControlsSession>,
    ) -> Option<GlobalSystemMediaTransportControlsSession> {
        let mut fallback = None;
        for session in sessions {
            let playing = session
                .GetPlaybackInfo()
                .ok()
                .and_then(|info| info.PlaybackStatus().ok())
                .is_some_and(
                    |st| st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing,
                );
            if playing {
                return Some(session);
            }
            // Overlays (e.g. the Xbox Game Bar) register idle sessions
            // with no title; those are not "something you were playing".
            let titled = await_op(session.TryGetMediaPropertiesAsync())
                .and_then(|p| p.Title().ok())
                .is_some_and(|t| !t.is_empty());
            if titled && fallback.is_none() {
                fallback = Some(session);
            }
        }
        fallback
    }

    fn read_info(session: &GlobalSystemMediaTransportControlsSession) -> Option<MediaInfo> {
        let playing = session
            .GetPlaybackInfo()
            .ok()?
            .PlaybackStatus()
            .ok()?
            == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;

        let props = await_op(session.TryGetMediaPropertiesAsync())?;
        let app = pretty_app(&hstring_str(&session.SourceAppUserModelId().ok()?));

        let (position_sec, duration_sec) = match session.GetTimelineProperties() {
            Ok(t) => (
                t.Position().map(seconds).unwrap_or(0.0),
                t.EndTime().map(seconds).unwrap_or(0.0),
            ),
            Err(_) => (0.0, 0.0),
        };

        Some(MediaInfo {
            title: hstring_str(&props.Title().ok()?),
            artist: hstring_str(&props.Artist().ok()?),
            app,
            playing,
            position_sec,
            duration_sec,
        })
    }

    /// Blocks on a WinRT async operation (called from the poll thread only).
    pub fn await_op<T: windows::core::RuntimeType>(
        op: windows::core::Result<windows_future::IAsyncOperation<T>>,
    ) -> Option<T> {
        op.ok()?.get().ok()
    }

    /// Reads the session's cover image into a data URL.
    fn read_art(session: &GlobalSystemMediaTransportControlsSession) -> Option<String> {
        use windows::Storage::Streams::DataReader;

        let props = await_op(session.TryGetMediaPropertiesAsync())?;
        let stream = await_op(props.Thumbnail().ok()?.OpenReadAsync())?;
        let size = u32::try_from(stream.Size().ok()?).ok()?;
        if size == 0 || size > 5_000_000 {
            return None;
        }
        let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0).ok()?).ok()?;
        reader.LoadAsync(size).ok()?.get().ok()?;
        let mut bytes = vec![0u8; size as usize];
        reader.ReadBytes(&mut bytes).ok()?;
        let mime = stream
            .ContentType()
            .map(|s| s.to_string_lossy())
            .ok()
            .filter(|s| s.starts_with("image/"))
            .unwrap_or_else(|| "image/png".into());
        Some(format!(
            "data:{mime};base64,{}",
            base64::engine::general_purpose::STANDARD.encode(bytes)
        ))
    }

    pub fn spawn(app: AppHandle) {
        std::thread::spawn(move || {
            let manager =
                match await_op(GlobalSystemMediaTransportControlsSessionManager::RequestAsync())
                {
                    Some(m) => m,
                    None => {
                        eprintln!("[media] SMTC unavailable");
                        return;
                    }
                };

            let mut cached: Option<MediaInfo> = None;
            let mut art_key = String::new();
            let mut art: Option<String> = None;
            // Players often publish the cover a moment after the title,
            // so keep re-reading for a few polls after a track change.
            let mut art_polls = 0u8;
            loop {
                std::thread::sleep(POLL_INTERVAL);

                let Ok(sessions) = manager.GetSessions() else {
                    continue;
                };
                let Some(session) = pick_session(&sessions) else {
                    if cached.is_some() {
                        cached = None;
                        art = None;
                        art_key.clear();
                        if let Ok(mut latest) = LATEST.lock() {
                            latest.info = None;
                            latest.art = None;
                        }
                        let _ = app.emit("media://state", Option::<MediaInfo>::None);
                        if let Some(handle) = app.try_state::<MediaHandle>() {
                            *handle.0.lock().unwrap() = None;
                        }
                    }
                    continue;
                };

                let Some(info) = read_info(&session) else {
                    continue;
                };
                let key = format!("{}\u{1}{}\u{1}{}", info.title, info.artist, info.app);
                if key != art_key {
                    art_key = key;
                    art_polls = 4;
                    art = None;
                    let _ = app.emit("media://art", Option::<String>::None);
                }
                if art_polls > 0 {
                    art_polls -= 1;
                    let fresh = read_art(&session);
                    if fresh.is_some() && fresh != art {
                        art = fresh;
                        let _ = app.emit("media://art", art.clone());
                    }
                }
                if let Ok(mut latest) = LATEST.lock() {
                    latest.info = Some(info.clone());
                    latest.art = art.clone();
                }

                // Round the position so the 1 s poll doesn't re-emit constantly.
                let mut emit_info = info.clone();
                emit_info.position_sec = (emit_info.position_sec * 10.0).round() / 10.0;

                if cached.as_ref() != Some(&emit_info) {
                    cached = Some(emit_info);
                    if let Some(handle) = app.try_state::<MediaHandle>() {
                        *handle.0.lock().unwrap() = Some(session.clone());
                    }
                    let _ = app.emit("media://state", Some(info));
                }
            }
        });
    }

    pub fn play(session: &GlobalSystemMediaTransportControlsSession) -> Option<()> {
        await_op(session.TryPlayAsync()).map(|_| ())
    }

    pub fn pause(session: &GlobalSystemMediaTransportControlsSession) -> Option<()> {
        await_op(session.TryPauseAsync()).map(|_| ())
    }

    pub fn next(session: &GlobalSystemMediaTransportControlsSession) -> Option<()> {
        await_op(session.TrySkipNextAsync()).map(|_| ())
    }

    pub fn prev(session: &GlobalSystemMediaTransportControlsSession) -> Option<()> {
        await_op(session.TrySkipPreviousAsync()).map(|_| ())
    }

    pub fn seek(session: &GlobalSystemMediaTransportControlsSession, position_sec: f64) -> Option<()> {
        let ticks = (position_sec * 10_000_000.0).round() as i64;
        await_op(session.TryChangePlaybackPositionAsync(ticks)).map(|_| ())
    }
}

#[cfg(windows)]
pub use smtc::spawn;

/// The managed media state: a WinRT session handle on Windows.
#[cfg(windows)]
pub type MediaState = smtc::MediaHandle;
#[cfg(not(windows))]
pub struct MediaState;

#[cfg(not(windows))]
impl Default for MediaState {
    fn default() -> Self {
        Self
    }
}

fn with_session<R>(
    state: &State<MediaState>,
    #[cfg(windows)] f: impl FnOnce(&smtc::GlobalSystemMediaTransportControlsSession) -> Option<R>,
) -> Option<R> {
    #[cfg(windows)]
    {
        let guard = state.0.lock().ok();
        let session = guard.as_ref()?.as_ref()?;
        f(session)
    }
    #[cfg(not(windows))]
    {
        let _ = state;
        None
    }
}

#[tauri::command]
pub fn media_play(state: State<'_, MediaState>) -> Result<(), String> {
    #[cfg(windows)]
    {
        with_session(&state, smtc::play).ok_or_else(|| "no active media session".into())
    }
    #[cfg(not(windows))]
    {
        let _ = state;
        Err("media is only supported on Windows".into())
    }
}

#[tauri::command]
pub fn media_pause(state: State<'_, MediaState>) -> Result<(), String> {
    #[cfg(windows)]
    {
        with_session(&state, smtc::pause).ok_or_else(|| "no active media session".into())
    }
    #[cfg(not(windows))]
    {
        let _ = state;
        Err("media is only supported on Windows".into())
    }
}

#[tauri::command]
pub fn media_next(state: State<'_, MediaState>) -> Result<(), String> {
    #[cfg(windows)]
    {
        with_session(&state, smtc::next).ok_or_else(|| "no active media session".into())
    }
    #[cfg(not(windows))]
    {
        let _ = state;
        Err("media is only supported on Windows".into())
    }
}

#[tauri::command]
pub fn media_prev(state: State<'_, MediaState>) -> Result<(), String> {
    #[cfg(windows)]
    {
        with_session(&state, smtc::prev).ok_or_else(|| "no active media session".into())
    }
    #[cfg(not(windows))]
    {
        let _ = state;
        Err("media is only supported on Windows".into())
    }
}

#[tauri::command]
pub fn media_seek(state: State<'_, MediaState>, position_sec: f64) -> Result<(), String> {
    #[cfg(windows)]
    {
        with_session(&state, |s| smtc::seek(s, position_sec))
            .ok_or_else(|| "no active media session".into())
    }
    #[cfg(not(windows))]
    {
        let _ = (state, position_sec);
        Err("media is only supported on Windows".into())
    }
}
