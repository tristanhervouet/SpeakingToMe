//! Around a dictation: a sound at the start and at the end (if wanted),
//! and quiet while dictating: what is playing (music, videos) fades out and
//! pauses, the other apps fade out and are muted, then everything fades
//! back in as it was.
//!
//! Players that offer the Windows media controls (Spotify, a browser tab,
//! VLC…) are paused, and played again at the end. Every other app that is
//! making sound is muted, and unmuted at the end. An app that was already
//! paused or muted is left alone.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use windows::core::{Interface, PCWSTR};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as SessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Win32::Media::Audio::{
    eRender, AudioSessionStateActive, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator,
    ISimpleAudioVolume, MMDeviceEnumerator, PlaySoundW, DEVICE_STATE_ACTIVE, SND_ASYNC, SND_MEMORY, SND_NODEFAULT,
};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};

/// The settings: quiet while dictating (on by default), sounds (off).
static QUIET: AtomicBool = AtomicBool::new(false);
static SOUNDS: AtomicBool = AtomicBool::new(false);

static START_SOUND: &[u8] = include_bytes!("../sounds/start.wav");
static END_SOUND: &[u8] = include_bytes!("../sounds/end.wav");

/// How long the other sounds take to fade out, and back in.
const FADE_OUT: Duration = Duration::from_millis(300);
const FADE_IN: Duration = Duration::from_millis(700);
const FADE_STEP: Duration = Duration::from_millis(15);

enum Order {
    Start,
    /// Puts everything back (with the end sound or not), then answers.
    End { sound: bool, done: Option<Sender<()>> },
}

static WORKER: OnceLock<Mutex<Sender<Order>>> = OnceLock::new();

pub fn set_enabled(quiet: bool, sounds: bool) {
    QUIET.store(quiet, Ordering::Relaxed);
    SOUNDS.store(sounds, Ordering::Relaxed);
}

/// The dictation starts (the hold time is reached, or hands-free).
pub fn quiet() {
    if QUIET.load(Ordering::Relaxed) || SOUNDS.load(Ordering::Relaxed) {
        send(Order::Start);
    }
}

/// The recording is over (finished or cancelled). Always runs, so a
/// setting turned off during a dictation still gives the sound back.
pub fn restore() {
    send(Order::End { sound: true, done: None });
}

/// Before the app quits: waits (a little) until the sound is back.
pub fn restore_and_wait() {
    let (tx, rx) = channel();
    send(Order::End { sound: false, done: Some(tx) });
    let _ = rx.recv_timeout(Duration::from_secs(2));
}

fn send(o: Order) {
    let w = WORKER.get_or_init(|| {
        let (tx, rx) = channel::<Order>();
        std::thread::Builder::new()
            .name("media".into())
            .spawn(move || {
                // Core Audio and the media controls both want COM.
                let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
                let mut held = Held::default();
                for o in rx {
                    match o {
                        Order::Start => held.quiet(),
                        Order::End { sound, done } => {
                            held.restore(sound);
                            if let Some(d) = done {
                                let _ = d.send(());
                            }
                        }
                    }
                }
            })
            .expect("media thread");
        Mutex::new(tx)
    });
    let _ = w.lock().unwrap().send(o);
}

/// Plays one of our sounds without waiting. Our own sounds are never
/// muted: [`fade_out_others`] skips our process.
fn play(wav: &'static [u8]) {
    unsafe {
        let _ = PlaySoundW(PCWSTR(wav.as_ptr().cast()), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT);
    }
}

/// An app we muted, and its volume before the fade.
struct Faded {
    volume: ISimpleAudioVolume,
    level: f32,
}

/// What we paused and muted, to put back.
#[derive(Default)]
struct Held {
    active: bool,
    paused: Vec<Session>,
    muted: Vec<Faded>,
}

impl Held {
    fn quiet(&mut self) {
        if self.active {
            return;
        }
        self.active = true;
        if SOUNDS.load(Ordering::Relaxed) {
            play(START_SOUND);
        }
        if !QUIET.load(Ordering::Relaxed) {
            return;
        }
        self.muted = fade_out_others().unwrap_or_else(|e| {
            crate::log!("quiet: mute failed: {e}");
            Vec::new()
        });
        self.paused = pause_players().unwrap_or_else(|e| {
            crate::log!("quiet: pause failed: {e}");
            Vec::new()
        });
        crate::log!("quiet: {} muted, {} paused", self.muted.len(), self.paused.len());
    }

