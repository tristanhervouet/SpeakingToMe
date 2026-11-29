//! Microphone capture with cpal (WASAPI on Windows).

use std::io::Write;
use std::path::Path;
use std::sync::{Arc, Mutex};

use anyhow::{Context, bail};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SizedSample};
use voice_core::audio::{self, AudioClip};

fn device_name(d: &cpal::Device) -> String {
    #[allow(deprecated)]
    d.name().unwrap_or_else(|_| "?".into())
}

pub fn list_devices() -> anyhow::Result<()> {
    let host = cpal::default_host();
    let default = host.default_input_device().map(|d| device_name(&d));
    println!("Microphones ({:?}):", host.id());
    for d in host.input_devices()? {
        let name = device_name(&d);
        let mark = if Some(&name) == default.as_ref() { "*" } else { " " };
        let cfg = d
            .default_input_config()
            .map(|c| format!("{} Hz, {} ch, {:?}", c.sample_rate().0, c.channels(), c.sample_format()))
            .unwrap_or_else(|e| format!("unavailable: {e}"));
        println!(" {mark} {name}  [{cfg}]");
    }
    println!("(* = Windows default)");
    Ok(())
}

fn find_device(filter: Option<&str>) -> anyhow::Result<cpal::Device> {
    let host = cpal::default_host();
    match filter {
        None => host.default_input_device().context("no default microphone"),
        Some(f) => {
            let f = f.to_lowercase();
            host.input_devices()?
                .find(|d| device_name(d).to_lowercase().contains(&f))
                .with_context(|| format!("no microphone matches '{f}' (see `devices`)"))
        }
    }
}

fn build_stream<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    buffer: Arc<Mutex<Vec<f32>>>,
) -> anyhow::Result<cpal::Stream>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let stream = device.build_input_stream(
        config,
        move |data: &[T], _: &cpal::InputCallbackInfo| {
            if let Ok(mut b) = buffer.lock() {
                b.extend(data.iter().map(|s| s.to_sample::<f32>()));
            }
        },
        |e| eprintln!("audio stream error: {e}"),
        None,
    )?;
    Ok(stream)
}

/// Records until Enter, returns interleaved samples, channel count and rate.
fn capture(device: &cpal::Device) -> anyhow::Result<(Vec<f32>, u16, u32)> {
    let supported = device.default_input_config()?;
    let format = supported.sample_format();
    let config: cpal::StreamConfig = supported.into();
    let buffer = Arc::new(Mutex::new(Vec::<f32>::new()));
    let stream = match format {
        cpal::SampleFormat::F32 => build_stream::<f32>(device, &config, buffer.clone())?,
        cpal::SampleFormat::I16 => build_stream::<i16>(device, &config, buffer.clone())?,
        cpal::SampleFormat::U16 => build_stream::<u16>(device, &config, buffer.clone())?,
        cpal::SampleFormat::I32 => build_stream::<i32>(device, &config, buffer.clone())?,
        other => bail!("unsupported sample format {other:?}"),
    };
    stream.play()?;
    let mut line = String::new();
    std::io::stdin().read_line(&mut line)?;
    drop(stream);
    let samples = std::mem::take(&mut *buffer.lock().unwrap());
    Ok((samples, config.channels, config.sample_rate.0))
}

pub fn record(name: &str, device: Option<&str>, dir: &Path) -> anyhow::Result<()> {
    if name.is_empty() || name.contains(['/', '\\', '.']) {
        bail!("use a simple name, e.g. rdv-mardi");
    }
    std::fs::create_dir_all(dir)?;
    let wav_path = dir.join(format!("{name}.wav"));
    let txt_path = dir.join(format!("{name}.txt"));

    let device = find_device(device)?;
    println!("Microphone: {}", device_name(&device));
    print!("🎙  Speak now, press Enter to stop… ");
    std::io::stdout().flush()?;

    let (samples, channels, rate) = capture(&device)?;
    let mono = audio::resample(&audio::downmix(&samples, channels), rate, audio::TARGET_RATE);
    let clip = AudioClip::from_mono_16k(&mono)?;
    let peak = audio::peak(&mono);
    std::fs::write(&wav_path, &clip.wav)?;
    println!(
        "Saved {} ({:.1} s, peak level {:.0}%)",
        wav_path.display(),
        clip.duration_ms as f64 / 1000.0,
        peak * 100.0
    );
    if peak < 0.02 {
        println!("⚠  The recording is nearly silent: check the microphone (`devices`, --device).");
    }

    println!("Type the text you expect after correction (Enter to skip):");
    let mut expected = String::new();
    std::io::stdin().read_line(&mut expected)?;
    let expected = expected.trim();
    if !expected.is_empty() {
        std::fs::write(&txt_path, expected)?;
        println!("Saved {}", txt_path.display());
    }
    Ok(())
}
