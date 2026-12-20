//! Окно YTPMic: слева меню с логотипом, справа строки настроек, снизу статус и кнопка «Старт» (по образцу Даниила).

use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align, Align2, Color32, CornerRadius, Frame, Layout, Margin, Rect, RichText, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::audio::{self, Cmd, DEFAULT_ID, Device, Engine, Status};
use crate::dsp::{self, Clip, Params};
use crate::keys::{self, Poller, Shared};
use crate::lang::{self, fill, semitones, tr};
use crate::settings::{PadCfg, Playlist, Preset, Settings};
use crate::sounds::{self, SoundError};
use crate::logo3d::{LogoGl, Spin};
use crate::theme::*;

const VB_URL: &str = "https://vb-audio.com/Cable/";

/// Профили автора: название, адрес для подсказки, ссылка, цвет сервиса, тёмный значок на этом цвете.
const LINKS: [(&str, &str, &str, Color32, bool); 3] = [
    ("GitHub", "github.com/txmu1", "https://github.com/txmu1", Color32::from_rgb(0xf2, 0xf1, 0xef), true),
    ("Telegram", "t.me/TamuiSokolov", "https://t.me/TamuiSokolov", Color32::from_rgb(0x22, 0x9e, 0xd9), false),
    ("Discord", "discord.com/users/897960977553825852", "https://discord.com/users/897960977553825852", Color32::from_rgb(0x58, 0x65, 0xf2), false),
];

fn link_width(ui: &Ui, name: &str) -> f32 {
    let w = ui.painter().layout_no_wrap(name.to_string(), bold(14.5), TEXT).size().x;
    14.0 + 20.0 + 9.0 + w + 18.0
}

/// Кнопка-ссылка: значок и название сервиса; под мышью заливается цветом сервиса.
fn link_pill(ui: &mut Ui, icon: &egui::TextureHandle, link: &(&str, &str, &str, Color32, bool), width: f32) -> egui::Response {
    let (name, hint, _, brand, dark) = *link;
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 40.0), Sense::click());
    let hot = resp.hovered();
    let (fill, fg) = if hot { (brand, if dark { BG } else { Color32::WHITE }) } else { (FIELD, TEXT) };
    let p = ui.painter();
    p.rect(rect, CornerRadius::same(20), fill, Stroke::new(1.0, if hot { brand } else { LINE }), StrokeKind::Inside);
    let ir = Rect::from_min_size(pos2(rect.left() + 14.0, rect.center().y - 10.0), vec2(20.0, 20.0));
    p.image(icon.id(), ir, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), fg);
    let galley = p.layout_no_wrap(name.to_string(), bold(14.5), Color32::PLACEHOLDER);
    p.galley(pos2(ir.right() + 9.0, rect.center().y - galley.size().y / 2.0), galley, fg);
    if hot {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.on_hover_text(hint)
}
const NOTES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

/// Чему сейчас назначается клавиша.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum BindTarget {
    Effect(usize),
    Pad(usize),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Effects,
    Pads,
    Saves,
    Devices,
    About,
}

struct Toast {
    text: String,
    error: bool,
    until: Instant,
}

