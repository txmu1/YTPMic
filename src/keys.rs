//! Глобальные клавиши: работают и в других окнах, обычные действия клавиш не блокируются
//! (опрос GetAsyncKeyState, как в 1.8). На других системах клавиши не опрашиваются.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::audio::Cmd;

/// Имена клавиш (виртуальные коды Windows). Назначить можно любую клавишу: в окне нажимаешь кнопку
/// клавиши, потом нужную клавишу; незнакомые сохраняются как «VK 0xNN».
pub const KEYS: &[(&str, u16)] = &[
    ("F1", 0x70), ("F2", 0x71), ("F3", 0x72), ("F4", 0x73), ("F5", 0x74), ("F6", 0x75),
    ("F7", 0x76), ("F8", 0x77), ("F9", 0x78), ("F10", 0x79), ("F11", 0x7A), ("F12", 0x7B),
    ("F13", 0x7C), ("F14", 0x7D), ("F15", 0x7E), ("F16", 0x7F), ("F17", 0x80), ("F18", 0x81),
    ("F19", 0x82), ("F20", 0x83), ("F21", 0x84), ("F22", 0x85), ("F23", 0x86), ("F24", 0x87),
    ("Num 0", 0x60), ("Num 1", 0x61), ("Num 2", 0x62), ("Num 3", 0x63), ("Num 4", 0x64),
    ("Num 5", 0x65), ("Num 6", 0x66), ("Num 7", 0x67), ("Num 8", 0x68), ("Num 9", 0x69),
    ("Num *", 0x6A), ("Num +", 0x6B), ("Num -", 0x6D), ("Num .", 0x6E), ("Num /", 0x6F),
    ("Insert", 0x2D), ("Delete", 0x2E), ("Home", 0x24), ("End", 0x23), ("PgUp", 0x21), ("PgDn", 0x22),
    ("Pause", 0x13), ("Scroll Lock", 0x91), ("Caps Lock", 0x14), ("Num Lock", 0x90), ("Print Screen", 0x2C),
    ("Mouse 3", 0x04), ("Mouse 4", 0x05), ("Mouse 5", 0x06),
    ("Space", 0x20), ("Tab", 0x09), ("Enter", 0x0D), ("Up", 0x26), ("Down", 0x28), ("Left", 0x25), ("Right", 0x27),
    ("Left Shift", 0xA0), ("Right Shift", 0xA1), ("Left Ctrl", 0xA2), ("Right Ctrl", 0xA3), ("Left Alt", 0xA4), ("Right Alt", 0xA5),
    ("Left Win", 0x5B), ("Right Win", 0x5C), ("Menu", 0x5D),
    ("~", 0xC0), ("-", 0xBD), ("=", 0xBB), ("[", 0xDB), ("]", 0xDD), (";", 0xBA), ("'", 0xDE), ("\\", 0xDC), (",", 0xBC), (".", 0xBE), ("/", 0xBF),
    ("Play/Pause", 0xB3), ("Next Track", 0xB0), ("Prev Track", 0xB1), ("Media Stop", 0xB2),
    ("Mute", 0xAD), ("Volume Down", 0xAE), ("Volume Up", 0xAF),
];

/// Код клавиши по имени: из таблицы, буквы и цифры, либо «VK 0xNN».
pub fn vk(name: &str) -> Option<u16> {
    if let Some((_, v)) = KEYS.iter().find(|(n, _)| *n == name) {
        return Some(*v);
    }
    let mut chars = name.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        if c.is_ascii_uppercase() || c.is_ascii_digit() {
            return Some(c as u16);
        }
    }
    name.strip_prefix("VK 0x").and_then(|h| u16::from_str_radix(h, 16).ok()).filter(|v| *v > 0 && *v < 0xFF)
}

/// Имя клавиши по коду (обратное к `vk`).
pub fn name(code: u16) -> String {
    if let Some((n, _)) = KEYS.iter().find(|(_, v)| *v == code) {
        return n.to_string();
    }
    if (0x30..=0x39).contains(&code) || (0x41..=0x5A).contains(&code) {
        return (code as u8 as char).to_string();
    }
    format!("VK 0x{code:02X}")
}

