//! Загрузка звуков саундборда: WAV (любая битность), MP3, OGG Vorbis, FLAC — в моно, до 60 секунд.

use std::path::Path;
use std::sync::Arc;

use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

use crate::dsp::Clip;
use crate::lang::tr;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SoundError {
    Open,
    Format,
    NoTrack,
    NoAudio,
    Codec,
    Read,
    Decode,
}

impl SoundError {
    pub fn text(self) -> &'static str {
        let t = tr();
        match self {
            SoundError::Open => t.snd_open,
            SoundError::Format => t.snd_format,
            SoundError::NoTrack => t.snd_no_track,
            SoundError::NoAudio => t.snd_no_audio,
            SoundError::Codec => t.snd_codec,
            SoundError::Read => t.snd_read,
            SoundError::Decode => t.snd_decode,
        }
    }
}

pub const EXTENSIONS: [&str; 5] = ["wav", "mp3", "ogg", "flac", "oga"];
pub const MAX_SECONDS: usize = 60;

pub fn supported(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| EXTENSIONS.contains(&e.to_lowercase().as_str()))
}

pub fn load(path: &Path) -> Result<Clip, SoundError> {
    let file = std::fs::File::open(path).map_err(|_| SoundError::Open)?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let mut reader = symphonia::default::get_probe()
        .probe(&hint, mss, FormatOptions::default(), MetadataOptions::default())
        .map_err(|_| SoundError::Format)?;
    let track = reader.default_track(TrackType::Audio).ok_or(SoundError::NoTrack)?;
    let track_id = track.id;
    let params = track.codec_params.as_ref().and_then(|c| c.audio()).ok_or(SoundError::NoAudio)?.clone();
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(&params, &AudioDecoderOptions::default())
        .map_err(|_| SoundError::Codec)?;
    let mut rate = params.sample_rate.unwrap_or(0);
    let mut mono: Vec<f32> = Vec::new();
    let mut tmp: Vec<f32> = Vec::new();
    loop {
        let packet = match reader.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) => break,
            Err(Error::IoError(_)) => break,
            Err(_) => return Err(SoundError::Read),
        };
        if packet.track_id != track_id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(buf) => {
                rate = buf.spec().rate();
                let ch = buf.spec().channels().count().max(1);
                buf.copy_to_vec_interleaved(&mut tmp);
                mono.extend(tmp.chunks(ch).map(|f| f.iter().sum::<f32>() / ch as f32));
            }
            Err(Error::DecodeError(_)) => continue,
            Err(_) => return Err(SoundError::Decode),
        }
        if rate > 0 && mono.len() >= rate as usize * MAX_SECONDS {
            mono.truncate(rate as usize * MAX_SECONDS);
            break;
        }
    }
    if mono.is_empty() || rate == 0 {
        return Err(SoundError::NoAudio);
    }
    Ok(Clip { data: Arc::new(mono), rate })
}

pub fn seconds(clip: &Clip) -> f32 {
    clip.data.len() as f32 / clip.rate.max(1) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(path: &Path, rate: u32, channels: u16, frames: usize) {
        let data_len = frames * channels as usize * 2;
        let mut b = Vec::new();
        b.extend(b"RIFF");
        b.extend(((36 + data_len) as u32).to_le_bytes());
        b.extend(b"WAVEfmt ");
        b.extend(16u32.to_le_bytes());
        b.extend(1u16.to_le_bytes());
        b.extend(channels.to_le_bytes());
        b.extend(rate.to_le_bytes());
        b.extend((rate * channels as u32 * 2).to_le_bytes());
        b.extend((channels * 2).to_le_bytes());
        b.extend(16u16.to_le_bytes());
        b.extend(b"data");
        b.extend((data_len as u32).to_le_bytes());
        for i in 0..frames {
            let v = ((i as f32 * 0.05).sin() * 16000.0) as i16;
            for _ in 0..channels {
                b.extend(v.to_le_bytes());
            }
        }
        std::fs::write(path, b).unwrap();
    }

    #[test]
    fn loads_stereo_wav_as_mono() {
        let p = std::env::temp_dir().join("ytp_test_stereo.wav");
        wav(&p, 44100, 2, 44100);
        let clip = load(&p).unwrap();
        assert_eq!(clip.rate, 44100);
        assert_eq!(clip.data.len(), 44100);
        assert!((clip.data[100] - (5.0f32).sin() * 16000.0 / 32768.0).abs() < 1e-3);
    }

    #[test]
    fn rejects_garbage() {
        let p = std::env::temp_dir().join("ytp_test_bad.mp3");
        std::fs::write(&p, b"not a sound").unwrap();
        assert!(load(&p).is_err());
    }
}