    fn restore(&mut self, sound: bool) {
        if !self.active {
            return;
        }
        self.active = false;
        if sound && SOUNDS.load(Ordering::Relaxed) {
            play(END_SOUND);
        }
        if self.muted.is_empty() && self.paused.is_empty() {
            return;
        }
        // Unmuted at zero, then played, then raised gently.
        for f in &self.muted {
            unsafe {
                let _ = f.volume.SetMasterVolume(0.0, std::ptr::null());
                let _ = f.volume.SetMute(false, std::ptr::null());
            }
        }
        for s in self.paused.drain(..) {
            // Only what is still paused: the user may have stopped it.
            let paused = s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).is_ok_and(|st| st == Status::Paused);
            if paused {
                let _ = s.TryPlayAsync().map(|op| op.join());
            }
        }
        let muted = std::mem::take(&mut self.muted);
        fade(&muted, FADE_IN, |k| k * k);
        for f in &muted {
            let _ = unsafe { f.volume.SetMasterVolume(f.level, std::ptr::null()) };
        }
        crate::log!("quiet: sound restored");
    }
}

/// Sets every app's volume to its own level times `gain(k)`, k going from
/// 0 to 1 over `length`.
fn fade(apps: &[Faded], length: Duration, gain: impl Fn(f32) -> f32) {
    if apps.is_empty() {
        return;
    }
    let steps = (length.as_millis() / FADE_STEP.as_millis()).max(1) as u32;
    for i in 1..=steps {
        let g = gain(i as f32 / steps as f32).clamp(0.0, 1.0);
        for f in apps {
            let _ = unsafe { f.volume.SetMasterVolume(f.level * g, std::ptr::null()) };
        }
        std::thread::sleep(FADE_STEP);
    }
}

/// Pauses every player that is playing, and returns them.
fn pause_players() -> windows::core::Result<Vec<Session>> {
    let manager = SessionManager::RequestAsync()?.join()?;
    let mut paused = Vec::new();
    for s in manager.GetSessions()? {
        let playing = s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).is_ok_and(|st| st == Status::Playing);
        if playing && s.TryPauseAsync().and_then(|op| op.join()).unwrap_or(false) {
            paused.push(s);
        }
    }
    Ok(paused)
}

/// Fades out and mutes every other app making sound on any speaker or
/// headset. Their volume is set back under the mute, so that a crash
/// leaves them muted for the session only, not at zero for good.
fn fade_out_others() -> windows::core::Result<Vec<Faded>> {
    let own = std::process::id();
    let mut apps = Vec::new();
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let all = devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        for i in 0..all.GetCount()? {
            let Ok(manager) = all.Item(i).and_then(|d| d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)) else {
                continue;
            };
            let Ok(sessions) = manager.GetSessionEnumerator() else { continue };
            for j in 0..sessions.GetCount().unwrap_or(0) {
                let Ok(control) = sessions.GetSession(j) else { continue };
                if control.GetState().ok() != Some(AudioSessionStateActive) {
                    continue;
                }
                let Ok(c2) = control.cast::<IAudioSessionControl2>() else { continue };
                if c2.GetProcessId().ok() == Some(own) {
                    continue;
                }
                let Ok(volume) = control.cast::<ISimpleAudioVolume>() else { continue };
                if volume.GetMute().is_ok_and(|m| !m.as_bool())
                    && let Ok(level) = volume.GetMasterVolume()
                {
                    apps.push(Faded { volume, level });
                }
            }
        }
    }
    fade(&apps, FADE_OUT, |k| (1.0 - k) * (1.0 - k));
    apps.retain(|f| unsafe {
        let muted = f.volume.SetMute(true, std::ptr::null()).is_ok();
        let _ = f.volume.SetMasterVolume(f.level, std::ptr::null());
        muted
    });
    Ok(apps)
}

/// Fades out and pauses what plays, checks it, then puts it back: run it
/// while something plays.
#[cfg(test)]
mod tests {
    use super::*;

    fn muted_count(v: &[Faded]) -> usize {
        v.iter().filter(|f| unsafe { f.volume.GetMute() }.is_ok_and(|m| m.as_bool())).count()
    }

    #[test]
    #[ignore]
    fn quiet_probe() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        set_enabled(true, true);
        let mut held = Held::default();
        held.quiet();
        let levels: Vec<f32> = held.muted.iter().map(|f| f.level).collect();
        let check: Vec<Faded> = held.muted.iter().map(|f| Faded { volume: f.volume.clone(), level: f.level }).collect();
        println!("muted {} (really muted {}), paused {}, levels {levels:?}", check.len(), muted_count(&check), held.paused.len());
        std::thread::sleep(Duration::from_secs(2));
        held.restore(true);
        let after: Vec<f32> = check.iter().map(|f| unsafe { f.volume.GetMasterVolume() }.unwrap_or(-1.0)).collect();
        println!("after restore, still muted {}, levels {after:?}", muted_count(&check));
        std::thread::sleep(Duration::from_millis(600));
    }
}
