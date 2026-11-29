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

impl Recorder {
    pub fn spawn() -> Self {
        let (tx, rx) = mpsc::channel::<Cmd>();
        let level = Arc::new(AtomicU32::new(0));
        let lv = level.clone();
        std::thread::Builder::new()
            .name("audio".into())
            .spawn(move || {
                let mut active: Option<Active> = None;
                for cmd in rx {
                    match cmd {
                        Cmd::Start(name, reply) => {
                            active = None;
                            lv.store(0, Ordering::Relaxed);
                            let r = open(&name, lv.clone()).map(|(a, used)| {
                                active = Some(a);
                                used
                            });
                            let _ = reply.send(r);
                        }
                        Cmd::Stop(reply) => {
                            let out = active.take().map(|a| Captured {
                                samples: std::mem::take(&mut *a.buffer.lock().unwrap()),
                                channels: a.channels,
                                rate: a.rate,
                            });
                            lv.store(0, Ordering::Relaxed);
                            let _ = reply.send(out);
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