pub struct App {
    s: Settings,
    saved: Settings,
    save_due: Option<Instant>,
    tab: Tab,
    inputs: Vec<Device>,
    outputs: Vec<Device>,
    shared: Arc<Shared>,
    status: Arc<Status>,
    params: Arc<Mutex<Params>>,
    engine: Option<Engine>,
    poller: Option<Poller>,
    clips: Vec<Option<Clip>>,
    clip_errors: Vec<Option<SoundError>>,
    loader: Option<Receiver<(usize, Result<Clip, SoundError>)>>,
    toasts: Vec<Toast>,
    show_vb: bool,
    preset_name: String,
    confirm_delete: Option<usize>,
    demo: Option<u32>,
    started: Option<Instant>,
    shot: Option<(PathBuf, u32)>,
    /// Только для снимков: где «стоит» мышь (YTP_HOVER="x,y" в точках окна).
    hover_at: Option<egui::Pos2>,
    hover_frames: u32,
    /// Только для стенда: прокрутка колесом (точки) и щелчок по точке окна, по времени от запуска.
    #[cfg(feature = "image")]
    scroll_by: Option<f32>,
    #[cfg(feature = "image")]
    click_at: Option<(egui::Pos2, u8)>,
    #[cfg(feature = "image")]
    hook_t0: Instant,
    #[cfg(feature = "image")]
    drag_test: Option<(egui::Pos2, egui::Pos2, bool, u8)>,
    /// Стенд: какие звуки запустить, «p» — и поставить на паузу (YTP_PADS="2p,3,5").
    #[cfg(feature = "image")]
    pads_test: Option<String>,
    monitor_sent: Option<Option<u32>>,
    spin: Spin,
    last_frame: Instant,
    logo_tex: Option<egui::TextureHandle>,
    /// Значки GitHub, Telegram и Discord во вкладке «О программе» (загружаются при первом показе).
    link_icons: Option<[egui::TextureHandle; 3]>,
    /// Окно уже подогнано под размер экрана (проверяется один раз, когда известен монитор).
    fitted: bool,
    binding: Option<BindTarget>,
    /// Звук, который сейчас перетаскивают за ручку (номер в списке).
    pad_drag: Option<usize>,
    /// Раскрытые настройки эффектов (по номерам 0–11).
    open_fx: [bool; 12],
    /// Новое имя открытого плейлиста, пока его переименовывают; поле ещё не получило фокус.
    renaming: Option<String>,
    rename_focus: bool,
    /// Первый щелчок по «удалить плейлист» — переспросить.
    confirm_playlist_delete: bool,
    capture: Option<keys::Capture>,
    bind_frames: u32,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        install(&cc.egui_ctx);
        let (s, load_error) = Settings::load();
        lang::set(s.lang.as_deref().and_then(lang::Lang::from_code).unwrap_or_else(lang::Lang::system));
        let (inputs, outputs) = audio::devices();
        let mut app = Self {
            saved: s.clone(),
            s,
            save_due: None,
            tab: Tab::Effects,
            inputs,
            outputs,
            shared: Arc::new(Shared::new()),
            status: Arc::new(Status::new()),
            params: Arc::new(Mutex::new(Params::default())),
            engine: None,
            poller: None,
            clips: Vec::new(),
            clip_errors: Vec::new(),
            loader: None,
            toasts: Vec::new(),
            show_vb: false,
            preset_name: String::new(),
            confirm_delete: None,
            demo: None,
            started: None,
            shot: None,
            hover_at: None,
            hover_frames: 0,
            #[cfg(feature = "image")]
            scroll_by: None,
            #[cfg(feature = "image")]
            click_at: None,
            #[cfg(feature = "image")]
            hook_t0: Instant::now(),
            #[cfg(feature = "image")]
            drag_test: None,
            #[cfg(feature = "image")]
            pads_test: std::env::var("YTP_PADS").ok(),
            monitor_sent: None,
            spin: Spin::new(),
            last_frame: Instant::now(),
            logo_tex: Some(cc.egui_ctx.load_texture("ytp-logo", logo_image(), egui::TextureOptions::LINEAR)),
            fitted: false,
            link_icons: None,
            binding: None,
            pad_drag: None,
            open_fx: [false; 12],
            renaming: None,
            rename_focus: false,
            confirm_playlist_delete: false,
            capture: None,
            bind_frames: 0,
        };
        if let Some(e) = load_error {
            app.toast(fill(tr().settings_broken, &[&e]), true);
        }
        app.show_vb = !app.s.vbcable_dont_remind && !app.has_cable();
        app.ensure_playlists();
        app.load_saved_pads();
        app.test_hooks();
        app
    }

    /// Для проверки окна без Windows: YTP_TAB, YTP_ACTIVE (маска клавиш), YTP_BIND (эффект, которому
    /// ждём клавишу), YTP_SHOT (файл снимка).
    fn test_hooks(&mut self) {
        // YTP_EXPAND="2,6,11" — раскрыть настройки этих эффектов
        for i in std::env::var("YTP_EXPAND").unwrap_or_default().split(',').filter_map(|v| v.trim().parse::<usize>().ok()) {
            if i < 12 {
                self.open_fx[i] = true;
            }
        }
        #[cfg(feature = "image")]
        {
            self.scroll_by = std::env::var("YTP_SCROLL").ok().and_then(|v| v.trim().parse::<f32>().ok());
            if let Ok(v) = std::env::var("YTP_DRAG") {
                let n: Vec<f32> = v.split(',').filter_map(|a| a.trim().parse::<f32>().ok()).collect();
                if n.len() >= 4 {
                    self.drag_test = Some((pos2(n[0], n[1]), pos2(n[2], n[3]), v.ends_with("hold"), 0));
                }
            }
            if let Some((x, y)) = std::env::var("YTP_CLICK").ok().and_then(|v| v.split_once(',').map(|(a, b)| (a.trim().parse::<f32>(), b.trim().parse::<f32>()))) {
                if let (Ok(x), Ok(y)) = (x, y) {
                    self.click_at = Some((pos2(x, y), 0));
                }
            }
        }
        if let Some((x, y)) = std::env::var("YTP_HOVER").ok().and_then(|v| v.split_once(',').map(|(a, b)| (a.trim().parse::<f32>(), b.trim().parse::<f32>()))) {
            if let (Ok(x), Ok(y)) = (x, y) {
                self.hover_at = Some(pos2(x, y));
            }
        }
        if let Some(i) = std::env::var("YTP_BIND").ok().and_then(|v| v.parse::<usize>().ok()) {
            self.begin_bind(BindTarget::Effect(i));
        }
        if let Ok(t) = std::env::var("YTP_TAB") {
            self.tab = match t.as_str() {
                "pads" => Tab::Pads,
                "saves" => Tab::Saves,
                "devices" => Tab::Devices,
                "about" => Tab::About,
                _ => Tab::Effects,
            };
        }
        if let Some(mask) = std::env::var("YTP_ACTIVE").ok().and_then(|m| m.parse::<u32>().ok()) {
            self.demo = Some(mask);
            self.start();
        }
        if let Ok(p) = std::env::var("YTP_SHOT") {
            self.shot = Some((PathBuf::from(p), 0));
        }
    }

    /// Только для стенда: когда звуки загрузились и эфир идёт — запустить и поставить на паузу звуки из YTP_PADS.
    #[cfg(feature = "image")]
    fn test_pads(&mut self) {
        let loaded = !self.clips.is_empty() && self.clips.iter().all(|c| c.is_some());
        if self.pads_test.is_none() || !loaded || !self.live() {
            return;
        }
        for item in self.pads_test.take().unwrap_or_default().split(',') {
            if let Ok(i) = item.trim().trim_end_matches('p').parse::<usize>() {
                self.play_pad(i);
                if item.trim().ends_with('p') {
                    self.pause_pad(i);
                }
            }
        }
    }

    /// Только для стенда: через 0,2 с — колесо мыши на `scroll_by` точек вниз, через 0,9 с — нажатие в `click_at`,
    /// через 1,0 с — отпускание (снимок делается на 1,5 с).
    #[cfg(feature = "image")]
    fn test_input(&mut self, raw_input: &mut egui::RawInput) {
        let t = self.hook_t0.elapsed().as_secs_f32();
        if t > 0.2 {
            if let Some(dy) = self.scroll_by.take() {
                raw_input.events.push(egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: vec2(0.0, -dy),
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Wheel,
                    modifiers: Default::default(),
                });
            }
        }
        // перетаскивание: 0,9 с — нажать, до 1,15 с — тянуть, 1,2 с — отпустить (с «hold» — держать до снимка)
        if let Some((a, b, hold, stage)) = self.drag_test.as_mut() {
            let primary = egui::PointerButton::Primary;
            if *stage == 0 && t > 0.9 {
                *stage = 1;
                raw_input.events.push(egui::Event::PointerMoved(*a));
                raw_input.events.push(egui::Event::PointerButton { pos: *a, button: primary, pressed: true, modifiers: Default::default() });
            } else if *stage == 1 {
                let k = ((t - 0.9) / 0.25).clamp(0.0, 1.0);
                raw_input.events.push(egui::Event::PointerMoved(*a + (*b - *a) * k));
                if k >= 1.0 {
                    *stage = 2;
                }
            } else if *stage == 2 && t > 1.2 && !*hold {
                *stage = 3;
                raw_input.events.push(egui::Event::PointerButton { pos: *b, button: primary, pressed: false, modifiers: Default::default() });
            }
        }
        if let Some((p, stage)) = self.click_at.as_mut() {
            let (p, primary) = (*p, egui::PointerButton::Primary);
            if *stage == 0 && t > 0.9 {
                *stage = 1;
                raw_input.events.push(egui::Event::PointerMoved(p));
                raw_input.events.push(egui::Event::PointerButton { pos: p, button: primary, pressed: true, modifiers: Default::default() });
            } else if *stage == 1 && t > 1.0 {
                *stage = 2;
                raw_input.events.push(egui::Event::PointerButton { pos: p, button: primary, pressed: false, modifiers: Default::default() });
            }
        }
    }

    fn has_cable(&self) -> bool {
        self.outputs.iter().any(|d| d.name.to_lowercase().contains("cable input"))
    }

    fn toast(&mut self, text: impl Into<String>, error: bool) {
        self.toasts.push(Toast { text: text.into(), error, until: Instant::now() + Duration::from_secs(if error { 7 } else { 3 }) });
    }

    fn live(&self) -> bool {
        self.engine.is_some()
    }

    fn load_saved_pads(&mut self) {
        let n = self.s.pads.len();
        self.clips = vec![None; n];
        self.clip_errors = vec![None; n];
        if n == 0 {
            return;
        }
        let paths: Vec<String> = self.s.pads.iter().map(|p| p.path.clone()).collect();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for (i, p) in paths.iter().enumerate() {
                let _ = tx.send((i, sounds::load(Path::new(p))));
            }
        });
        self.loader = Some(rx);
    }

    fn poll_loader(&mut self) {
        let Some(rx) = &self.loader else { return };
        let mut changed = false;
        while let Ok((i, r)) = rx.try_recv() {
            if i < self.clips.len() {
                match r {
                    Ok(c) => self.clips[i] = Some(c),
                    Err(e) => self.clip_errors[i] = Some(e),
                }
                changed = true;
            }
        }
        if changed {
            self.send_pads();
        }
    }

    fn engine_pads(&self) -> Vec<Option<(Clip, f32)>> {
        self.s.pads.iter().zip(&self.clips).map(|(p, c)| c.clone().map(|c| (c, p.volume / 100.0))).collect()
    }

    fn send_pads(&self) {
        if let Some(e) = &self.engine {
            let _ = e.tx.send(Cmd::SetPads(self.engine_pads()));
        }
    }

    fn add_pads(&mut self, paths: Vec<PathBuf>) {
        let mut added = 0;
        for path in paths {
            if !sounds::supported(&path) {
                self.toast(fill(tr().need_format, &[&file_name(&path)]), true);
                continue;
            }
            match sounds::load(&path) {
                Ok(clip) => {
                    let name: String = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default().chars().take(28).collect();
                    self.s.pads.push(PadCfg { name, path: path.to_string_lossy().to_string(), key: None, volume: 100.0 });
                    self.clips.push(Some(clip));
                    self.clip_errors.push(None);
                    added += 1;
                }
                Err(e) => self.toast(format!("{}: {}", file_name(&path), e.text()), true),
            }
        }
        if added > 0 {
            self.toast(fill(tr().added_sounds, &[&added.to_string()]), false);
            self.send_pads();
        }
    }

    fn remove_pad(&mut self, i: usize) {
        self.s.pads.remove(i);
        self.clips.remove(i);
        self.clip_errors.remove(i);
        if let Some(e) = &self.engine {
            let _ = e.tx.send(Cmd::StopPads);
        }
        self.send_pads();
    }

    /// Переставить звук: настройки, загруженные звуки и играющий звук в смесителе — вместе.
    /// Пока звуки ещё загружаются, порядок не меняем (загрузка раскладывает их по номерам).
    /// Плейлисты: звуки открытого лежат в `s.pads`, у его записи в `s.playlists` список пустой.
    fn ensure_playlists(&mut self) {
        if self.s.playlists.is_empty() {
            self.s.playlists.push(Playlist { name: tr().playlist_default.to_string(), pads: Vec::new() });
            self.s.playlist = 0;
        }
    }

    /// Открыть другой плейлист: играющие звуки останавливаются, звуки нового загружаются.
    fn switch_playlist(&mut self, to: usize) {
        if to == self.s.playlist || to >= self.s.playlists.len() {
            return;
        }
        if let Some(e) = &self.engine {
            let _ = e.tx.send(Cmd::StopPads);
        }
        let from = self.s.playlist;
        std::mem::swap(&mut self.s.pads, &mut self.s.playlists[from].pads);
        std::mem::swap(&mut self.s.pads, &mut self.s.playlists[to].pads);
        self.s.playlist = to;
        self.pad_drag = None;
        self.renaming = None;
        self.confirm_playlist_delete = false;
        self.load_saved_pads();
        self.send_pads();
    }

    fn add_playlist(&mut self) {
        let name = fill(tr().playlist_n, &[&(self.s.playlists.len() + 1).to_string()]);
        self.s.playlists.push(Playlist { name, pads: Vec::new() });
        self.switch_playlist(self.s.playlists.len() - 1);
    }

    /// Удалить открытый плейлист вместе с его звуками (последний не удаляется).
    fn delete_playlist(&mut self) {
        let cur = self.s.playlist;
        if self.s.playlists.len() < 2 {
            return;
        }
        self.switch_playlist(if cur > 0 { cur - 1 } else { 1 });
        self.s.playlists.remove(cur);
        if self.s.playlist > cur {
            self.s.playlist -= 1;
        }
    }

    fn move_pad(&mut self, from: usize, to: usize) {
        let n = self.s.pads.len();
        let loading = self.clips.iter().zip(&self.clip_errors).any(|(c, e)| c.is_none() && e.is_none());
        if from >= n || to >= n || from == to || loading {
            return;
        }
        let p = self.s.pads.remove(from);
        self.s.pads.insert(to, p);
        let c = self.clips.remove(from);
        self.clips.insert(to, c);
        let e = self.clip_errors.remove(from);
        self.clip_errors.insert(to, e);
        if let Some(e) = &self.engine {
            let _ = e.tx.send(Cmd::MovePad(from, to));
        }
    }

    /// Пауза играющего звука; на паузе — продолжить с того же места.
    fn pause_pad(&mut self, i: usize) {
        if let Some(e) = &self.engine {
            let _ = e.tx.send(Cmd::PausePad(i));
        }
    }

    fn play_pad(&mut self, i: usize) {
        if !self.live() {
            self.toast(tr().play_need_live, false);
            return;
        }
        if self.clips.get(i).is_some_and(|c| c.is_none()) {
            self.toast(self.clip_errors[i].map(|e| e.text()).unwrap_or(tr().still_loading), true);
            return;
        }
        if let Some(e) = &self.engine {
            let _ = e.tx.send(Cmd::PlayPad(i));
        }
    }

    fn current_params(&self) -> Params {
        let snd = &self.s.sound;
        let mut gains = [1.0; 12];
        for (g, e) in gains.iter_mut().zip(&snd.effects) {
            *g = e.strength / 100.0;
        }
        Params {
            ms: snd.fragment_ms,
            root: snd.root,
            mode: snd.mode,
            power: snd.correction,
            gains,
            boost: snd.f3_boost,
            chaos_random: true,
            chaos_tempo: snd.chaos_tempo / 100.0,
            chaos_madness: snd.chaos_madness / 100.0,
            auto_key: snd.auto_key,
            voice_gain: 1.0,
            mute_on_pads: self.s.pads_mute_mic,
            pad_volume: self.s.pad_volume / 100.0,
            pitch: snd.pitch,
            drive: snd.f3_drive,
            out_gain: self.s.out_volume / 100.0,
            mon_gain: self.s.monitor_volume / 100.0,
        }
    }

    /// Номер устройства для «Слышать себя» или `None`, если выключено или устройства нет.
    fn monitor_id(&self) -> Option<u32> {
        if !self.s.monitor_on {
            return None;
        }
        Self::device_id(&self.outputs, &self.s.monitor)
    }

    /// Включение, выключение и смена наушников прослушивания прямо в эфире.
    fn sync_monitor(&mut self) {
        let want = self.monitor_id();
        if let Some(e) = &self.engine {
            if self.monitor_sent != Some(want) {
                let _ = e.tx.send(Cmd::SetMonitor(want));
                self.monitor_sent = Some(want);
            }
        }
    }

    fn sync_shared(&mut self) {
        *self.params.lock().unwrap() = self.current_params();
        let mut b = [None; 12];
        for (slot, e) in b.iter_mut().zip(&self.s.sound.effects) {
            *slot = e.key.as_deref().and_then(keys::vk);
        }
        *self.shared.bindings.lock().unwrap() = b;
        *self.shared.pad_keys.lock().unwrap() = self.s.pads.iter().map(|p| p.key.as_deref().and_then(keys::vk)).collect();
        self.shared.latch.store(self.s.sound.latch, Ordering::Relaxed);
        if let Some(mask) = self.demo {
            // Тестовый режим: клавиши «нажимаются» через полсекунды, когда в истории уже есть голос.
            let ready = self.started.is_some_and(|t| t.elapsed() > Duration::from_millis(500));
            self.shared.active.store(if ready { mask } else { 0 }, Ordering::Relaxed);
        }
    }

    fn device_id(list: &[Device], name: &Option<String>) -> Option<u32> {
        match name {
            None => Some(DEFAULT_ID),
            Some(n) => list.iter().find(|d| &d.name == n).map(|d| d.id),
        }
    }

    fn start(&mut self) {
        let Some(input) = Self::device_id(&self.inputs, &self.s.input) else {
            self.toast(tr().mic_not_found, true);
            self.tab = Tab::Devices;
            return;
        };
        let Some(output) = Self::device_id(&self.outputs, &self.s.output) else {
            // открытое окно про VB-CABLE уже говорит, что кабеля нет: то же самое про сохранённый CABLE Input
            // не повторяем; любой другой пропавший выход и прочие ошибки показываются как обычно
            let cable_out = self.s.output.as_deref().is_some_and(|n| n.to_lowercase().contains("cable input"));
            if !(self.show_vb && cable_out) {
                self.toast(tr().out_not_found, true);
            }
            self.tab = Tab::Devices;
            return;
        };
        self.sync_shared();
        let monitor = self.monitor_id();
        if self.s.monitor_on && monitor.is_none() {
            self.toast(tr().mon_not_found, true);
        }
        match Engine::start(input, output, monitor, self.shared.clone(), self.params.clone(), self.status.clone(), self.engine_pads()) {
            Ok(engine) => {
                if self.demo.is_none() {
                    self.poller = Some(Poller::start(self.shared.clone(), engine.tx.clone()));
                }
                self.engine = Some(engine);
                self.started = Some(Instant::now());
                self.monitor_sent = Some(monitor);
            }
            Err(e) => self.toast(e.text(), true),
        }
    }

    fn stop(&mut self) {
        self.poller = None;
        self.engine = None;
        self.monitor_sent = None;
        self.shared.active.store(0, Ordering::Relaxed);
    }

    fn autosave(&mut self) {
        if self.s != self.saved {
            if self.save_due.is_none() {
                self.save_due = Some(Instant::now() + Duration::from_millis(700));
            }
        }
        if self.save_due.is_some_and(|t| Instant::now() >= t) {
            self.save_due = None;
            match self.s.save() {
                Ok(()) => self.saved = self.s.clone(),
                Err(e) => self.toast(fill(tr().save_failed, &[&e]), true),
            }
        }
    }

    /// Сколько раз клавиша назначена (эффекты + саундборд) — для подсветки повторов.
    fn begin_bind(&mut self, target: BindTarget) {
        if self.binding == Some(target) {
            self.binding = None;
            self.capture = None;
        } else {
            self.binding = Some(target);
            self.capture = Some(keys::Capture::start());
            self.bind_frames = 0;
        }
    }

    /// Ждём нажатия для назначения: любая клавиша назначается, Esc — отмена, Backspace — убрать,
    /// щелчок мышью мимо — отмена.
    fn poll_binding(&mut self, ctx: &egui::Context) {
        let Some(target) = self.binding else {
            self.shared.binding.store(false, Ordering::Relaxed);
            return;
        };
        self.shared.binding.store(true, Ordering::Relaxed);
        self.bind_frames += 1;
        let from_window = window_key(ctx);
        let result = self.capture.as_mut().and_then(|c| c.poll(from_window));
        let clicked_away = self.bind_frames > 2 && ctx.input(|i| i.pointer.primary_pressed());
        let result = result.or(if clicked_away { Some(keys::Captured::Cancel) } else { None });
        if let Some(r) = result {
            let new_key = match r {
                keys::Captured::Key(k) => Some(Some(k)),
                keys::Captured::Clear => Some(None),
                keys::Captured::Cancel => None,
            };
            if let Some(k) = new_key {
                let slot = match target {
                    BindTarget::Effect(i) => self.s.sound.effects.get_mut(i).map(|e| &mut e.key),
                    BindTarget::Pad(i) => self.s.pads.get_mut(i).map(|p| &mut p.key),
                };
                if let Some(slot) = slot {
                    *slot = k.clone();
                }
                if self.key_uses(&k) > 1 {
                    self.toast(tr().key_taken, true);
                } else if k.as_deref().is_some_and(keys::is_typing_key) {
                    self.toast(tr().key_typing_warn, false);
                }
            }
            self.binding = None;
            self.capture = None;
            self.shared.binding.store(false, Ordering::Relaxed);
        }
        ctx.request_repaint();
    }

    fn key_uses(&self, key: &Option<String>) -> usize {
        let Some(k) = key else { return 0 };
        self.s.sound.effects.iter().filter(|e| e.key.as_ref() == Some(k)).count() + self.s.pads.iter().filter(|p| p.key.as_ref() == Some(k)).count()
    }
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}

// ---------- элементы оформления (по образцу: строки настроек, справа — управление) ----------

/// Заголовок раздела мелкими заглавными, с линией.
fn section(ui: &mut Ui, text: &str) {
    ui.add_space(18.0);
    ui.label(RichText::new(text).font(bold(12.5)).color(MUTED));
    let r = ui.available_rect_before_wrap();
    ui.painter().line_segment([pos2(r.left(), r.top() + 1.0), pos2(r.right(), r.top() + 1.0)], Stroke::new(1.0, LINE));
    // от линии раздела до первой строки — столько же, сколько между строками
    ui.add_space(1.0 + ui.spacing().item_spacing.y / 2.0);
}

/// «ФРАГМЕНТ» → «Фрагмент», «АВТОТЮН · F7» → «Автотюн · F7»; сокращения, клавиши и слова, уже
/// написанные строчными (немецкие существительные: «Neues Preset»), не трогаем.
fn sentence(s: &str) -> String {
    let keep = |w: &str| w.chars().any(|c| c.is_ascii_digit() || c.is_lowercase()) || ["VB-CABLE", "MME", "YTP", "CABLE", "OBS"].contains(&w);
    let words: Vec<String> = s.split(' ').map(|w| if keep(w) { w.to_string() } else { lang::lower(w) }).collect();
    let mut out = words.join(" ");
    if let Some(first) = out.chars().next() {
        out.replace_range(..first.len_utf8(), &lang::upper(first));
    }
    out
}

/// Наибольшая ширина рабочей колонки (панель со строками и нижняя полоса).
const CONTENT_MAX: f32 = 900.0;

/// Зазор вокруг карточки с содержимым: от меню, от верха, справа и от нижней полосы.
const CARD_GAP: f32 = 12.0;

/// Колонка не шире CONTENT_MAX по центру промежутка `left..right`.
fn content_span(left: f32, right: f32) -> (f32, f32) {
    let w = (right - left).min(CONTENT_MAX);
    let c = (left + right) / 2.0;
    (c - w / 2.0, c + w / 2.0)
}

