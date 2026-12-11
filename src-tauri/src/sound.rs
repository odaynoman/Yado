//! Alert sounds, using the sounds that ship with Windows.

#[derive(Clone, Copy, Debug)]
pub enum Chime {
    /// A focus or break timer ran out: a longer alarm.
    Timer,
    /// A coding agent finished its turn.
    AgentDone,
    /// A coding agent is waiting on you.
    AgentWaiting,
    /// A download landed.
    Download,
}

impl Chime {
    fn file(self) -> &'static str {
        match self {
            Chime::Timer => "Alarm03.wav",
            Chime::AgentDone => "Windows Notify System Generic.wav",
            Chime::AgentWaiting => "Windows Notify Messaging.wav",
            Chime::Download => "Windows Notify.wav",
        }
    }
}

/// Plays on its own thread so the caller never blocks. Playback itself is
/// synchronous: an asynchronous sound is cut off when its thread exits.
pub fn play(chime: Chime) {
    std::thread::spawn(move || {
        #[cfg(windows)]
        {
            #[link(name = "winmm")]
            extern "system" {
                fn PlaySoundW(sound: *const u16, module: isize, flags: u32) -> i32;
            }
            const SND_SYNC: u32 = 0x0000;
            const SND_NODEFAULT: u32 = 0x0002;
            const SND_ALIAS: u32 = 0x0001_0000;
            const SND_FILENAME: u32 = 0x0002_0000;

            let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
            let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(Some(0)).collect() };
            let file = wide(&format!("{windir}\\Media\\{}", chime.file()));

            let ok = unsafe {
                PlaySoundW(file.as_ptr(), 0, SND_SYNC | SND_NODEFAULT | SND_FILENAME) != 0
            };
            eprintln!("[sound] {chime:?}: {ok}");
            if !ok {
                let fallback = wide("SystemAsterisk");
                unsafe { PlaySoundW(fallback.as_ptr(), 0, SND_SYNC | SND_ALIAS) };
            }
        }
        #[cfg(not(windows))]
        let _ = chime;
    });
}
