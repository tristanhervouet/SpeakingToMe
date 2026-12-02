//! Microphone capture (cpal / WASAPI). cpal streams cannot move between
//! threads, so one dedicated thread owns the stream and takes commands.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SizedSample};
use serde::Serialize;

/// Raw capture, before downmix and resampling.
pub struct Captured {
    pub samples: Vec<f32>,
    pub channels: u16,
    pub rate: u32,
}

enum Cmd {
    Start(String, mpsc::Sender<Result<String, String>>),
    /// Goes on recording with another microphone, keeping what was said.
    Switch(String, mpsc::Sender<Result<String, String>>),
    Stop(mpsc::Sender<Option<Captured>>),
}

pub struct Recorder {
    tx: mpsc::Sender<Cmd>,
    /// Recent peak level (0..1) as f32 bits, for the level meter.
    level: Arc<AtomicU32>,
}

#[derive(Serialize)]
pub struct Microphones {
    pub devices: Vec<String>,
    pub default: Option<String>,
}

fn device_name(d: &cpal::Device) -> String {
    #[allow(deprecated)]
    d.name().unwrap_or_else(|_| "?".into())
}

pub fn list() -> Microphones {
    let host = cpal::default_host();
    let devices = host
        .input_devices()
        .map(|it| it.map(|d| device_name(&d)).collect())
        .unwrap_or_default();
    Microphones { devices, default: host.default_input_device().map(|d| device_name(&d)) }
}

/// The chosen microphone, or the Windows default if it is empty or unplugged.
fn pick(name: &str) -> Result<cpal::Device, String> {
    let host = cpal::default_host();
    if !name.is_empty() {
        if let Ok(mut it) = host.input_devices() {
            if let Some(d) = it.find(|d| device_name(d) == name) {
                return Ok(d);
            }
        }
    }
    host.default_input_device().ok_or_else(|| "E:no_mic".to_string())
}

struct Active {
    _stream: cpal::Stream,
    buffer: Arc<Mutex<Vec<f32>>>,
    channels: u16,
    rate: u32,
}

fn build<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    buffer: Arc<Mutex<Vec<f32>>>,
    level: Arc<AtomicU32>,
) -> Result<cpal::Stream, String>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    device
        .build_input_stream(
            config,
            move |data: &[T], _: &cpal::InputCallbackInfo| {
                let mut peak = 0f32;
                if let Ok(mut b) = buffer.lock() {
                    for s in data {
                        let v = s.to_sample::<f32>();
                        peak = peak.max(v.abs());
                        b.push(v);
                    }
                }
                // Fast attack, slow release, so the meter does not flicker.
                let prev = f32::from_bits(level.load(Ordering::Relaxed));
                let next = if peak > prev { peak } else { prev * 0.85 + peak * 0.15 };
                level.store(next.to_bits(), Ordering::Relaxed);
            },
            |e| eprintln!("audio stream error: {e}"),
            None,
        )
        .map_err(|e| format!("E:mic:{e}"))
}

fn open(name: &str, level: Arc<AtomicU32>) -> Result<(Active, String), String> {
    let device = pick(name)?;
    let used = device_name(&device);
    let supported = device.default_input_config().map_err(|e| format!("E:mic:{e}"))?;
    let format = supported.sample_format();
    let config: cpal::StreamConfig = supported.into();
    let buffer = Arc::new(Mutex::new(Vec::<f32>::with_capacity(config.sample_rate.0 as usize * 30)));
    let b = buffer.clone();
    let stream = match format {
        cpal::SampleFormat::F32 => build::<f32>(&device, &config, b, level)?,
        cpal::SampleFormat::I16 => build::<i16>(&device, &config, b, level)?,
        cpal::SampleFormat::U16 => build::<u16>(&device, &config, b, level)?,
        cpal::SampleFormat::I32 => build::<i32>(&device, &config, b, level)?,
        other => return Err(format!("E:mic:unsupported format {other:?}")),
    };
    stream.play().map_err(|e| format!("E:mic:{e}"))?;
    Ok((Active { _stream: stream, buffer, channels: config.channels, rate: config.sample_rate.0 }, used))
}

fn take(a: Active) -> Captured {
    Captured { samples: std::mem::take(&mut *a.buffer.lock().unwrap()), channels: a.channels, rate: a.rate }
}