/// Строка настройки: слева название и описание, справа управление, снизу тонкая линия.
fn row(ui: &mut Ui, title_text: &str, desc: &str, on: bool, right_w: f32, controls: impl FnOnce(&mut Ui)) {
    row_with(ui, title_text, desc, on, right_w, 0.0, |_| {}, controls);
}

/// То же, с дополнительным содержимым высотой `extra_h` под описанием (например, части YTP Chaos).
/// Высота строки считается заранее, обе колонки стоят по центру по вертикали, строка подсвечивается под мышью.
#[allow(clippy::too_many_arguments)]
fn row_with(ui: &mut Ui, title_text: &str, desc: &str, on: bool, right_w: f32, extra_h: f32, extra: impl FnOnce(&mut Ui), controls: impl FnOnce(&mut Ui)) {
    row_impl(ui, title_text, desc, false, on, right_w, extra_h, Sense::hover(), extra, controls);
}

/// Строка, у которой описание — одна строка с многоточием и полным текстом по наведению (путь к файлу).
fn row_line(ui: &mut Ui, title_text: &str, desc: &str, right_w: f32, controls: impl FnOnce(&mut Ui)) {
    row_impl(ui, title_text, desc, true, false, right_w, 0.0, Sense::hover(), |_| {}, controls);
}

/// Общая часть строк. Заголовок всегда в одну строку: длинное название (звук, сейв) обрезается многоточием,
/// полный текст — во всплывающей подсказке.
#[allow(clippy::too_many_arguments)]
fn row_impl(ui: &mut Ui, title_text: &str, desc: &str, desc_line: bool, on: bool, right_w: f32, extra_h: f32, sense: Sense, extra: impl FnOnce(&mut Ui), controls: impl FnOnce(&mut Ui)) -> egui::Response {
    let w = ui.available_width();
    let left_w = (w - right_w - 28.0).max(180.0);
    let desc_h = if desc.is_empty() {
        0.0
    } else if desc_line {
        ui.painter().layout_no_wrap(desc.to_string(), body(13.0), MUTED).size().y + 3.0
    } else {
        ui.painter().layout(desc.to_string(), body(13.0), MUTED, left_w).size().y + 3.0
    };
    let content_h = 21.0 + desc_h + extra_h;
    let h = (content_h + 18.0).max(54.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), sense);
    let p = ui.painter().clone();
    if resp.hovered() {
        p.rect_filled(rect.expand2(vec2(10.0, -2.0)), CornerRadius::same(8), ROW_HI);
    }
    if on {
        p.rect_filled(Rect::from_min_max(pos2(rect.left() - 10.0, rect.top() + 10.0), pos2(rect.left() - 7.0, rect.bottom() - 10.0)), CornerRadius::same(2), ACCENT);
    }
    let left_rect = Rect::from_min_size(pos2(rect.left(), rect.center().y - content_h / 2.0), vec2(left_w, content_h));
    let mut left = ui.new_child(egui::UiBuilder::new().max_rect(left_rect).layout(Layout::top_down(Align::Min)));
    left.spacing_mut().item_spacing.y = 3.0;
    left.add(egui::Label::new(RichText::new(title_text).font(bold(15.5)).color(if on { ACCENT_LIGHT } else { TEXT })).truncate());
    if !desc.is_empty() {
        let label = egui::Label::new(RichText::new(desc).font(body(13.0)).color(MUTED));
        left.add(if desc_line { label.truncate() } else { label.wrap() });
    }
    extra(&mut left);
    let right_rect = Rect::from_min_max(pos2(rect.right() - right_w, rect.top()), rect.max);
    let mut right = ui.new_child(egui::UiBuilder::new().max_rect(right_rect).layout(Layout::right_to_left(Align::Center)));
    controls(&mut right);
    // линия — посередине промежутка до следующей строки (egui добавляет его после каждой строки):
    // над текстом и под ним поровну
    let y = rect.bottom() + ui.spacing().item_spacing.y / 2.0;
    p.line_segment([pos2(rect.left(), y), pos2(rect.right(), y)], Stroke::new(1.0, LINE));
    resp
}

/// Пояснение под заголовком раздела: отступ от линии такой же, как у строк настроек.
fn subtitle(ui: &mut Ui, text: &str) {
    ui.add_space(6.0);
    muted(ui, text);
    ui.add_space(4.0);
}

/// Оранжевая подсказка под заголовком раздела — с теми же отступами, что у пояснения.
fn notice(ui: &mut Ui, text: &str) {
    ui.add_space(6.0);
    ui.add(egui::Label::new(RichText::new(text).font(body(13.5)).color(ACCENT_LIGHT)).wrap());
    ui.add_space(4.0);
}

/// Пустое место размером с кнопку настроек — чтобы клавиши и ползунки всех строк стояли ровно.
fn settings_slot(ui: &mut Ui) {
    ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
}

/// Кнопка «настройки эффекта»: стрелка вниз, раскрыто — вверх.
fn expand_button(ui: &mut Ui, open: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
    let p = ui.painter();
    if resp.hovered() || open {
        p.rect_filled(rect, CornerRadius::same(7), if resp.hovered() { HOVER } else { FIELD });
    }
    let c = rect.center();
    let color = if open { ACCENT_LIGHT } else if resp.hovered() { TEXT } else { MUTED };
    let d = if open { -1.0 } else { 1.0 };
    p.line_segment([pos2(c.x - 5.0, c.y - 2.5 * d), pos2(c.x, c.y + 2.5 * d)], Stroke::new(2.0, color));
    p.line_segment([pos2(c.x, c.y + 2.5 * d), pos2(c.x + 5.0, c.y - 2.5 * d)], Stroke::new(2.0, color));
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

/// Плейлист: название и число звуков; открытый — залит акцентом.
fn playlist_chip(ui: &mut Ui, name: &str, count: usize, on: bool) -> egui::Response {
    let p = ui.painter().clone();
    let name_g = p.layout_no_wrap(name.to_string(), bold(13.5), Color32::PLACEHOLDER);
    let count_g = p.layout_no_wrap(count.to_string(), bold(12.0), Color32::PLACEHOLDER);
    let size = vec2(14.0 + name_g.size().x + 8.0 + count_g.size().x + 14.0, 32.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let fill = if on { ACCENT } else if resp.hovered() { HOVER } else { FIELD };
    p.rect_filled(rect, CornerRadius::same(8), fill);
    let y = rect.center().y;
    p.galley(pos2(rect.left() + 14.0, y - name_g.size().y / 2.0), name_g.clone(), if on { ON_ACCENT } else { TEXT });
    p.galley(pos2(rect.left() + 14.0 + name_g.size().x + 8.0, y - count_g.size().y / 2.0), count_g, if on { ON_ACCENT } else { MUTED });
    resp
}

/// Кнопка без заливки с текстом («+ ПЛЕЙЛИСТ»).
fn ghost_button(ui: &mut Ui, text: &str) -> egui::Response {
    let p = ui.painter().clone();
    let g = p.layout_no_wrap(text.to_string(), bold(13.0), Color32::PLACEHOLDER);
    let (rect, resp) = ui.allocate_exact_size(g.size() + vec2(24.0, 32.0 - g.size().y), Sense::click());
    p.rect_stroke(rect, CornerRadius::same(8), Stroke::new(1.0, if resp.hovered() { ACCENT_LIGHT } else { LINE }), StrokeKind::Inside);
    p.galley(rect.center() - g.size() / 2.0, g, if resp.hovered() { TEXT } else { MUTED });
    resp
}

/// Карандаш «переименовать».
fn edit_button(ui: &mut Ui) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(rect, CornerRadius::same(7), HOVER);
    }
    let c = rect.center();
    let color = if resp.hovered() { TEXT } else { MUTED };
    let s = Stroke::new(2.0, color);
    p.line_segment([pos2(c.x - 5.0, c.y + 5.0), pos2(c.x + 4.0, c.y - 4.0)], s);
    p.line_segment([pos2(c.x - 5.0, c.y + 5.0), pos2(c.x - 6.0, c.y + 6.5)], s);
    p.line_segment([pos2(c.x + 2.5, c.y - 5.5), pos2(c.x + 5.5, c.y - 2.5)], s);
    resp
}

/// «Держать / Переключать» на всю ширину меню: половины одинаковые, длинные слова мельче.
fn segmented_fill(ui: &mut Ui, value: &mut bool, labels: [&str; 2], width: f32) -> egui::Response {
    let p = ui.painter().clone();
    let half = (width - 8.0) / 2.0;
    let mut size = 12.5;
    while size > 9.5 && labels.iter().any(|l| p.layout_no_wrap(l.to_string(), bold(size), TEXT).size().x > half - 12.0) {
        size -= 0.5;
    }
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 34.0), Sense::hover());
    p.rect_filled(rect, CornerRadius::same(8), FIELD);
    for (i, label) in labels.iter().enumerate() {
        let r = Rect::from_min_size(pos2(rect.left() + 3.0 + i as f32 * (half + 2.0), rect.top() + 3.0), vec2(half, 28.0));
        let b = ui.interact(r, resp.id.with(i), Sense::click());
        let on = *value == (i == 1);
        if on {
            p.rect_filled(r, CornerRadius::same(6), ACCENT);
        } else if b.hovered() {
            p.rect_filled(r, CornerRadius::same(6), HOVER);
        }
        p.text(r.center(), Align2::CENTER_CENTER, *label, bold(size), if on { ON_ACCENT } else if b.hovered() { TEXT } else { MUTED });
        if b.clicked() {
            *value = i == 1;
        }
    }
    resp
}

/// Узкое меню: одна кнопка «держать ↔ переключать» (клавиша или переключатель на значке).
fn keys_mode_small(ui: &mut Ui, latch: &mut bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(44.0, 30.0), Sense::click());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(8), if resp.hovered() { HOVER } else { PANEL });
    let c = rect.center();
    if *latch {
        // переключатель
        let pill = Rect::from_center_size(c, vec2(24.0, 13.0));
        p.rect_filled(pill, CornerRadius::same(7), ACCENT);
        p.circle_filled(pos2(pill.right() - 6.5, c.y), 4.5, ON_ACCENT);
    } else {
        // клавиша, которую держат
        let key = Rect::from_center_size(pos2(c.x, c.y + 4.0), vec2(18.0, 10.0));
        let st = Stroke::new(1.8, ACCENT_LIGHT);
        p.rect_stroke(key, CornerRadius::same(3), st, StrokeKind::Inside);
        p.line_segment([pos2(c.x, c.y - 10.0), pos2(c.x, c.y - 3.0)], st);
        p.line_segment([pos2(c.x - 3.5, c.y - 6.5), pos2(c.x, c.y - 3.0)], st);
        p.line_segment([pos2(c.x + 3.5, c.y - 6.5), pos2(c.x, c.y - 3.0)], st);
    }
    if resp.clicked() {
        *latch = !*latch;
    }
    resp
}

fn muted(ui: &mut Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).font(body(13.0)).color(MUTED)).wrap());
}

fn chip(ui: &mut Ui, text: &str, on: bool) {
    let galley = ui.painter().layout_no_wrap(text.to_string(), bold(11.5), if on { ON_ACCENT } else { MUTED });
    let size = galley.size() + vec2(16.0, 8.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(6), if on { ACCENT } else { FIELD });
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, TEXT);
}

fn primary(ui: &mut Ui, text: &str, min: egui::Vec2) -> egui::Response {
    ui.add(egui::Button::new(RichText::new(text).font(bold(14.5)).color(ON_ACCENT)).fill(ACCENT).corner_radius(8).min_size(min))
}

fn secondary(ui: &mut Ui, text: &str) -> egui::Response {
    ui.add(egui::Button::new(RichText::new(text).font(bold(14.0)).color(TEXT)).fill(FIELD).corner_radius(8).min_size(vec2(0.0, 32.0)))
}

/// Ползунок: тёмная дорожка, коричневое заполнение, светлая ручка.
fn slider(ui: &mut Ui, value: &mut f32, range: RangeInclusive<f32>, step: f32, width: f32) -> egui::Response {
    let (rect, mut resp) = ui.allocate_exact_size(vec2(width.max(60.0), 24.0), Sense::click_and_drag());
    let (lo, hi) = (*range.start(), *range.end());
    let rail = Rect::from_min_max(pos2(rect.left() + 8.0, rect.center().y - 2.5), pos2(rect.right() - 8.0, rect.center().y + 2.5));
    if let Some(p) = resp.interact_pointer_pos() {
        if resp.dragged() || resp.clicked() {
            let t = ((p.x - rail.left()) / rail.width()).clamp(0.0, 1.0);
            let mut v = lo + t * (hi - lo);
            if step > 0.0 {
                v = (v / step).round() * step;
            }
            v = v.clamp(lo, hi);
            if v != *value {
                *value = v;
                resp.mark_changed();
            }
        }
    }
    let t = ((*value - lo) / (hi - lo)).clamp(0.0, 1.0);
    let x = rail.left() + t * rail.width();
    let painter = ui.painter();
    painter.rect_filled(rail, CornerRadius::same(3), RAIL);
    painter.rect_filled(Rect::from_min_max(rail.min, pos2(x, rail.max.y)), CornerRadius::same(3), ACCENT);
    let r = if resp.hovered() || resp.dragged() { 8.0 } else { 7.0 };
    painter.circle_filled(pos2(x, rect.center().y), r, TEXT);
    painter.circle_stroke(pos2(x, rect.center().y), r, Stroke::new(2.0, ACCENT));
    resp
}

/// Значение сразу справа от ползунка, фиксированной ширины, чтобы ползунки в строках стояли ровно.
fn value(ui: &mut Ui, text: String, w: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(w, 24.0), Sense::hover());
    ui.painter().text(rect.left_center() + vec2(4.0, 0.0), Align2::LEFT_CENTER, text, bold(13.5), TEXT);
}

