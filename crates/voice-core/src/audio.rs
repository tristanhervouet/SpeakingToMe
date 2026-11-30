//! Audio clip preparation: everything is sent as 16 kHz mono 16-bit WAV.

use std::io::Cursor;

use crate::{Error, Result};

pub const TARGET_RATE: u32 = 16_000;

fn audio_err(e: impl std::fmt::Display) -> Error {
    Error::Audio(e.to_string())
}

/// An encoded clip ready to be sent to a provider.
#[derive(Clone)]
pub struct AudioClip {
    pub wav: Vec<u8>,
    pub duration_ms: u64,
}

impl AudioClip {
    /// Encodes 16 kHz mono samples in [-1, 1].
    pub fn from_mono_16k(samples: &[f32]) -> Result<Self> {
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: TARGET_RATE,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut cursor = Cursor::new(Vec::with_capacity(samples.len() * 2 + 44));
        {
            let mut writer = hound::WavWriter::new(&mut cursor, spec).map_err(audio_err)?;
            for s in samples {
                let v = (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
                writer.write_sample(v).map_err(audio_err)?;
            }
            writer.finalize().map_err(audio_err)?;
        }
        Ok(Self {
            wav: cursor.into_inner(),
            duration_ms: samples.len() as u64 * 1000 / TARGET_RATE as u64,
        })
    }

    /// Captured interleaved samples at any rate and channel count.
    pub fn from_capture(interleaved: &[f32], channels: u16, rate: u32) -> Result<Self> {
        let mono = downmix(interleaved, channels);
        Self::from_mono_16k(&resample(&mono, rate, TARGET_RATE))
    }

    /// Captured audio with the silence before and after the speech removed.
    /// `Ok(None)` when there is no speech at all.
    pub fn from_capture_trimmed(interleaved: &[f32], channels: u16, rate: u32) -> Result<Option<Self>> {
        let mono = resample(&downmix(interleaved, channels), rate, TARGET_RATE);
        match speech_bounds(&mono) {
            Some((start, end)) => Self::from_mono_16k(&mono[start..end]).map(Some),
            None => Ok(None),
        }
    }

    /// Any WAV file, converted to 16 kHz mono.
    pub fn from_wav_bytes(bytes: &[u8]) -> Result<Self> {
        let mut reader = hound::WavReader::new(Cursor::new(bytes)).map_err(audio_err)?;
        let spec = reader.spec();
        let samples: Vec<f32> = match spec.sample_format {
            hound::SampleFormat::Float => reader
                .samples::<f32>()
                .collect::<std::result::Result<_, _>>()
                .map_err(audio_err)?,
            hound::SampleFormat::Int => {
                let scale = (1i64 << (spec.bits_per_sample - 1)) as f32;
                reader
                    .samples::<i32>()
                    .map(|s| s.map(|v| v as f32 / scale))
                    .collect::<std::result::Result<_, _>>()
                    .map_err(audio_err)?
            }
        };
        Self::from_capture(&samples, spec.channels, spec.sample_rate)
    }
}

pub fn downmix(interleaved: &[f32], channels: u16) -> Vec<f32> {
    let ch = channels.max(1) as usize;
    if ch == 1 {
        return interleaved.to_vec();
    }
    interleaved
        .chunks_exact(ch)
        .map(|frame| frame.iter().sum::<f32>() / ch as f32)
        .collect()
}

/// Simple resampler, good enough for speech recognition: box-filter averaging
/// when downsampling (acts as a low-pass), linear interpolation when upsampling.
pub fn resample(input: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to || input.is_empty() {
        return input.to_vec();
    }
    let ratio = from as f64 / to as f64;
    let out_len = (input.len() as f64 / ratio).floor() as usize;
    let mut out = Vec::with_capacity(out_len);
    if ratio > 1.0 {
        for i in 0..out_len {
            let start = (i as f64 * ratio) as usize;
            let end = (((i + 1) as f64 * ratio) as usize).clamp(start + 1, input.len());
            let window = &input[start..end];
            out.push(window.iter().sum::<f32>() / window.len() as f32);
        }
    } else {
        for i in 0..out_len {
            let pos = i as f64 * ratio;
            let idx = pos as usize;
            let frac = (pos - idx as f64) as f32;
            let a = input[idx];
            let b = *input.get(idx + 1).unwrap_or(&a);
            out.push(a + (b - a) * frac);
        }
    }
    out
}

/// Peak level in [0, 1], used to warn about silent recordings.
/// 20 ms frames at 16 kHz.
const FRAME: usize = 320;
/// Speech kept before and after the detected voice (in frames): 300 ms.
const PAD_FRAMES: usize = 15;
/// At least 120 ms of voice to count as speech.
const MIN_SPEECH_FRAMES: usize = 6;

fn rms(frame: &[f32]) -> f32 {
    (frame.iter().map(|s| s * s).sum::<f32>() / frame.len().max(1) as f32).sqrt()
}

/// Simple energy voice detection on 16 kHz mono: returns the sample range
/// that holds speech (with some margin), or `None` if it is all silence.
/// The threshold adapts to the background noise of the microphone.
pub fn speech_bounds(mono: &[f32]) -> Option<(usize, usize)> {
    let levels: Vec<f32> = mono.chunks(FRAME).map(rms).collect();
    if levels.is_empty() {
        return None;
    }
    let mut sorted = levels.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let noise = sorted[sorted.len() / 5];
    let threshold = (noise * 3.0).max(0.006);
    let voiced: Vec<usize> = (0..levels.len()).filter(|&i| levels[i] > threshold).collect();
    if voiced.len() < MIN_SPEECH_FRAMES {
        return None;
    }
    let first = voiced[0].saturating_sub(PAD_FRAMES);
    let last = (voiced[voiced.len() - 1] + 1 + PAD_FRAMES).min(levels.len());
    Some((first * FRAME, (last * FRAME).min(mono.len())))
}

pub fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0f32, |m, s| m.max(s.abs()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resample_48k_to_16k_keeps_duration() {
        let input = vec![0.5f32; 48_000];
        let out = resample(&input, 48_000, 16_000);
        assert_eq!(out.len(), 16_000);
        assert!((out[100] - 0.5).abs() < 1e-6);
    }

    #[test]
    fn wav_roundtrip() {
        let stereo: Vec<f32> = (0..96_000).map(|i| ((i / 2) as f32 * 0.001).sin()).collect();
        let clip = AudioClip::from_capture(&stereo, 2, 48_000).unwrap();
        assert_eq!(clip.duration_ms, 1000);
        let again = AudioClip::from_wav_bytes(&clip.wav).unwrap();
        assert_eq!(again.duration_ms, 1000);
    }

    /// 1 s of faint noise, 1 s of "voice" (a louder tone), 1 s of noise.
    fn noisy_speech() -> Vec<f32> {
        (0..48_000)
            .map(|i| {
                let noise = ((i * 7919 % 101) as f32 / 101.0 - 0.5) * 0.004;
                let voice = if (16_000..32_000).contains(&i) { (i as f32 * 0.05).sin() * 0.2 } else { 0.0 };
                noise + voice
            })
            .collect()
    }

    #[test]
    fn trims_silence_around_speech() {
        let (start, end) = speech_bounds(&noisy_speech()).unwrap();
        // 300 ms of margin on each side of the voice.
        assert!((11_000..=11_400).contains(&start), "start {start}");
        assert!((36_600..=37_000).contains(&end), "end {end}");
    }

    #[test]
    fn silence_is_not_speech() {
        let quiet: Vec<f32> = noisy_speech().iter().enumerate().filter(|(i, _)| !(16_000..32_000).contains(i)).map(|(_, s)| *s).collect();
        assert_eq!(speech_bounds(&quiet), None);
        assert_eq!(speech_bounds(&[]), None);
    }
}