/// Joins the parts of a recording made with several microphones: each one
/// is made mono and brought to the rate of the first.
fn merge(mut parts: Vec<Captured>) -> Option<Captured> {
    if parts.len() <= 1 {
        return parts.pop();
    }
    let rate = parts[0].rate;
    let mut samples = Vec::new();
    for p in parts {
        let ch = p.channels.max(1) as usize;
        let mono: Vec<f32> = p.samples.chunks(ch).map(|f| f.iter().sum::<f32>() / f.len() as f32).collect();
        if p.rate == rate || mono.is_empty() {
            samples.extend(mono);
            continue;
        }
        // Linear interpolation is enough for speech sent to a transcriber.
        let n = (mono.len() as u64 * rate as u64 / p.rate as u64) as usize;
        let step = p.rate as f64 / rate as f64;
        for i in 0..n {
            let pos = i as f64 * step;
            let j = pos as usize;
            let a = mono[j.min(mono.len() - 1)];
            let b = mono[(j + 1).min(mono.len() - 1)];
            samples.push(a + (b - a) * (pos - j as f64) as f32);
        }
    }
    Some(Captured { samples, channels: 1, rate })
}

impl Recorder {
    pub fn spawn() -> Self {
        let (tx, rx) = mpsc::channel::<Cmd>();
        let level = Arc::new(AtomicU32::new(0));
        let lv = level.clone();
        std::thread::Builder::new()
            .name("audio".into())
            .spawn(move || {
                let mut active: Option<Active> = None;
                // Parts recorded with microphones used before a switch.
                let mut done: Vec<Captured> = Vec::new();
                for cmd in rx {
                    match cmd {
                        Cmd::Start(name, reply) => {
                            active = None;
                            done.clear();
                            lv.store(0, Ordering::Relaxed);
                            let r = open(&name, lv.clone()).map(|(a, used)| {
                                active = Some(a);
                                used
                            });
                            let _ = reply.send(r);
                        }
                        Cmd::Switch(name, reply) => {
                            done.extend(active.take().map(take));
                            let r = open(&name, lv.clone()).map(|(a, used)| {
                                active = Some(a);
                                used
                            });
                            let _ = reply.send(r);
                        }
                        Cmd::Stop(reply) => {
                            done.extend(active.take().map(take));
                            lv.store(0, Ordering::Relaxed);
                            let _ = reply.send(merge(std::mem::take(&mut done)));
                        }
                    }
                }
            })
            .expect("audio thread");
        Self { tx, level }
    }

    /// Starts recording; returns the name of the microphone actually used.
    pub fn start(&self, microphone: &str) -> Result<String, String> {
        let (tx, rx) = mpsc::channel();
        self.tx.send(Cmd::Start(microphone.to_string(), tx)).map_err(|e| e.to_string())?;
        rx.recv().map_err(|e| e.to_string())?
    }

    /// Goes on recording with another microphone; returns the one used.
    pub fn switch(&self, microphone: &str) -> Result<String, String> {
        let (tx, rx) = mpsc::channel();
        self.tx.send(Cmd::Switch(microphone.to_string(), tx)).map_err(|e| e.to_string())?;
        rx.recv().map_err(|e| e.to_string())?
    }

    /// Stops recording and returns what was captured (None if nothing was running).
    pub fn stop(&self) -> Option<Captured> {
        let (tx, rx) = mpsc::channel();
        self.tx.send(Cmd::Stop(tx)).ok()?;
        rx.recv().ok()?
    }

    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Ordering::Relaxed)).clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::{Captured, merge};

    #[test]
    fn merges_parts_from_two_microphones() {
        let a = Captured { samples: vec![0.5; 4], channels: 1, rate: 16_000 };
        // Stereo at 48 kHz: 6 frames become 2 samples at 16 kHz.
        let b = Captured { samples: vec![0.25; 12], channels: 2, rate: 48_000 };
        let m = merge(vec![a, b]).unwrap();
        assert_eq!((m.channels, m.rate, m.samples.len()), (1, 16_000, 6));
        assert!(m.samples[4..].iter().all(|s| (*s - 0.25).abs() < 1e-6));
    }
}