/// Ползунок со значением в правой части строки (раскладка справа налево: сначала значение).
fn slider_cell(ui: &mut Ui, v: &mut f32, range: RangeInclusive<f32>, step: f32, width: f32, text: impl Fn(f32) -> String) -> bool {
    let shown = text(*v);
    // место под значение — по самому длинному из крайних («100%», «−12 полутонов»), чтобы не было пустоты справа
    // и ползунок не прыгал, пока его тянешь
    let p = ui.painter().clone();
    let widest = [text(*range.start()), text(*range.end())].into_iter().map(|t| p.layout_no_wrap(t, bold(13.5), TEXT).size().x).fold(0.0, f32::max);
    let old = ui.spacing().item_spacing.x;
    ui.spacing_mut().item_spacing.x = 2.0;
    value(ui, shown, (widest + 10.0).max(60.0));
    let changed = slider(ui, v, range, step, width).changed();
    ui.spacing_mut().item_spacing.x = old;
    changed
}

/// Кнопка клавиши: нажми её, потом любую клавишу (Esc — отмена, Backspace — убрать).
fn key_button(ui: &mut Ui, key: &Option<String>, conflict: bool, waiting: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(128.0, 32.0), Sense::click());
    let p = ui.painter();
    let t = ui.input(|i| i.time) as f32;
    let fill = if waiting { ACCENT_DIM } else if resp.hovered() { HOVER } else { FIELD };
    p.rect_filled(rect, CornerRadius::same(8), fill);
    let border = if waiting {
        Stroke::new(1.5, ACCENT_LIGHT.gamma_multiply(0.55 + 0.45 * (t * 5.0).sin().abs()))
    } else if conflict {
        Stroke::new(1.0, RED)
    } else {
        Stroke::new(1.0, LINE)
    };
    p.rect_stroke(rect, CornerRadius::same(8), border, StrokeKind::Inside);
    let text = if waiting { tr().press_key.to_string() } else { key.as_deref().map(key_label).unwrap_or("—").to_string() };
    let color = if waiting { ACCENT_LIGHT } else if conflict { RED } else { TEXT };
    // длинные подписи («Naciśnij klawisz…», «Volume Down») уменьшаем, чтобы влезли в кнопку
    let mut size = if waiting { 12.5 } else { 14.0 };
    let mut galley = p.layout_no_wrap(text.clone(), bold(size), color);
    while galley.size().x > rect.width() - 14.0 && size > 10.0 {
        size -= 0.5;
        galley = p.layout_no_wrap(text.clone(), bold(size), color);
    }
    p.galley(rect.center() - galley.size() / 2.0, galley, color);
    resp.on_hover_text(tr().key_hint)
}

/// Переключатель вариантов, как «Auto / Off / On» на образце.
fn segmented<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str)]) -> bool {
    // один виджет точного размера: не растягивается по строке и всегда идёт слева направо
    let font = bold(13.5);
    let p = ui.painter().clone();
    let widths: Vec<f32> = options.iter().map(|(_, l)| p.layout_no_wrap(l.to_string(), font.clone(), TEXT).size().x + 24.0).collect();
    let total = widths.iter().sum::<f32>() + 2.0 * (options.len() as f32 - 1.0) + 6.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(total, 34.0), Sense::hover());
    p.rect_filled(rect, CornerRadius::same(8), FIELD);
    let mut changed = false;
    let mut x = rect.left() + 3.0;
    for (i, ((v, label), w)) in options.iter().zip(&widths).enumerate() {
        let r = Rect::from_min_size(pos2(x, rect.top() + 3.0), vec2(*w, 28.0));
        let b = ui.interact(r, resp.id.with(i), Sense::click());
        let on = *value == *v;
        if on {
            p.rect_filled(r, CornerRadius::same(6), ACCENT);
        } else if b.hovered() {
            p.rect_filled(r, CornerRadius::same(6), HOVER);
        }
        p.text(r.center(), Align2::CENTER_CENTER, *label, font.clone(), if on { ON_ACCENT } else if b.hovered() { TEXT } else { MUTED });
        if b.clicked() && !on {
            *value = *v;
            changed = true;
        }
        x += w + 2.0;
    }
    changed
}

/// Галочка с подписью («Больше не напоминать»).
fn check(ui: &mut Ui, value: &mut bool, label: &str) -> bool {
    let p = ui.painter().clone();
    let galley = p.layout_no_wrap(label.to_string(), body(14.0), TEXT);
    let (rect, resp) = ui.allocate_exact_size(vec2(28.0 + galley.size().x, 24.0), Sense::click());
    let boxr = Rect::from_center_size(pos2(rect.left() + 10.0, rect.center().y), vec2(20.0, 20.0));
    if *value {
        p.rect_filled(boxr, CornerRadius::same(5), ACCENT);
        let a = boxr.center();
        p.line_segment([pos2(a.x - 5.0, a.y), pos2(a.x - 1.5, a.y + 3.5)], Stroke::new(2.2, ON_ACCENT));
        p.line_segment([pos2(a.x - 1.5, a.y + 3.5), pos2(a.x + 5.0, a.y - 4.0)], Stroke::new(2.2, ON_ACCENT));
    } else {
        p.rect_filled(boxr, CornerRadius::same(5), if resp.hovered() { HOVER } else { FIELD });
        p.rect_stroke(boxr, CornerRadius::same(5), Stroke::new(1.0, LINE), StrokeKind::Inside);
    }
    p.galley(pos2(rect.left() + 28.0, rect.center().y - galley.size().y / 2.0), galley, TEXT);
    if resp.clicked() {
        *value = !*value;
        return true;
    }
    false
}

/// Клавиша из событий окна — только для проверки вне Windows (на Windows клавиши читаются напрямую).
#[cfg(windows)]
fn window_key(_ctx: &egui::Context) -> Option<u16> {
    None
}

#[cfg(not(windows))]
fn window_key(ctx: &egui::Context) -> Option<u16> {
    ctx.input(|i| {
        i.events.iter().find_map(|e| match e {
            egui::Event::Key { key, pressed: true, .. } => {
                let n = key.name();
                match n {
                    "Escape" => Some(0x1B),
                    "Backspace" => Some(0x08),
                    "Space" => Some(0x20),
                    "Enter" => Some(0x0D),
                    "Tab" => Some(0x09),
                    _ => {
                        if let Some(f) = n.strip_prefix('F').and_then(|d| d.parse::<u16>().ok()) {
                            Some(0x6F + f)
                        } else {
                            let mut c = n.chars();
                            match (c.next(), c.next()) {
                                (Some(ch), None) if ch.is_ascii_uppercase() || ch.is_ascii_digit() => Some(ch as u16),
                                _ => None,
                            }
                        }
                    }
                }
            }
            _ => None,
        })
    })
}

/// Заголовок раздела с кнопкой справа.
fn section_with(ui: &mut Ui, text: &str, right: impl FnOnce(&mut Ui)) {
    ui.add_space(16.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(text).font(bold(12.5)).color(MUTED));
        ui.with_layout(Layout::right_to_left(Align::Center), right);
    });
    let r = ui.available_rect_before_wrap();
    ui.painter().line_segment([pos2(r.left(), r.top() + 1.0), pos2(r.right(), r.top() + 1.0)], Stroke::new(1.0, LINE));
    ui.add_space(1.0 + ui.spacing().item_spacing.y / 2.0);
}

/// Подпись клавиши на текущем языке (боковые кнопки мыши переводятся, остальные — как есть).
/// «АВТОТЮН · F7» по текущей клавише эффекта; без клавиши — просто название.
fn key_label(name: &str) -> &str {
    match name {
        "Mouse 4" => tr().mouse4,
        "Mouse 5" => tr().mouse5,
        n => n,
    }
}


/// «×» удаления звука: область нажатия 28×28, подсветка под мышью, подсказка «Убрать».
fn remove_button(ui: &mut Ui) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
    let hot = resp.hovered();
    if hot {
        ui.painter().rect_filled(rect, CornerRadius::same(7), HOVER);
    }
    let c = rect.center();
    let d = 5.0;
    let stroke = Stroke::new(1.8, if hot { RED } else { MUTED });
    ui.painter().line_segment([pos2(c.x - d, c.y - d), pos2(c.x + d, c.y + d)], stroke);
    ui.painter().line_segment([pos2(c.x - d, c.y + d), pos2(c.x + d, c.y - d)], stroke);
    resp.on_hover_text(tr().remove)
}

/// Значок «сбросить» (круговая стрелка), как на образце рядом со списками.
fn reset_button(ui: &mut Ui) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
    let c = rect.center();
    let col = if resp.hovered() { TEXT } else { MUTED };
    let pts: Vec<egui::Pos2> = (0..=20).map(|i| {
        let a = std::f32::consts::PI * (0.35 + 1.4 * i as f32 / 20.0);
        pos2(c.x + 7.0 * a.cos(), c.y - 7.0 * a.sin())
    }).collect();
    let end = pts[0];
    ui.painter().add(egui::Shape::line(pts, Stroke::new(1.8, col)));
    ui.painter().add(egui::Shape::convex_polygon(vec![pos2(end.x + 3.5, end.y - 4.5), pos2(end.x + 3.0, end.y + 2.5), pos2(end.x - 3.0, end.y - 1.5)], col, Stroke::NONE));
    resp.on_hover_text(tr().reset_tip)
}

/// Состояние звука саундборда для кнопки.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PadState {
    Stopped,
    Playing,
    Paused,
}

/// Кнопка звука: ▶ — запустить, ⏸ — пауза, на паузе — светлое кольцо и ▶ «продолжить».
fn play_button(ui: &mut Ui, state: PadState, size: f32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let c = rect.center();
    let p = ui.painter();
    let k = size / 40.0;
    let icon = if state == PadState::Paused {
        p.circle_filled(c, size / 2.0, if resp.hovered() { HOVER } else { FIELD });
        p.circle_stroke(c, size / 2.0 - 1.0, Stroke::new(2.0, ACCENT_LIGHT));
        ACCENT_LIGHT
    } else {
        p.circle_filled(c, size / 2.0, if resp.hovered() { ACCENT_HI } else { ACCENT });
        ON_ACCENT
    };
    if state == PadState::Playing {
        for dx in [-4.0, 4.0] {
            p.rect_filled(Rect::from_center_size(pos2(c.x + dx * k, c.y), vec2(4.5 * k, 15.0 * k)), CornerRadius::same(1), icon);
        }
    } else {
        let pts = vec![pos2(c.x - 4.0 * k, c.y - 8.0 * k), pos2(c.x - 4.0 * k, c.y + 8.0 * k), pos2(c.x + 9.0 * k, c.y)];
        p.add(egui::Shape::convex_polygon(pts, icon, Stroke::NONE));
    }
    match state {
        PadState::Playing => resp.on_hover_text(tr().pause),
        PadState::Paused => resp.on_hover_text(tr().resume),
        PadState::Stopped => resp,
    }
}

/// Ручка для перетаскивания звука: шесть точек.
fn grip_handle(ui: &mut Ui, active: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(18.0, 36.0), Sense::drag());
    let color = if active || resp.dragged() {
        ACCENT_LIGHT
    } else if resp.hovered() {
        TEXT
    } else {
        MUTED
    };
    for row in [-1.0, 0.0, 1.0] {
        for col in [-1.0, 1.0] {
            ui.painter().circle_filled(rect.center() + vec2(col * 3.5, row * 6.0), 1.8, color);
        }
    }
    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
    }
    resp
}

/// «Себе в уши» в нижней панели: что слышно в наушниках («Слышать себя») — полосками, поверх — ползунок
/// громкости 0–150 %, тот же, что во вкладке «Эффекты». Двойной щелчок — обратно 100 %.
fn ears_control(ui: &mut Ui, value: &mut f32, level: f32, width: f32) -> egui::Response {
    const MAX: f32 = 150.0;
    let (rect, mut resp) = ui.allocate_exact_size(vec2(width, 34.0), Sense::click_and_drag());
    let p = ui.painter().clone();
    p.text(pos2(rect.left(), rect.top() + 6.0), Align2::LEFT_CENTER, tr().to_ears, body(11.5), MUTED);
    p.text(pos2(rect.right(), rect.top() + 6.0), Align2::RIGHT_CENTER, format!("{:.0}%", *value), bold(11.5), TEXT);
    let bar = Rect::from_min_max(pos2(rect.left(), rect.top() + 16.0), pos2(rect.right(), rect.top() + 26.0));
    let n = ((width + 2.0) / 7.0).floor().clamp(8.0, 24.0) as usize;
    let gap = 2.0;
    let w = (bar.width() - gap * (n - 1) as f32) / n as f32;
    let db = 20.0 * level.max(1e-6).log10();
    let lit = (((db + 54.0) / 54.0).clamp(0.0, 1.0) * n as f32).round() as usize;
    for i in 0..n {
        let x = bar.left() + i as f32 * (w + gap);
        let c = if i < lit { if i >= n - 2 { RED } else { ACCENT_LIGHT } } else { RAIL };
        p.rect_filled(Rect::from_min_size(pos2(x, bar.top()), vec2(w, bar.height())), CornerRadius::same(2), c);
    }
    if resp.double_clicked() {
        *value = 100.0;
        resp.mark_changed();
    } else if let Some(pos) = resp.interact_pointer_pos() {
        let v = (((pos.x - bar.left()) / bar.width()).clamp(0.0, 1.0) * MAX).round();
        if v != *value {
            *value = v;
            resp.mark_changed();
        }
    }
    let x = bar.left() + (*value / MAX).clamp(0.0, 1.0) * bar.width();
    let knob = pos2(x, bar.center().y);
    p.circle_filled(knob, 7.0, TEXT);
    p.circle_stroke(knob, 7.0, Stroke::new(2.0, if resp.hovered() || resp.dragged() { ACCENT_HI } else { ACCENT }));
    resp.on_hover_text(tr().ears_desc)
}