/// Буква или цифра — такие клавиши срабатывают и при наборе текста в чате.
pub fn is_typing_key(name: &str) -> bool {
    vk(name).is_some_and(|v| (0x30..=0x39).contains(&v) || (0x41..=0x5A).contains(&v) || v == 0x20)
}

/// Захват клавиши для назначения: что нажали после начала ожидания.
pub enum Captured {
    Key(String),
    Cancel,
    Clear,
}

/// Ожидание нажатия: запоминает уже зажатые клавиши, чтобы не взять их.
pub struct Capture {
    held: Vec<u16>,
}

impl Capture {
    pub fn start() -> Self {
        Self { held: pressed_now() }
    }

    /// На Windows клавиши смотрим напрямую (любые, включая кнопки мыши 3–5); вне Windows — по событиям окна.
    pub fn poll(&mut self, from_window: Option<u16>) -> Option<Captured> {
        let now = pressed_now();
        let fresh: Vec<u16> = now.iter().copied().filter(|k| !self.held.contains(k)).collect();
        self.held = now;
        let key = fresh.into_iter().find(|k| !matches!(k, 0x01 | 0x02 | 0x10 | 0x11 | 0x12)).or(from_window)?;
        Some(match key {
            0x1B => Captured::Cancel,
            0x08 => Captured::Clear,
            k => Captured::Key(name(k)),
        })
    }
}

#[cfg(windows)]
fn pressed_now() -> Vec<u16> {
    (0x01u16..0xFF).filter(|&k| down(k)).collect()
}

#[cfg(not(windows))]
fn pressed_now() -> Vec<u16> {
    Vec::new()
}

/// Общее между окном, клавишами и звуком.
pub struct Shared {
    /// Включённые эффекты: бит n — эффект n (1–12).
    pub active: AtomicU32,
    /// Клавиши эффектов (виртуальные коды Windows), по номерам 1–12.
    pub bindings: Mutex<[Option<u16>; 12]>,
    /// Клавиши кнопок саундборда.
    pub pad_keys: Mutex<Vec<Option<u16>>>,
    /// «Переключать по нажатию».
    pub latch: AtomicBool,
    /// Идёт назначение клавиши — эффекты и звуки по клавишам не запускаем.
    pub binding: AtomicBool,
}

impl Shared {
    pub fn new() -> Self {
        Self {
            active: AtomicU32::new(0),
            bindings: Mutex::new([None; 12]),
            pad_keys: Mutex::new(Vec::new()),
            latch: AtomicBool::new(false),
            binding: AtomicBool::new(false),
        }
    }
}

#[cfg(windows)]
fn down(vk: u16) -> bool {
    unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(vk as i32) as u16 & 0x8000 != 0 }
}

#[cfg(not(windows))]
fn down(_vk: u16) -> bool {
    false
}

/// Один шаг опроса: биты звучащих эффектов (бит n — эффект n). Реверс (эффект 1) всегда разовый, на какой бы
/// клавише он ни стоял; остальные в режиме переключения включаются и выключаются нажатием.
fn step(bindings: &[Option<u16>; 12], down: impl Fn(u16) -> bool, latch: bool, blocked: bool, held: &mut u32, locked: &mut u32) -> u32 {
    let mut now = 0u32;
    for (i, b) in bindings.iter().enumerate() {
        if let Some(code) = b {
            if !blocked && down(*code) {
                now |= 1 << (i + 1);
            }
        }
    }
    let one_shot = 1u32 << 1;
    let active = if latch {
        *locked ^= (now & !*held) & !one_shot;
        *locked | (now & one_shot)
    } else {
        *locked = 0;
        now
    };
    *held = now;
    active
}

