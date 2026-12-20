//! Сейвы: всё сохраняется само в %APPDATA%\YTP Mic\settings.json, плюс именованные наборы эффектов.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct EffectCfg {
    pub key: Option<String>,
    /// Сила 0–100 %.
    pub strength: f32,
}

impl Default for EffectCfg {
    fn default() -> Self {
        Self { key: None, strength: 100.0 }
    }
}

/// Всё, что относится к эффектам: это и есть именованный сейв.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Sound {
    pub effects: Vec<EffectCfg>,
    pub fragment_ms: f32,
    pub root: usize,
    pub mode: usize,
    pub correction: f32,
    /// Тон голоса, полутоны −12…+12.
    pub pitch: f32,
    /// Громкий микрофон (F3): громкость после эффекта %, жёсткость %.
    pub f3_boost: f32,
    pub f3_drive: f32,
    /// YTP Chaos: темп смены кусков % (100 — как было) и безумие %.
    pub chaos_tempo: f32,
    pub chaos_madness: f32,
    /// Автотюн сам подбирает тональность.
    pub auto_key: bool,
    pub latch: bool,
}

impl Default for Sound {
    fn default() -> Self {
        Self {
            effects: (1..=12).map(|i| EffectCfg { key: Some(format!("F{i}")), strength: 100.0 }).collect(),
            fragment_ms: 280.0,
            root: 0,
            mode: 0,
            correction: 100.0,
            pitch: 0.0,
            f3_boost: 100.0,
            f3_drive: 60.0,
            chaos_tempo: 100.0,
            chaos_madness: 50.0,
            auto_key: false,
            latch: false,
        }
    }
}

impl Sound {
    /// Чинит сейв после ручной правки файла: ровно 12 эффектов, значения в пределах ползунков.
    pub fn fix(&mut self) {
        let base = Sound::default();
        self.effects.resize(12, EffectCfg::default());
        for (i, e) in self.effects.iter_mut().enumerate() {
            e.strength = e.strength.clamp(0.0, 100.0);
            if e.key.as_deref().is_some_and(|k| crate::keys::vk(k).is_none()) {
                e.key = base.effects[i].key.clone();
            }
        }
        self.fragment_ms = self.fragment_ms.clamp(80.0, 950.0);
        self.root = self.root.min(11);
        self.mode = self.mode.min(2);
        self.correction = self.correction.clamp(0.0, 100.0);
        self.pitch = self.pitch.clamp(-12.0, 12.0);
        self.f3_boost = self.f3_boost.clamp(0.0, 200.0);
        self.f3_drive = self.f3_drive.clamp(0.0, 100.0);
        self.chaos_tempo = self.chaos_tempo.clamp(50.0, 200.0);
        self.chaos_madness = self.chaos_madness.clamp(0.0, 100.0);
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct PadCfg {
    pub name: String,
    pub path: String,
    pub key: Option<String>,
    /// Громкость 0–150 %.
    pub volume: f32,
}

impl Default for PadCfg {
    fn default() -> Self {
        Self { name: String::new(), path: String::new(), key: None, volume: 100.0 }
    }
}

/// Плейлист саундборда. Звуки открытого плейлиста лежат в `Settings::pads`, у него здесь пустой список.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Playlist {
    pub name: String,
    pub pads: Vec<PadCfg>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Preset {
    pub name: String,
    pub sound: Sound,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Settings {
    /// Имена устройств MME; `None` — устройство Windows по умолчанию.
    pub input: Option<String>,
    pub output: Option<String>,
    /// «Слышать себя»: второй выход (наушники), его громкость и громкость в эфире, %.
    pub monitor_on: bool,
    pub monitor: Option<String>,
    pub monitor_volume: f32,
    pub out_volume: f32,
    pub sound: Sound,
    pub pads: Vec<PadCfg>,
    pub pad_volume: f32,
    /// Пока играет звук саундборда, голос не слышно.
    pub pads_mute_mic: bool,
    /// Плейлисты саундборда и номер открытого.
    pub playlists: Vec<Playlist>,
    pub playlist: usize,
    pub presets: Vec<Preset>,
    pub vbcable_dont_remind: bool,
    /// Язык окна (ru, en, uk, de, es, fr, pl, pt, tr); `None` — как в Windows.
    pub lang: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            input: None,
            output: None,
            monitor_on: false,
            monitor: None,
            monitor_volume: 100.0,
            out_volume: 100.0,
            sound: Sound::default(),
            pads: Vec::new(),
            pad_volume: 100.0,
            pads_mute_mic: false,
            playlists: Vec::new(),
            playlist: 0,
            presets: Vec::new(),
            vbcable_dont_remind: false,
            lang: None,
        }
    }
}

pub fn folder() -> PathBuf {
    #[cfg(windows)]
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    #[cfg(not(windows))]
    let base = std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")).unwrap_or_else(|| PathBuf::from("."));
    base.join(if cfg!(windows) { "YTP Mic" } else { "ytp-mic" })
}

pub fn path() -> PathBuf {
    folder().join("settings.json")
}

impl Settings {
    /// Загружает сейв. Испорченный файл не удаляется: он переименовывается в settings.broken.json.
    pub fn load() -> (Self, Option<String>) {
        let p = path();
        let text = match std::fs::read_to_string(&p) {
            Ok(t) => t,
            Err(_) => return (Self::default(), None),
        };
        match serde_json::from_str::<Settings>(&text) {
            Ok(mut s) => {
                s.sound.fix();
                for preset in s.presets.iter_mut() {
                    preset.sound.fix();
                }
                s.pad_volume = s.pad_volume.clamp(0.0, 150.0);
                s.monitor_volume = s.monitor_volume.clamp(0.0, 150.0);
                s.out_volume = s.out_volume.clamp(0.0, 200.0);
                s.playlist = s.playlist.min(s.playlists.len().saturating_sub(1));
                (s, None)
            }
            Err(e) => {
                let _ = std::fs::rename(&p, p.with_file_name("settings.broken.json"));
                (Self::default(), Some(e.to_string()))
            }
        }
    }

    pub fn save(&self) -> Result<(), String> {
        let dir = folder();
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        let tmp = dir.join("settings.json.tmp");
        std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, path()).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_fix() {
        let mut s = Settings::default();
        s.sound.effects[3].strength = 250.0;
        // клавиши теперь любые (буквы, «Mouse 4», «VK 0xNN»), сбрасываются только непонятные имена
        s.sound.effects[4].key = Some("Непонятно".into());
        s.sound.effects[5].key = Some("Q".into());
        s.sound.effects[6].key = Some("VK 0xE2".into());
        // у реверса клавишу сняли — после загрузки она так и остаётся пустой
        s.sound.effects[0].key = None;
        s.presets.push(Preset { name: "Стрим".into(), sound: s.sound.clone() });
        let text = serde_json::to_string(&s).unwrap();
        let mut back: Settings = serde_json::from_str(&text).unwrap();
        back.sound.fix();
        assert_eq!(back.sound.effects[3].strength, 100.0);
        assert_eq!(back.sound.effects[4].key.as_deref(), Some("F5"));
        assert_eq!(back.sound.effects[5].key.as_deref(), Some("Q"));
        assert_eq!(back.sound.effects[6].key.as_deref(), Some("VK 0xE2"));
        assert_eq!(back.sound.effects[0].key, None);
        assert_eq!(back.presets[0].name, "Стрим");
        let partial: Settings = serde_json::from_str(r#"{"pad_volume": 80}"#).unwrap();
        assert_eq!(partial.sound.effects.len(), 12);
        assert_eq!(partial.pad_volume, 80.0);
    }
}