/// Большая кнопка «▶ Старт» / «■ Стоп» как «Play» на образце; значки нарисованы, а не символами шрифта.
fn big_button(ui: &mut Ui, live: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(170.0, 46.0), Sense::click());
    let fill = match (live, resp.hovered()) {
        (true, false) => RED,
        (true, true) => Color32::from_rgb(0xf0, 0x5c, 0x60),
        (false, false) => ACCENT,
        (false, true) => ACCENT_HI,
    };
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(10), fill);
    let text = if live { tr().stop } else { tr().start };
    let galley = p.layout_no_wrap(text.to_string(), bold(17.0), ON_ACCENT);
    let total = 14.0 + 10.0 + galley.size().x;
    let x0 = rect.center().x - total / 2.0;
    let c = pos2(x0 + 7.0, rect.center().y);
    if live {
        p.rect_filled(Rect::from_center_size(c, vec2(12.0, 12.0)), CornerRadius::same(2), ON_ACCENT);
    } else {
        p.add(egui::Shape::convex_polygon(vec![pos2(c.x - 5.0, c.y - 7.0), pos2(c.x - 5.0, c.y + 7.0), pos2(c.x + 7.0, c.y)], ON_ACCENT, Stroke::NONE));
    }
    p.galley(pos2(x0 + 24.0, rect.center().y - galley.size().y / 2.0), galley, ON_ACCENT);
    resp
}

/// Переключатель «Слышать себя» в нижней полосе: значок наушников, подпись, точка состояния.
fn hear_toggle(ui: &mut Ui, on: bool) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(tr().hear_self.to_string(), bold(14.0), if on { TEXT } else { MUTED });
    let size = vec2(galley.size().x + 64.0, 38.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(10), if on { ACCENT_DIM } else if resp.hovered() { ROW_HI } else { FIELD });
    let col = if on { ACCENT_LIGHT } else { MUTED };
    // наушники: дуга и две чашки
    let c = pos2(rect.left() + 20.0, rect.center().y + 1.0);
    let arc: Vec<egui::Pos2> = (0..=14).map(|i| {
        let a = std::f32::consts::PI * (1.0 + i as f32 / 14.0);
        pos2(c.x + 7.0 * a.cos(), c.y + 7.0 * a.sin())
    }).collect();
    p.add(egui::Shape::line(arc, Stroke::new(1.8, col)));
    p.rect_filled(Rect::from_center_size(pos2(c.x - 6.5, c.y + 2.5), vec2(3.6, 7.0)), CornerRadius::same(1), col);
    p.rect_filled(Rect::from_center_size(pos2(c.x + 6.5, c.y + 2.5), vec2(3.6, 7.0)), CornerRadius::same(1), col);
    p.galley(pos2(rect.left() + 36.0, rect.center().y - galley.size().y / 2.0), galley, TEXT);
    p.circle_filled(pos2(rect.right() - 14.0, rect.center().y), 4.0, if on { GREEN } else { DIM });
    resp.on_hover_text(tr().hear_desc)
}

/// Короткая шкала уровня для нижней полосы.
fn meter(ui: &mut Ui, label: &str, level: f32, width: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 30.0), Sense::hover());
    let p = ui.painter();
    // подпись «Микрофон»/«Выход»: MUTED на фоне BG — контраст 6,3:1 (DIM давал 3,3:1)
    p.text(pos2(rect.left(), rect.top() + 6.0), Align2::LEFT_CENTER, label, body(11.5), MUTED);
    // сегменты не уже ~5 px: в узком индикаторе их меньше
    let n = ((width + 2.0) / 7.0).floor().clamp(8.0, 18.0) as usize;
    let gap = 2.0;
    let bar = Rect::from_min_max(pos2(rect.left(), rect.top() + 15.0), pos2(rect.right(), rect.top() + 25.0));
    let w = (bar.width() - gap * (n - 1) as f32) / n as f32;
    let db = 20.0 * level.max(1e-6).log10();
    let lit = (((db + 54.0) / 54.0).clamp(0.0, 1.0) * n as f32).round() as usize;
    for i in 0..n {
        let x = bar.left() + i as f32 * (w + gap);
        let r = Rect::from_min_size(pos2(x, bar.top()), vec2(w, bar.height()));
        let c = if i < lit { if i >= n - 2 { RED } else { ACCENT_LIGHT } } else { RAIL };
        p.rect_filled(r, CornerRadius::same(2), c);
    }
}

/// Целое со знаком: «+3», «0», «−5» (минус — как в подписях полутонов).
fn signed(v: f32) -> String {
    match v.round() as i32 {
        0 => "0".into(),
        n if n > 0 => format!("+{n}"),
        n => format!("\u{2212}{}", -n),
    }
}

/// Время звука «м:сс» (секунды отбрасываются: 0:07 из 7,9 с).
fn time_text(secs: f32) -> String {
    let s = secs.max(0.0) as u32;
    format!("{}:{:02}", s / 60, s % 60)
}

/// Значки бокового меню, нарисованные линиями.
fn nav_icon(p: &egui::Painter, tab: Tab, r: Rect, col: Color32) {
    let c = r.center();
    let s = Stroke::new(1.8, col);
    match tab {
        Tab::Effects => {
            for (dy, kx) in [(-5.0, 3.0), (0.0, -3.0), (5.0, 1.5)] {
                p.line_segment([pos2(c.x - 8.0, c.y + dy), pos2(c.x + 8.0, c.y + dy)], s);
                p.circle_filled(pos2(c.x + kx, c.y + dy), 2.6, col);
            }
        }
        Tab::Pads => {
            for (dx, dy) in [(-4.5, -4.5), (4.5, -4.5), (-4.5, 4.5), (4.5, 4.5)] {
                p.rect_stroke(Rect::from_center_size(pos2(c.x + dx, c.y + dy), vec2(7.0, 7.0)), CornerRadius::same(2), s, StrokeKind::Middle);
            }
        }
        Tab::Saves => {
            let b = Rect::from_center_size(c, vec2(16.0, 16.0));
            p.rect_stroke(b, CornerRadius::same(2), s, StrokeKind::Middle);
            p.rect_filled(Rect::from_min_max(pos2(b.left() + 4.0, b.top()), pos2(b.right() - 4.0, b.top() + 5.0)), CornerRadius::same(1), col);
            p.rect_stroke(Rect::from_min_max(pos2(b.left() + 3.5, b.bottom() - 6.5), pos2(b.right() - 3.5, b.bottom())), CornerRadius::ZERO, s, StrokeKind::Middle);
        }
        Tab::Devices => {
            p.rect_stroke(Rect::from_center_size(pos2(c.x, c.y - 3.0), vec2(7.0, 12.0)), CornerRadius::same(4), s, StrokeKind::Middle);
            let arc: Vec<egui::Pos2> = (0..=12).map(|i| {
                let a = std::f32::consts::PI * i as f32 / 12.0;
                pos2(c.x + 7.0 * a.cos(), c.y + 0.5 + 6.0 * a.sin())
            }).collect();
            p.add(egui::Shape::line(arc, s));
            p.line_segment([pos2(c.x, c.y + 6.5), pos2(c.x, c.y + 9.0)], s);
            p.line_segment([pos2(c.x - 4.0, c.y + 9.0), pos2(c.x + 4.0, c.y + 9.0)], s);
        }
        Tab::About => {
            p.circle_stroke(c, 8.0, s);
            p.circle_filled(pos2(c.x, c.y - 4.0), 1.4, col);
            p.line_segment([pos2(c.x, c.y - 1.0), pos2(c.x, c.y + 4.5)], s);
        }
    }
}

// ---------- окно ----------

impl eframe::App for App {
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        // снимок с подсказкой: мышь «стоит» в заданной точке
        // только первые кадры: каждое движение сбрасывает задержку подсказки, а дальше мышь просто стоит;
        // настоящий указатель стенда (центр экрана) не должен её сдвигать
        if let Some(p) = self.hover_at {
            raw_input.events.retain(|e| !matches!(e, egui::Event::PointerMoved(_) | egui::Event::PointerGone));
            if self.hover_frames < 3 {
                self.hover_frames += 1;
                raw_input.events.push(egui::Event::PointerMoved(p));
            }
        }
        #[cfg(feature = "image")]
        self.test_input(raw_input);
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_loader();
        #[cfg(feature = "image")]
        self.test_pads();
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
        if !dropped.is_empty() {
            self.tab = Tab::Pads;
            self.add_pads(dropped);
        }
        let err = self.status.error.lock().unwrap().take();
        if let Some(err) = err {
            self.toast(err.text(), true);
        }
        self.sync_shared();
        self.sync_monitor();
        self.poll_binding(&ctx);

        self.fit_to_screen(&ctx);
        // узкое окно (маленький экран или крупный масштаб Windows) — меню из одних значков; низкое — логотип меньше
        let area = ui.max_rect();
        let compact = area.width() < 960.0;
        let short = area.height() < 520.0;
        let (nav_w, nav_margin) = if compact {
            (72.0, Margin { left: 12, right: 12, top: 16, bottom: 14 })
        } else {
            (236.0, Margin { left: 18, right: 14, top: if short { 14 } else { 22 }, bottom: 16 })
        };
        egui::Panel::left("nav").exact_size(nav_w).frame(Frame::new().fill(BG).inner_margin(nav_margin)).show(ui, |ui| {
            self.sidebar(ui, compact, short);
        });
        egui::Panel::bottom("status").exact_size(70.0).frame(Frame::new().fill(BG).inner_margin(Margin::symmetric(22, 0))).show(ui, |ui| {
            self.status_bar(ui);
        });
        // карточка с содержимым не прилипает к меню и нижней полосе: одинаковый зазор со всех сторон
        egui::CentralPanel::default().frame(Frame::new().fill(BG).inner_margin(Margin::same(CARD_GAP as i8))).show(ui, |ui| {
            // рабочая колонка не шире CONTENT_MAX: подписи и управление стоят рядом, в большом окне — по центру
            let area = ui.max_rect();
            let (l, r) = content_span(area.left(), area.right());
            let mut col = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_x_y_ranges(l..=r, area.y_range())).layout(Layout::top_down(Align::Min)));
            let ui = &mut col;
            Frame::new()
                .fill(PANEL)
                .corner_radius(CornerRadius { nw: 14, ne: 14, sw: 14, se: 14 })
                .inner_margin(Margin { left: 30, right: 14, top: 8, bottom: 8 })
                .show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    // «О программе» всегда помещается целиком — без полосы прокрутки
                    if self.tab == Tab::About {
                        ui.set_width(ui.available_width() - 16.0);
                        self.about_tab(ui);
                        return;
                    }
                    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                        ui.set_width(ui.available_width() - 16.0);
                        match self.tab {
                            Tab::Effects => self.effects_tab(ui),
                            Tab::Pads => self.pads_tab(ui),
                            Tab::Saves => self.saves_tab(ui),
                            Tab::Devices => self.devices_tab(ui),
                            Tab::About => {}
                        }
                        ui.add_space(24.0);
                    });
                });
        });
        self.vb_modal(&ctx);
        self.show_toasts(&ctx);
        self.autosave();
        self.last_frame = Instant::now();
        self.take_shot(&ctx);
        ctx.request_repaint_after(Duration::from_millis(if self.live() || self.tab == Tab::About { 33 } else { 250 }));
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        if let (Some(gl), Ok(mut slot)) = (gl, self.spin.gl.lock()) {
            if let Some(Ok(logo)) = slot.as_mut() {
                logo.destroy(gl);
            }
            *slot = None;
        }
        self.stop();
        let _ = self.s.save();
    }
}