/// Опрос клавиш каждые 4 мс, пока идёт эфир.
pub struct Poller {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Poller {
    pub fn start(shared: Arc<Shared>, tx: Sender<Cmd>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let thread = std::thread::Builder::new()
            .name("клавиши".into())
            .spawn(move || {
                let mut held = 0u32;
                let mut locked = 0u32;
                let mut pad_held: Vec<bool> = Vec::new();
                while !flag.load(Ordering::Relaxed) {
                    let bindings = *shared.bindings.lock().unwrap();
                    // пока назначается клавиша, нажатия не запускают эффекты и звуки
                    let binding = shared.binding.load(Ordering::Relaxed);
                    let latch = shared.latch.load(Ordering::Relaxed);
                    let active = step(&bindings, down, latch, binding, &mut held, &mut locked);
                    shared.active.store(active, Ordering::Relaxed);
                    let pads = shared.pad_keys.lock().unwrap().clone();
                    pad_held.resize(pads.len(), false);
                    for (i, k) in pads.iter().enumerate() {
                        let d = k.map(down).unwrap_or(false);
                        if d && !pad_held[i] && !binding {
                            let _ = tx.send(Cmd::PlayPad(i));
                        }
                        pad_held[i] = d;
                    }
                    std::thread::sleep(Duration::from_millis(4));
                }
                shared.active.store(0, Ordering::Relaxed);
            })
            .expect("поток клавиш");
        Self { stop, thread: Some(thread) }
    }
}

impl Drop for Poller {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_codes_round_trip() {
        for code in 0x03u16..0xFF {
            assert_eq!(vk(&name(code)), Some(code), "{code:#x}");
        }
        assert_eq!(vk("Mouse 4"), Some(0x05));
        assert_eq!(vk("Q"), Some(0x51));
        assert_eq!(vk("q"), None);
        assert_eq!(vk("VK 0x00"), None);
        assert!(is_typing_key("Q") && is_typing_key("Space") && !is_typing_key("F3"));
    }

    /// Нажатые клавиши для шага опроса.
    fn press(keys: &[u16]) -> impl Fn(u16) -> bool + '_ {
        move |k| keys.contains(&k)
    }

    #[test]
    fn reverse_is_one_shot_on_any_key() {
        let (q, f1, f2, f3) = (vk("Q").unwrap(), vk("F1").unwrap(), vk("F2").unwrap(), vk("F3").unwrap());
        // реверс переназначен с F1 на Q, заикание — на F1
        let mut b = [None; 12];
        b[0] = Some(q);
        b[1] = Some(f1);
        b[2] = Some(f3);
        let (mut held, mut locked) = (0, 0);
        // удержание: Q включает реверс (бит 1), F1 — заикание (бит 2), F2 ни к чему не привязана
        assert_eq!(step(&b, press(&[q]), false, false, &mut held, &mut locked), 1 << 1);
        assert_eq!(step(&b, press(&[f1]), false, false, &mut held, &mut locked), 1 << 2);
        assert_eq!(step(&b, press(&[f2]), false, false, &mut held, &mut locked), 0);
        // переключение: реверс на Q не залипает, а заикание на F1 залипает — разовость у реверса, а не у F1
        let (mut held, mut locked) = (0, 0);
        assert_eq!(step(&b, press(&[q, f1]), true, false, &mut held, &mut locked), (1 << 1) | (1 << 2));
        assert_eq!(step(&b, press(&[]), true, false, &mut held, &mut locked), 1 << 2);
        assert_eq!(step(&b, press(&[f1]), true, false, &mut held, &mut locked), 0);
        assert_eq!(step(&b, press(&[f3]), true, false, &mut held, &mut locked), 1 << 3);
        assert_eq!(step(&b, press(&[]), true, false, &mut held, &mut locked), 1 << 3);
        // пока назначается клавиша, нажатия ничего не запускают
        let (mut held, mut locked) = (0, 0);
        assert_eq!(step(&b, press(&[q, f1]), false, true, &mut held, &mut locked), 0);
        // клавиша реверса снята: ни Q, ни F1 его не включают
        b[0] = None;
        let (mut held, mut locked) = (0, 0);
        assert_eq!(step(&b, press(&[q]), false, false, &mut held, &mut locked), 0);
        assert_eq!(step(&b, press(&[q, f1]), true, false, &mut held, &mut locked) & (1 << 1), 0);
    }
}