impl App {
    /// Если экран меньше окна (1366×768, 1280×720 при 125–150 % и т. п.), окно уменьшается и разворачивается.
    fn fit_to_screen(&mut self, ctx: &egui::Context) {
        if self.fitted {
            return;
        }
        let (monitor, inner) = ctx.input(|i| (i.viewport().monitor_size, i.viewport().inner_rect));
        let (Some(monitor), Some(inner)) = (monitor, inner) else { return };
        self.fitted = true;
        // размер для снимков задан явно — не трогаем
        if std::env::var_os("YTP_WIN_W").is_some() || std::env::var_os("YTP_WIN_H").is_some() {
            return;
        }
        // место под рамку окна и панель задач
        let room = vec2(monitor.x - 16.0, monitor.y - 100.0);
        let size = inner.size();
        if size.x > room.x || size.y > room.y {
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size.min(room).max(vec2(760.0, 400.0))));
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
        }
    }

    /// Меню слева. `compact` — только значки (названия во всплывающих подсказках), язык — коротким кодом;
    /// `short` — логотип меньше и без плашки, пункты ниже.
    fn sidebar(&mut self, ui: &mut Ui, compact: bool, short: bool) {
        if compact {
            // только клякса с кнопкой — левая часть логотипа, без надписи
            if let Some(tex) = &self.logo_tex {
                ui.vertical_centered(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(40.0, 52.0), Sense::hover());
                    ui.painter().image(tex.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(0.36, 1.0)), Color32::WHITE);
                });
            }
            ui.add_space(14.0);
        } else {
            let size = if short { vec2(150.0, 73.0) } else { vec2(196.0, 95.0) };
            if let Some(tex) = &self.logo_tex {
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                ui.painter().image(tex.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            ui.add_space(if short { 12.0 } else { 22.0 });
        }
        let active = self.shared.active.load(Ordering::Relaxed).count_ones() as usize;
        let items = [
            (Tab::Effects, tr().tab_effects, if self.live() { active } else { 0 }),
            (Tab::Pads, tr().tab_pads, self.s.pads.len()),
            (Tab::Saves, tr().tab_saves, self.s.presets.len()),
            (Tab::Devices, tr().tab_devices, if self.has_cable() { 0 } else { 1 }),
            (Tab::About, tr().tab_about, 0),
        ];
        let item_h = if short { 40.0 } else { 44.0 };
        for (tab, label, count) in items {
            let on = self.tab == tab;
            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), item_h), Sense::click());
            if on || resp.hovered() {
                ui.painter().rect_filled(rect, CornerRadius::same(10), if on { NAV_SEL } else { ROW_HI });
            }
            let color = if on { ACCENT_LIGHT } else { MUTED };
            let resp = if compact {
                nav_icon(ui.painter(), tab, Rect::from_center_size(rect.center(), vec2(20.0, 20.0)), color);
                if count > 0 {
                    let b = Rect::from_center_size(pos2(rect.right() - 9.0, rect.top() + 9.0), vec2(if count > 9 { 20.0 } else { 16.0 }, 16.0));
                    ui.painter().rect_filled(b, CornerRadius::same(8), ACCENT);
                    ui.painter().text(b.center(), Align2::CENTER_CENTER, count.to_string(), bold(10.5), ON_ACCENT);
                }
                resp.on_hover_text(label)
            } else {
                let icon = Rect::from_center_size(pos2(rect.left() + 22.0, rect.center().y), vec2(20.0, 20.0));
                nav_icon(ui.painter(), tab, icon, color);
                ui.painter().text(pos2(rect.left() + 44.0, rect.center().y), Align2::LEFT_CENTER, label, bold(15.5), if on { TEXT } else { Color32::from_rgb(0xd6, 0xd4, 0xd0) });
                if count > 0 {
                    let b = Rect::from_center_size(pos2(rect.right() - 20.0, rect.center().y), vec2(if count > 9 { 26.0 } else { 20.0 }, 20.0));
                    ui.painter().rect_filled(b, CornerRadius::same(10), ACCENT);
                    ui.painter().text(b.center(), Align2::CENTER_CENTER, count.to_string(), bold(12.0), ON_ACCENT);
                }
                resp
            };
            if resp.clicked() {
                self.tab = tab;
            }
            ui.add_space(4.0);
        }
        // внизу — клавиши (держать или переключать), версия и язык; в узком меню — значок и код языка.
        // Раскладка снизу вверх: что добавлено первым, то ниже.
        let hint = if self.s.sound.latch { tr().latch_hint } else { tr().hold_hint };
        ui.with_layout(Layout::bottom_up(if compact { Align::Center } else { Align::Min }), |ui| {
            if compact {
                self.lang_combo(ui, lang::current().short(), 22.0);
                ui.add_space(8.0);
                let mode = if self.s.sound.latch { tr().toggle_mode } else { tr().hold };
                keys_mode_small(ui, &mut self.s.sound.latch).on_hover_text(format!("{}: {}. {}", sentence(tr().keys_title), sentence(mode), hint));
            } else {
                Frame::new().fill(PANEL).corner_radius(10).inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("v0.8.4").font(bold(14.5)).color(TEXT));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            self.lang_combo(ui, lang::current().name(), 112.0);
                        });
                    });
                    ui.add_space(8.0);
                    let w = ui.available_width();
                    segmented_fill(ui, &mut self.s.sound.latch, [tr().hold, tr().toggle_mode], w).on_hover_text(hint);
                });
            }
        });
    }

    /// Выбор языка: в списке полные названия, на кнопке — `shown`.
    fn lang_combo(&mut self, ui: &mut Ui, shown: &str, width: f32) {
        let cur = lang::current();
        egui::ComboBox::from_id_salt("lang")
            .selected_text(RichText::new(shown).font(bold(13.5)))
            .width(width)
            .height(400.0)
            .wrap_mode(egui::TextWrapMode::Extend)
            .show_ui(ui, |ui| {
                ui.set_min_width(130.0);
                for l in lang::ALL {
                    if ui.selectable_label(l == cur, l.name()).clicked() {
                        lang::set(l);
                        self.s.lang = Some(l.code().to_string());
                    }
                }
            })
            .response
            .on_hover_text(tr().language);
    }

    fn status_bar(&mut self, ui: &mut Ui) {
        let live = self.live();
        let active = self.shared.active.load(Ordering::Relaxed);
        let full = ui.max_rect();
        ui.painter().line_segment([pos2(full.left() - 22.0, full.top()), pos2(full.right() + 22.0, full.top())], Stroke::new(1.0, LINE));
        // та же колонка, что и карточка над ней (у центральной панели поля CARD_GAP, у этой — по 22)
        let (l, r) = content_span(full.left() - 22.0 + CARD_GAP, full.right() + 22.0 - CARD_GAP);
        let mut bar = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_x_y_ranges((l + 22.0)..=r, full.y_range())).layout(Layout::left_to_right(Align::Center)));
        bar.horizontal_centered(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
            ui.painter().circle_filled(rect.center(), 5.0, if live { GREEN } else { DIM });
            // две строки: «В ЭФИРЕ» и под ней что звучит (названия эффектов, а не клавиш: клавиши теперь
            // свои, например «Mouse 4»); не в эфире — подсказка, где «Старт»
            let title = if live { tr().on_air.to_string() } else { tr().ready.to_string() };
            let sub = if !live {
                tr().press_start.to_string()
            } else if active == 0 {
                sentence(tr().clean_voice)
            } else {
                let names: Vec<&str> = (1..=12usize).filter(|k| active & (1 << k) != 0).map(|k| tr().effect_names[k - 1]).collect();
                names.join(" + ")
            };
            // справа кнопка и «Слышать себя»; индикаторы — только если хватает места, а слишком длинный
            // список эффектов обрезаем многоточием, чтобы ничего не наезжало
            let hear_w = ui.painter().layout_no_wrap(tr().hear_self.to_string(), bold(14.0), TEXT).size().x + 64.0;
            // 48 — промежутки между элементами и зазор перед «Слышать себя»
            let free = ui.available_width() - (170.0 + 14.0 + hear_w + 48.0);
            // по важности: подпись, громкость в наушниках, индикатор выхода
            let (ears_w, out_w) = (130.0, 80.0);
            let (show_ears, show_out) = if free - (24.0 + ears_w + 12.0 + out_w) >= 210.0 {
                (true, true)
            } else if free - (24.0 + ears_w) >= 160.0 {
                (true, false)
            } else {
                (false, false)
            };
            let used = if show_out {
                24.0 + ears_w + 12.0 + out_w
            } else if show_ears {
                24.0 + ears_w
            } else {
                0.0
            };
            let text_w = (free - used).min(440.0).max(40.0);
            ui.allocate_ui_with_layout(vec2(text_w, 40.0), Layout::top_down(Align::Min), |ui| {
                ui.set_min_width(text_w);
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.add(egui::Label::new(RichText::new(title).font(bold(14.5)).color(if live { TEXT } else { MUTED })).truncate());
                let sub_color = if live && active != 0 { ACCENT_LIGHT } else { MUTED };
                ui.add(egui::Label::new(RichText::new(sub).font(body(12.5)).color(sub_color)).truncate());
            });
            if show_ears {
                ui.add_space(24.0);
                let (_, lout) = self.status.levels();
                // в наушниках тот же звук, что в эфире, с громкостью «Себе в уши»; выключено — полоски гаснут
                let ears = if live && self.s.monitor_on { lout * self.s.monitor_volume / 100.0 } else { 0.0 };
                ears_control(ui, &mut self.s.monitor_volume, ears, ears_w);
                if show_out {
                    ui.add_space(12.0);
                    meter(ui, tr().output, if live { lout } else { 0.0 }, out_w);
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if big_button(ui, live).clicked() {
                    if live { self.stop() } else { self.start() }
                }
                ui.add_space(14.0);
                // быстрый переключатель «Слышать себя» со значком наушников, как «Prepare Shaders» на образце
                if hear_toggle(ui, self.s.monitor_on).clicked() {
                    self.s.monitor_on = !self.s.monitor_on;
                }
            });
        });
        // тонкая полоса уровня выхода по нижнему краю окна, как полоса прогресса на образце
        if live {
            let (_, lout) = self.status.levels();
            let t = ((20.0 * lout.max(1e-6).log10() + 54.0) / 54.0).clamp(0.0, 1.0);
            let y = full.bottom() - 2.0;
            ui.painter().line_segment([pos2(full.left() - 22.0, y), pos2(full.left() - 22.0 + (full.width() + 44.0) * t, y)], Stroke::new(3.0, ACCENT_LIGHT));
        }
    }

    fn effects_tab(&mut self, ui: &mut Ui) {
        let active = self.shared.active.load(Ordering::Relaxed);
        // ползунок 190 + значение + клавиша 128 + кнопка настроек 28
        let rw = 434.0;
        let sw = 190.0;
        let waiting = self.binding;
        let mut start_bind = None;
        let mut toggle = None;
        let part = self.status.chaos_part.load(Ordering::Relaxed) as u8;
        let parts: Vec<(u8, &str)> = dsp::CHAOS_PARTS.iter().copied().zip(tr().chaos_parts.iter().copied()).collect();
        let uses: Vec<usize> = (0..12).map(|i| self.key_uses(&self.s.sound.effects[i].key)).collect();
        section(ui, tr().sec_effects);
        for i in 0..12 {
            let on = active & (1 << (i + 1)) != 0;
            // у громкого микрофона, автотюна и хаоса свои настройки — раскрываются под строкой
            let has_settings = matches!(i, 2 | 6 | 11);
            let open = self.open_fx[i];
            let e = &mut self.s.sound.effects[i];
            let controls = |ui: &mut Ui| {
                if has_settings {
                    if expand_button(ui, open).on_hover_text(tr().fx_settings).clicked() {
                        toggle = Some(i);
                    }
                } else {
                    settings_slot(ui);
                }
                ui.add_space(6.0);
                slider_cell(ui, &mut e.strength, 0.0..=100.0, 1.0, sw, |v| format!("{v:.0}%"));
                ui.add_space(6.0);
                if key_button(ui, &e.key, uses[i] > 1, waiting == Some(BindTarget::Effect(i))).clicked() {
                    start_bind = Some(BindTarget::Effect(i));
                }
            };
            let sense = if has_settings { Sense::click() } else { Sense::hover() };
            let resp = if i == 11 {
                // части хаоса: та, что звучит сейчас, подсвечена
                let chips = |ui: &mut Ui| {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                        for (k, label) in &parts {
                            chip(ui, label, on && part == *k);
                        }
                    });
                };
                row_impl(ui, tr().effect_names[i], tr().effect_hints[i], false, on, rw, 30.0, sense, chips, controls)
            } else {
                row_impl(ui, tr().effect_names[i], tr().effect_hints[i], false, on, rw, 0.0, sense, |_| {}, controls)
            };
            if has_settings {
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if resp.clicked() {
                    toggle = Some(i);
                }
            }
            if self.open_fx[i] {
                self.effect_settings(ui, i);
            }
        }
        if let Some(i) = toggle {
            self.open_fx[i] = !self.open_fx[i];
        }
        if let Some(t) = start_bind {
            self.begin_bind(t);
        }
        // общие настройки: фрагмент (реверс, случайный тон, торможение, хаос) и тон всего голоса
        section(ui, tr().sec_settings);
        let snd = &mut self.s.sound;
        row(ui, &sentence(tr().fragment_title), tr().fragment_hint, false, rw, |ui| {
            settings_slot(ui);
                        ui.add_space(6.0);
            slider_cell(ui, &mut snd.fragment_ms, 80.0..=950.0, 10.0, sw, |v| format!("{v:.0} {}", tr().ms));
        });
        row(ui, &sentence(tr().pitch_title), tr().pitch_hint, snd.pitch != 0.0, rw, |ui| {
            settings_slot(ui);
                        ui.add_space(6.0);
            // значение коротко, в колонке той же ширины, что у остальных строк, — ползунок стоит ровно;
            // полностью («+3 полутона») — по наведению
            let old = ui.spacing().item_spacing.x;
            ui.spacing_mut().item_spacing.x = 2.0;
            value(ui, signed(snd.pitch), 60.0);
            let full = semitones(snd.pitch);
            slider(ui, &mut snd.pitch, -12.0..=12.0, 1.0, sw).on_hover_text(full);
            ui.spacing_mut().item_spacing.x = old;
            if reset_button(ui).clicked() {
                snd.pitch = 0.0;
            }
        });
    }

    /// Настройки эффекта под его строкой: сдвинуты вправо, слева тонкая линия.
    fn effect_settings(&mut self, ui: &mut Ui, i: usize) {
        let (rw, sw) = (434.0, 190.0);
        let top = ui.cursor().top();
        let left = ui.cursor().left();
        let detected = self.status.key();
        let snd = &mut self.s.sound;
        ui.scope(|ui| {
            ui.spacing_mut().indent = 22.0;
            ui.indent(("fx-settings", i), |ui| match i {
                2 => {
                    row(ui, tr().drive, tr().drive_desc, false, rw, |ui| {
                        settings_slot(ui);
                        ui.add_space(6.0);
                        slider_cell(ui, &mut snd.f3_drive, 0.0..=100.0, 1.0, sw, |v| format!("{v:.0}%"));
                    });
                    row(ui, tr().volume, tr().f3vol_desc, false, rw, |ui| {
                        settings_slot(ui);
                        ui.add_space(6.0);
                        slider_cell(ui, &mut snd.f3_boost, 0.0..=200.0, 1.0, sw, |v| format!("{v:.0}%"));
                    });
                }
                6 => {
                    let desc = if snd.auto_key { tr().tune_auto_desc } else { tr().tune_desc };
                    row(ui, tr().scale, desc, false, rw, |ui| {
                        if snd.auto_key {
                            // тональность, которую автотюн подобрал по голосу
                            let text = match detected {
                                Some((r, m)) => format!("{} {}", NOTES[r.min(11)], lang::mid_sentence(tr().modes[m.min(2)])),
                                None => tr().key_listening.to_string(),
                            };
                            ui.label(RichText::new(text).font(bold(14.5)).color(ACCENT_LIGHT));
                        } else {
                            egui::ComboBox::from_id_salt("mode").selected_text(tr().modes[snd.mode.min(2)]).width(130.0).show_ui(ui, |ui| {
                                for (n, name) in tr().modes.iter().enumerate() {
                                    ui.selectable_value(&mut snd.mode, n, *name);
                                }
                            });
                            egui::ComboBox::from_id_salt("root").selected_text(NOTES[snd.root]).width(64.0).show_ui(ui, |ui| {
                                for (n, name) in NOTES.iter().enumerate() {
                                    ui.selectable_value(&mut snd.root, n, *name);
                                }
                            });
                        }
                        ui.add_space(6.0);
                        segmented(ui, &mut snd.auto_key, &[(false, tr().key_manual), (true, tr().key_auto)]);
                    });
                    row(ui, tr().correction, tr().correction_desc, false, rw, |ui| {
                        settings_slot(ui);
                        ui.add_space(6.0);
                        slider_cell(ui, &mut snd.correction, 0.0..=100.0, 1.0, sw, |v| format!("{v:.0}%"));
                    });
                }
                _ => {
                    row(ui, tr().chaos_tempo, tr().chaos_tempo_desc, false, rw, |ui| {
                        settings_slot(ui);
                        ui.add_space(6.0);
                        slider_cell(ui, &mut snd.chaos_tempo, 50.0..=200.0, 5.0, sw, |v| format!("{v:.0}%"));
                    });
                    row(ui, tr().chaos_madness, tr().chaos_madness_desc, false, rw, |ui| {
                        settings_slot(ui);
                        ui.add_space(6.0);
                        slider_cell(ui, &mut snd.chaos_madness, 0.0..=100.0, 1.0, sw, |v| format!("{v:.0}%"));
                    });
                }
            });
        });
        let bottom = ui.cursor().top();
        ui.painter().line_segment([pos2(left + 8.0, top + 8.0), pos2(left + 8.0, bottom - 8.0)], Stroke::new(2.0, ACCENT_DIM));
    }

    fn pads_tab(&mut self, ui: &mut Ui) {
        let live = self.live();
        section(ui, tr().pads_title);
        subtitle(ui, tr().pads_sub);
        ui.add_space(6.0);
        self.playlist_bar(ui);
        ui.add_space(12.0);
        let mut add = false;
        let mut stop_all = false;
        ui.horizontal(|ui| {
            add = primary(ui, tr().add_sound, vec2(0.0, 34.0)).clicked();
            stop_all = secondary(ui, tr().stop_sounds).clicked();
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                slider_cell(ui, &mut self.s.pad_volume, 0.0..=150.0, 1.0, 150.0, |v| format!("{v:.0}%"));
                ui.label(RichText::new(tr().pad_volume).font(body(13.5)).color(MUTED));
            });
        });
        if add {
            let picked = pick_sounds();
            if !picked.is_empty() {
                self.add_pads(picked);
            }
        }
        if stop_all {
            if let Some(e) = &self.engine {
                let _ = e.tx.send(Cmd::StopPads);
            }
        }
        ui.add_space(10.0);
        check(ui, &mut self.s.pads_mute_mic, tr().mute_mic);
        section(ui, tr().sec_sounds);
        if self.s.pads.is_empty() {
            ui.add_space(20.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(tr().empty).font(bold(18.0)).color(TEXT));
                muted(ui, tr().empty_hint);
            });
            return;
        }
        if !live {
            notice(ui, tr().pads_need_live);
        }
        let progress: Vec<(usize, f32)> = self.status.progress.lock().map(|g| g.clone()).unwrap_or_default();
        let playing = self.status.playing.load(Ordering::Relaxed);
        let paused = self.status.paused.load(Ordering::Relaxed);
        let mut play = None;
        let mut pause = None;
        let mut remove = None;
        let mut volume_changed = false;
        let dragging = self.pad_drag;
        let mut drag_start = None;
        let mut drag_end = false;
        let mut rects: Vec<Rect> = Vec::new();
        let uses: Vec<usize> = (0..self.s.pads.len()).map(|i| self.key_uses(&self.s.pads[i].key)).collect();
        // длительность, а пока звук играет — сколько прошло из скольких
        let lengths: Vec<Option<f32>> = self.clips.iter().map(|c| c.as_ref().map(sounds::seconds)).collect();
        let elapsed = |i: usize| progress.iter().find(|(p, _)| *p == i).map(|(_, t)| *t);
        let info: Vec<String> = (0..self.s.pads.len())
            .map(|i| {
                let ext = Path::new(&self.s.pads[i].path).extension().map(|e| e.to_string_lossy().to_uppercase()).unwrap_or_default();
                match (lengths.get(i).copied().flatten(), &self.clip_errors[i]) {
                    (Some(len), _) => match elapsed(i) {
                        Some(t) => format!("{} / {} · {}", time_text(t.min(len)), time_text(len.ceil()), ext),
                        None => format!("{} · {}", time_text(len.ceil()), ext),
                    },
                    (None, Some(e)) => format!("{}: {}", tr().error, e.text()),
                    _ => tr().loading.into(),
                }
            })
            .collect();
        let pads = &mut self.s.pads;
        let waiting = self.binding;
        let mut start_bind = None;
        for i in 0..pads.len() {
            let bit = 1u64 << i.min(63);
            let state = if paused & bit != 0 {
                PadState::Paused
            } else if playing & bit != 0 {
                PadState::Playing
            } else {
                PadState::Stopped
            };
            let on = state != PadState::Stopped;
            let w = ui.available_width();
            let top = ui.cursor().top();
            // от линии до кнопок — как у строк настроек (у первой строки линия раздела уже на 4 px выше)
            ui.add_space(if i == 0 { 9.0 } else { 13.0 });
            ui.horizontal(|ui| {
                // ручка: потяни вверх или вниз, чтобы поменять порядок
                let grip = grip_handle(ui, dragging == Some(i));
                if grip.drag_started() {
                    drag_start = Some(i);
                }
                if grip.drag_stopped() {
                    drag_end = true;
                }
                grip.on_hover_text(tr().drag_hint);
                // ▶ — запустить, ⏸ — пауза, на паузе ▶ — продолжить
                if play_button(ui, state, 36.0).clicked() {
                    if state == PadState::Stopped {
                        play = Some(i);
                    } else {
                        pause = Some(i);
                    }
                }
                ui.add_space(6.0);
                ui.allocate_ui_with_layout(vec2((w - 586.0).max(140.0), 36.0), Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    // длинное имя файла — в одну строку с многоточием, полностью по наведению
                    ui.add(egui::Label::new(RichText::new(&pads[i].name).font(bold(15.5)).color(if on { ACCENT_LIGHT } else { TEXT })).truncate());
                    ui.add(egui::Label::new(RichText::new(&info[i]).font(body(12.5)).color(MUTED)).truncate());
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if remove_button(ui).clicked() {
                        remove = Some(i);
                    }
                    ui.add_space(6.0);
                    volume_changed |= slider_cell(ui, &mut pads[i].volume, 0.0..=150.0, 1.0, 170.0, |v| format!("{v:.0}%"));
                    ui.add_space(6.0);
                    if key_button(ui, &pads[i].key, uses[i] > 1, waiting == Some(BindTarget::Pad(i))).clicked() {
                        start_bind = Some(BindTarget::Pad(i));
                    }
                });
            });
            ui.add_space(13.0 - ui.spacing().item_spacing.y);
            rects.push(Rect::from_x_y_ranges(ui.max_rect().x_range(), top..=ui.cursor().top()));
            let r = ui.available_rect_before_wrap();
            ui.painter().line_segment([pos2(r.left(), r.top()), pos2(r.right(), r.top())], Stroke::new(1.0, LINE));
            // ход звука — по линии под строкой
            if let (Some(t), Some(Some(len))) = (elapsed(i), lengths.get(i)) {
                let x = r.left() + r.width() * (t / len.max(0.01)).clamp(0.0, 1.0);
                ui.painter().line_segment([pos2(r.left(), r.top()), pos2(x, r.top())], Stroke::new(2.0, ACCENT_LIGHT));
            }
        }
        if let Some(i) = drag_start {
            self.pad_drag = Some(i);
        }
        if let Some(from) = self.pad_drag {
            // куда встанет звук: строка под курсором
            let y = ui.ctx().pointer_interact_pos().map(|p| p.y);
            let to = y.map_or(from, |y| rects.iter().position(|r| y < r.bottom()).unwrap_or(rects.len().saturating_sub(1)));
            if to != from && to < rects.len() {
                let ly = if to > from { rects[to].bottom() } else { rects[to].top() };
                ui.painter().line_segment([pos2(rects[to].left(), ly), pos2(rects[to].right(), ly)], Stroke::new(2.5, ACCENT_LIGHT));
            }
            // у курсора — название перетаскиваемого звука
            if let (Some(pos), Some(pad)) = (ui.ctx().pointer_interact_pos(), self.s.pads.get(from)) {
                let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("pad-ghost")));
                let galley = painter.layout_no_wrap(pad.name.clone(), bold(14.0), TEXT);
                let r = Rect::from_min_size(pos + vec2(14.0, -16.0), galley.size() + vec2(20.0, 12.0));
                painter.rect_filled(r, CornerRadius::same(8), NAV_SEL);
                painter.rect_stroke(r, CornerRadius::same(8), Stroke::new(1.0, ACCENT), StrokeKind::Inside);
                painter.galley(r.min + vec2(10.0, 6.0), galley, TEXT);
            }
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
            ui.ctx().request_repaint();
            if drag_end {
                self.pad_drag = None;
                if to != from {
                    self.move_pad(from, to);
                }
            }
        }
        if let Some(t) = start_bind {
            self.begin_bind(t);
        }
        if volume_changed {
            self.send_pads();
        }
        if let Some(i) = play {
            self.play_pad(i);
        }
        if let Some(i) = pause {
            self.pause_pad(i);
        }
        if let Some(i) = remove {
            self.remove_pad(i);
        }
    }

    /// Плейлисты: кнопки-переключатели, «+ плейлист», у открытого — переименовать и удалить.
    fn playlist_bar(&mut self, ui: &mut Ui) {
        let mut switch = None;
        let mut add = false;
        let mut rename = false;
        let mut delete = false;
        let mut finish: Option<bool> = None;
        let cur = self.s.playlist;
        let current_len = self.s.pads.len();
        let several = self.s.playlists.len() > 1;
        let confirm = self.confirm_playlist_delete;
        let focus = std::mem::take(&mut self.rename_focus);
        let renaming = &mut self.renaming;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for (i, pl) in self.s.playlists.iter().enumerate() {
                if i == cur {
                    if let Some(buf) = renaming.as_mut() {
                        let r = ui.add(egui::TextEdit::singleline(buf).font(body(14.0)).desired_width(190.0).margin(Margin::symmetric(10, 7)));
                        if focus {
                            r.request_focus();
                        }
                        if r.lost_focus() {
                            finish = Some(!ui.input(|i| i.key_pressed(egui::Key::Escape)));
                        }
                        continue;
                    }
                }
                let count = if i == cur { current_len } else { pl.pads.len() };
                if playlist_chip(ui, &pl.name, count, i == cur).clicked() {
                    switch = Some(i);
                }
            }
            if ghost_button(ui, tr().playlist_add).clicked() {
                add = true;
            }
            if renaming.is_none() {
                ui.add_space(4.0);
                if edit_button(ui).on_hover_text(tr().playlist_rename).clicked() {
                    rename = true;
                }
                if several {
                    if confirm {
                        if ui.add(egui::Button::new(RichText::new(tr().sure).font(bold(13.0)).color(RED)).fill(FIELD).corner_radius(8).min_size(vec2(0.0, 30.0))).clicked() {
                            delete = true;
                        }
                    } else if remove_button(ui).on_hover_text(tr().playlist_delete).clicked() {
                        delete = true;
                    }
                }
            }
        });
        if let Some(apply) = finish {
            let name = self.renaming.take().unwrap_or_default().trim().to_string();
            if apply && !name.is_empty() {
                self.s.playlists[cur].name = name;
            }
        }
        if rename {
            self.renaming = Some(self.s.playlists[cur].name.clone());
            self.rename_focus = true;
        }
        if delete {
            if self.confirm_playlist_delete {
                self.delete_playlist();
            } else {
                self.confirm_playlist_delete = true;
            }
        }
        if let Some(i) = switch {
            self.switch_playlist(i);
        }
        if add {
            self.add_playlist();
        }
    }

    fn saves_tab(&mut self, ui: &mut Ui) {
        section(ui, tr().saves_title);
        subtitle(ui, tr().saves_sub);
        let mut save_now = false;
        let name = &mut self.preset_name;
        row(ui, &sentence(tr().new_save), tr().save_note, false, 470.0, |ui| {
            save_now = primary(ui, tr().save_current, vec2(0.0, 34.0)).clicked();
            let edit = egui::TextEdit::singleline(name).hint_text(tr().save_placeholder).font(body(14.5)).desired_width(250.0).margin(Margin::symmetric(10, 7));
            let r = ui.add(edit);
            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                save_now = true;
            }
        });
        if save_now {
            let name = self.preset_name.trim().to_string();
            if name.is_empty() {
                self.toast(tr().need_name, true);
            } else if let Some(p) = self.s.presets.iter_mut().find(|p| p.name == name) {
                p.sound = self.s.sound.clone();
                self.toast(fill(tr().save_updated, &[&name]), false);
            } else {
                self.s.presets.push(Preset { name: name.clone(), sound: self.s.sound.clone() });
                self.toast(fill(tr().save_saved, &[&name]), false);
                self.preset_name.clear();
            }
        }
        section(ui, tr().my_saves);
        let mut load = None;
        let mut overwrite = None;
        let mut delete = None;
        if self.s.presets.is_empty() {
            ui.add_space(14.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(tr().no_saves).font(bold(18.0)).color(TEXT));
                muted(ui, tr().no_saves_hint);
            });
        }
        let confirm = self.confirm_delete;
        for (i, p) in self.s.presets.iter().enumerate() {
            let s = &p.sound;
            let summary = format!(
                "{} {:.0} {} · {} {} · {}",
                tr().fragment_word,
                s.fragment_ms,
                tr().ms,
                NOTES[s.root.min(11)],
                lang::mid_sentence(tr().modes[s.mode.min(2)]),
                if s.latch { tr().latch_word } else { tr().hold_word }
            );
            row(ui, &p.name, &summary, false, 420.0, |ui| {
                let label = if confirm == Some(i) { tr().sure } else { tr().delete };
                if ui.add(egui::Button::new(RichText::new(label).font(bold(13.5)).color(RED)).fill(FIELD).corner_radius(8).min_size(vec2(0.0, 32.0))).clicked() {
                    delete = Some(i);
                }
                if secondary(ui, tr().overwrite).clicked() {
                    overwrite = Some(i);
                }
                if primary(ui, tr().load, vec2(0.0, 32.0)).clicked() {
                    load = Some(i);
                }
            });
        }
        if let Some(i) = load {
            self.s.sound = self.s.presets[i].sound.clone();
            self.s.sound.fix();
            self.toast(fill(tr().save_loaded, &[&self.s.presets[i].name]), false);
        }
        if let Some(i) = overwrite {
            self.s.presets[i].sound = self.s.sound.clone();
            self.toast(fill(tr().save_overwritten, &[&self.s.presets[i].name]), false);
        }
        if let Some(i) = delete {
            if self.confirm_delete == Some(i) {
                let name = self.s.presets.remove(i).name;
                self.toast(fill(tr().save_deleted, &[&name]), false);
                self.confirm_delete = None;
            } else {
                self.confirm_delete = Some(i);
            }
        }
        section(ui, tr().where_title);
        let path = crate::settings::path().display().to_string();
        row_line(ui, tr().settings_file, &path, 200.0, |ui| {
            if secondary(ui, tr().open_folder).clicked() {
                open_folder(&crate::settings::folder());
            }
        });
    }

    fn devices_tab(&mut self, ui: &mut Ui) {
        let live = self.live();
        let mut refresh = false;
        section_with(ui, tr().dev_title, |ui| {
            refresh = secondary(ui, tr().refresh).clicked();
        });
        if live {
            let rate = self.status.rate.load(Ordering::Relaxed);
            subtitle(ui, &format!("{} {}", tr().dev_sub, fill(tr().live_rate, &[&rate.to_string()])));
        } else {
            subtitle(ui, tr().dev_sub);
        }
        let inputs = self.inputs.clone();
        let outputs = self.outputs.clone();
        let rw = 430.0;
        for i in 0..3 {
            let s = &mut self.s;
            let (title_text, list, value, hint) = match i {
                0 => (tr().mic_title, &inputs, &mut s.input, tr().mic_hint),
                1 => (tr().out_title, &outputs, &mut s.output, tr().out_hint),
                _ => (tr().mon_title, &outputs, &mut s.monitor, tr().mon_hint),
            };
            let missing = value.as_ref().is_some_and(|v| !list.iter().any(|d| &d.name == v));
            let desc = if missing { tr().not_connected } else { hint };
            row(ui, &sentence(title_text), desc, false, rw, |ui| {
                // микрофон и выход меняются без эфира; наушники для прослушивания — в любой момент
                ui.add_enabled_ui(!live || i == 2, |ui| {
                    let current = value.clone().unwrap_or_else(|| tr().default_dev.into());
                    egui::ComboBox::from_id_salt(("dev", i)).selected_text(RichText::new(current).font(body(14.0))).width(if i == 2 { 270.0 } else { 400.0 }).show_ui(ui, |ui| {
                        if ui.selectable_label(value.is_none(), tr().default_dev).clicked() {
                            *value = None;
                        }
                        for d in list.iter() {
                            if ui.selectable_label(value.as_deref() == Some(d.name.as_str()), &d.name).clicked() {
                                *value = Some(d.name.clone());
                            }
                        }
                    });
                });
                if i == 2 {
                    segmented(ui, &mut s.monitor_on, &[(false, tr().off_short), (true, tr().on)]);
                }
            });
            if i == 1 {
                let s = &mut self.s;
                row(ui, tr().on_air_volume, tr().out_vol_desc, false, rw, |ui| {
                    slider_cell(ui, &mut s.out_volume, 0.0..=200.0, 1.0, 180.0, |v| format!("{v:.0}%"));
                });
            }
        }
        let s = &mut self.s;
        row(ui, tr().to_ears, tr().ears_desc, false, rw, |ui| {
            slider_cell(ui, &mut s.monitor_volume, 0.0..=150.0, 1.0, 180.0, |v| format!("{v:.0}%"));
        });
        if refresh {
            let (i, o) = audio::devices();
            self.inputs = i;
            self.outputs = o;
            self.toast(if self.has_cable() { tr().refreshed_cable } else { tr().refreshed }, false);
        }
        let cable = self.has_cable();
        section(ui, "VB-CABLE");
        let mut open = false;
        row(ui, &sentence(if cable { tr().cable_found_title } else { tr().cable_missing_title }), if cable { tr().cable_found_hint } else { tr().cable_missing_hint }, !cable, rw, |ui| {
            open = if cable { secondary(ui, tr().cable_site).clicked() } else { primary(ui, tr().cable_download, vec2(0.0, 34.0)).clicked() };
            let (rect, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
            ui.painter().circle_filled(rect.center(), 5.0, if cable { GREEN } else { ACCENT_LIGHT });
        });
        if open {
            ui.ctx().open_url(egui::OpenUrl::new_tab(VB_URL));
        }
        section(ui, tr().sec_setup);
        for (n, (t, d)) in tr().steps.iter().enumerate() {
            row(ui, &format!("{}. {}", n + 1, t), d, false, 10.0, |_| {});
        }
    }

    fn about_tab(&mut self, ui: &mut Ui) {
        ui.add_space(14.0);
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32();
        // под логотипом: название, «by txmui», ссылки — остальная высота у логотипа, прокрутки нет
        let title_h = ui.painter().layout_no_wrap("YTPMic".into(), title(46.0), TEXT).size().y;
        let by_h = ui.painter().layout_no_wrap("by txmui".into(), bold(18.0), TEXT).size().y;
        let below = 4.0 + title_h + by_h + 12.0 + 40.0 + 5.0 * ui.spacing().item_spacing.y + 18.0;
        let h = (ui.available_height() - below).clamp(140.0, 470.0);
        let mut err = None;
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click_and_drag());
        self.spin.update(&resp, dt);
        // в Windows «рука-захват» — это стрелки перемещения; обычная рука понятнее
        if resp.dragged() || resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let pose = self.spin.pose();
        let time = ui.input(|i| i.time) as f32;
        let slot = self.spin.gl.clone();
        let panel_rgb = [PANEL.r() as f32 / 255.0, PANEL.g() as f32 / 255.0, PANEL.b() as f32 / 255.0];
        let cb = eframe::egui_glow::CallbackFn::new(move |info, painter| {
            let Ok(mut slot) = slot.lock() else { return };
            if slot.is_none() {
                *slot = Some(LogoGl::new(painter.gl()));
            }
            if let Some(Ok(logo)) = slot.as_mut() {
                if let Err(e) = logo.paint(painter.gl(), &info, &pose, time, panel_rgb) {
                    *slot = Some(Err(e));
                }
            }
        });
        ui.painter().add(egui::PaintCallback { rect, callback: Arc::new(cb) });
        if let Ok(slot) = self.spin.gl.lock() {
            if let Some(Err(e)) = slot.as_ref() {
                err = Some(e.clone());
            }
        }
        ui.vertical_centered(|ui| {
            ui.add_space(4.0);
            ui.label(RichText::new("YTPMic v0.8.4").font(title(46.0)).color(TEXT));
            ui.label(RichText::new("by txmui").font(bold(18.0)).color(ACCENT_LIGHT));
        });
        // ссылки на профили автора
        let icons = self.link_icons.get_or_insert_with(|| {
            let load = |name: &str, mask: &[u8]| {
                let rgba: Vec<u8> = mask.iter().flat_map(|&a| [255, 255, 255, a]).collect();
                let image = egui::ColorImage::from_rgba_unmultiplied([96, 96], &rgba);
                let options = egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR };
                ui.ctx().load_texture(name, image, options)
            };
            [
                load("link-github", include_bytes!("../assets/icons/github.a8")),
                load("link-telegram", include_bytes!("../assets/icons/telegram.a8")),
                load("link-discord", include_bytes!("../assets/icons/discord.a8")),
            ]
        });
        ui.add_space(12.0);
        let widths: Vec<f32> = LINKS.iter().map(|l| link_width(ui, l.0)).collect();
        let total = widths.iter().sum::<f32>() + 12.0 * (LINKS.len() - 1) as f32;
        let mut open = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            ui.add_space(((ui.available_width() - total) / 2.0).max(0.0));
            for (n, l) in LINKS.iter().enumerate() {
                if link_pill(ui, &icons[n], l, widths[n]).clicked() {
                    open = Some(l.2);
                }
            }
        });
        if let Some(url) = open {
            ui.ctx().open_url(egui::OpenUrl::new_tab(url));
        }
        if let Some(e) = err {
            ui.add_space(8.0);
            ui.label(RichText::new(fill(tr().gl_error, &[&e])).font(body(13.0)).color(RED));
        }
        ui.ctx().request_repaint();
    }

    fn vb_modal(&mut self, ctx: &egui::Context) {
        if !self.show_vb {
            return;
        }
        let mut close = false;
        let mut refresh = false;
        let frame = Frame::new().fill(PANEL).stroke(Stroke::new(1.0, LINE)).corner_radius(14).inner_margin(Margin::same(26));
        let resp = egui::Modal::new(egui::Id::unique("vb")).frame(frame).backdrop_color(Color32::from_black_alpha(170)).show(ctx, |ui| {
            ui.set_width(500.0);
            ui.label(RichText::new(tr().vb_title).font(bold(24.0)).color(ACCENT_LIGHT));
            ui.add_space(4.0);
            ui.add(egui::Label::new(RichText::new(tr().vb_text).font(body(14.5)).color(TEXT)).wrap());
            ui.add_space(6.0);
            muted(ui, tr().vb_step1);
            muted(ui, tr().vb_step2);
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if primary(ui, tr().cable_download, vec2(0.0, 36.0)).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(VB_URL));
                }
                if secondary(ui, tr().vb_installed).clicked() {
                    refresh = true;
                }
                if secondary(ui, tr().later).clicked() {
                    close = true;
                }
            });
            ui.add_space(8.0);
            check(ui, &mut self.s.vbcable_dont_remind, tr().dont_remind);
        });
        if refresh {
            let (i, o) = audio::devices();
            self.inputs = i;
            self.outputs = o;
            if self.has_cable() {
                close = true;
                self.toast(tr().vb_found, false);
            } else {
                self.toast(tr().vb_not_yet, true);
            }
        }
        if close || resp.should_close() {
            self.show_vb = false;
        }
    }

    fn show_toasts(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        self.toasts.retain(|t| t.until > now);
        if self.toasts.is_empty() {
            return;
        }
        egui::Area::new(egui::Id::unique("toasts")).anchor(Align2::RIGHT_BOTTOM, vec2(-24.0, -86.0)).order(egui::Order::Tooltip).show(ctx, |ui| {
            for t in self.toasts.iter().rev().take(4) {
                Frame::new()
                    .fill(if t.error { Color32::from_rgb(0x3a, 0x18, 0x1a) } else { NAV_SEL })
                    .stroke(Stroke::new(1.0, if t.error { RED } else { ACCENT }))
                    .corner_radius(10)
                    .inner_margin(Margin::symmetric(16, 10))
                    .show(ui, |ui| {
                        ui.set_max_width(420.0);
                        ui.label(RichText::new(&t.text).font(body(14.0)).color(TEXT));
                    });
                ui.add_space(6.0);
            }
        });
    }

    /// Снимок окна для проверки оформления (только в тестовой сборке).
    fn take_shot(&mut self, ctx: &egui::Context) {
        let Some((path, frames)) = self.shot.as_mut() else { return };
        *frames += 1;
        // Снимок через ~1,5 с после запуска: эффекты успевают включиться, шкалы — ожить.
        if *frames >= 20 && *frames < 1_000_000 && self.started.map_or(*frames > 60, |t| t.elapsed() > Duration::from_millis(1500)) {
            *frames = 1_000_000;
            let path = path.clone();
            let ctx2 = ctx.clone();
            ctx.request_screenshot(move |image| {
                save_png(&path, &image);
                ctx2.send_viewport_cmd(egui::ViewportCommand::Close);
            });
        }
        ctx.request_repaint();
    }
}

#[cfg(windows)]
fn pick_sounds() -> Vec<PathBuf> {
    rfd::FileDialog::new()
        .set_title(tr().sounds_dialog)
        .add_filter(tr().sounds_filter, &sounds::EXTENSIONS)
        .pick_files()
        .unwrap_or_default()
}

#[cfg(not(windows))]
fn pick_sounds() -> Vec<PathBuf> {
    Vec::new()
}

fn open_folder(dir: &Path) {
    let _ = std::fs::create_dir_all(dir);
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer").arg(dir).spawn();
    #[cfg(not(windows))]
    let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
}

#[cfg(feature = "image")]
fn save_png(path: &Path, image: &egui::ColorImage) {
    let [w, h] = image.resolution();
    let mut buf = Vec::with_capacity(w * h * 4);
    for p in image.pixels() {
        buf.extend_from_slice(&p.to_array());
    }
    if let Some(img) = image::RgbaImage::from_raw(w as u32, h as u32, buf) {
        let _ = img.save(path);
    }
}

#[cfg(not(feature = "image"))]
fn save_png(_path: &Path, _image: &egui::ColorImage) {}

#[cfg(test)]
mod tests {
    use super::*;

    /// Область нажатия «×» у звука: прежняя кнопка без рамки (без отступов) и новая 28×28.
    #[test]
    fn remove_button_is_28px() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let (mut old, mut new) = (egui::Vec2::ZERO, egui::Vec2::ZERO);
        for _ in 0..2 {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                old = ui.add(egui::Button::new(RichText::new("×").font(body(22.0)).color(MUTED)).fill(Color32::TRANSPARENT).frame(false)).rect.size();
                new = remove_button(ui).rect.size();
            });
            // текстуры шрифтов в тесте никуда не отдаются
            out.textures_delta.clear();
        }
        eprintln!("прежняя «×»: {:.1}×{:.1}, новая: {:.1}×{:.1}", old.x, old.y, new.x, new.y);
        assert!(old.x < 28.0 || old.y < 28.0, "прежняя кнопка была не меньше 28×28: {old:?}");
        assert_eq!(new, vec2(28.0, 28.0));
    }
}
