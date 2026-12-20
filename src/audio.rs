//! Звук только через MME (waveIn/waveOut), как в Discord и OBS. Имена MME обрезаны Windows
//! до 31 символа, поэтому полные имена берём из списка устройств Windows и сопоставляем по началу.
//! Вне Windows — тестовый движок без звуковой карты (для проверки окна и эффектов).

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use crate::dsp::{Clip, Mix, Params};
use crate::keys::Shared;
use crate::lang::{fill, tr};

/// Почему эфир не запустился.
#[derive(Debug, Clone)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum StartError {
    Mic(u32),
    Out(u32),
    Other(String),
}

impl StartError {
    pub fn text(&self) -> String {
        match self {
            StartError::Mic(c) => fill(tr().err_mic_open, &[&c.to_string()]),
            StartError::Out(c) => fill(tr().err_out_open, &[&c.to_string()]),
            StartError::Other(s) => fill(tr().err_start, &[s]),
        }
    }
}

/// Предупреждения во время эфира.
#[derive(Debug, Clone, Copy)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum Notice {
    MicSilent,
    Monitor(u32),
}

impl Notice {
    pub fn text(self) -> String {
        match self {
            Notice::MicSilent => tr().err_mic_silent.to_string(),
            Notice::Monitor(c) => fill(tr().err_mon_open, &[&c.to_string()]),
        }
    }
}

pub enum Cmd {
    PlayPad(usize),
    /// Пауза звука кнопки; повторно — продолжить.
    PausePad(usize),
    /// Звук переставили в списке (откуда, куда).
    MovePad(usize, usize),
    StopPads,
    SetPads(Vec<Option<(Clip, f32)>>),
    /// «Слышать себя»: открыть второй выход (номер MME) или закрыть его (`None`).
    SetMonitor(Option<u32>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    /// Номер MME.
    pub id: u32,
    pub name: String,
}

/// Устройство Windows по умолчанию (WAVE_MAPPER).
pub const DEFAULT_ID: u32 = u32::MAX;

/// Что звук сообщает окну.
pub struct Status {
    level_in: AtomicU32,
    level_out: AtomicU32,
    pub chaos_part: AtomicU32,
    pub playing: AtomicU64,
    pub paused: AtomicU64,
    /// Тональность, которую подобрал автотюн «Авто»: тоника·4 + лад + 1, 0 — ещё не подобрал.
    pub key: AtomicU32,
    pub error: Mutex<Option<Notice>>,
    pub rate: AtomicU32,
    /// Сколько секунд проиграл каждый звук саундборда (номер, секунды).
    pub progress: Mutex<Vec<(usize, f32)>>,
}

impl Status {
    pub fn new() -> Self {
        Self {
            level_in: AtomicU32::new(0),
            level_out: AtomicU32::new(0),
            chaos_part: AtomicU32::new(0),
            playing: AtomicU64::new(0),
            paused: AtomicU64::new(0),
            key: AtomicU32::new(0),
            error: Mutex::new(None),
            rate: AtomicU32::new(0),
            progress: Mutex::new(Vec::new()),
        }
    }

    pub fn levels(&self) -> (f32, f32) {
        (f32::from_bits(self.level_in.load(Ordering::Relaxed)), f32::from_bits(self.level_out.load(Ordering::Relaxed)))
    }

    fn publish(&self, mix: &Mix, out_gain: f32) {
        self.level_in.store(mix.level_in.to_bits(), Ordering::Relaxed);
        self.level_out.store((mix.level_out * out_gain).min(1.0).to_bits(), Ordering::Relaxed);
        self.chaos_part.store(mix.chaos.current as u32, Ordering::Relaxed);
        let bits = |pads: Vec<usize>| pads.into_iter().filter(|&p| p < 64).fold(0u64, |b, p| b | 1 << p);
        self.playing.store(bits(mix.playing_pads()), Ordering::Relaxed);
        self.paused.store(bits(mix.paused_pads()), Ordering::Relaxed);
        self.key.store(mix.keys.key.map_or(0, |(r, m)| (r * 4 + m + 1) as u32), Ordering::Relaxed);
        // звуковой поток не ждёт окно: занято — обновится в следующий раз
        if let Ok(mut g) = self.progress.try_lock() {
            *g = mix.pad_progress();
        }
    }

    /// Найденная тональность (тоника, лад) или `None`.
    pub fn key(&self) -> Option<(usize, usize)> {
        match self.key.load(Ordering::Relaxed) {
            0 => None,
            k => Some((((k - 1) / 4) as usize, ((k - 1) % 4) as usize)),
        }
    }

    fn clear(&self) {
        self.level_in.store(0, Ordering::Relaxed);
        self.level_out.store(0, Ordering::Relaxed);
        self.chaos_part.store(0, Ordering::Relaxed);
        self.playing.store(0, Ordering::Relaxed);
        self.paused.store(0, Ordering::Relaxed);
        if let Ok(mut g) = self.progress.lock() {
            g.clear();
        }
    }
}

/// Полные имена вместо обрезанных: сначала точное совпадение, потом по началу строки.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn match_names(mme: Vec<String>, full: &[String]) -> Vec<String> {
    let mut used = vec![false; full.len()];
    mme.into_iter()
        .map(|m| {
            let short = m.trim_end();
            let found = full
                .iter()
                .enumerate()
                .position(|(i, f)| !used[i] && f == short)
                .or_else(|| full.iter().enumerate().position(|(i, f)| !used[i] && !short.is_empty() && f.starts_with(short)));
            match found {
                Some(i) => {
                    used[i] = true;
                    full[i].clone()
                }
                None => m,
            }
        })
        .collect()
}

/// Микрофоны и выходы MME (без «по умолчанию»).
pub fn devices() -> (Vec<Device>, Vec<Device>) {
    imp::devices()
}

/// Обработка в отдельном потоке: микрофон → эффекты → выход.
pub struct Engine {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    pub tx: Sender<Cmd>,
}

impl Engine {
    pub fn start(
        input: u32,
        output: u32,
        monitor: Option<u32>,
        shared: Arc<Shared>,
        params: Arc<Mutex<Params>>,
        status: Arc<Status>,
        pads: Vec<Option<(Clip, f32)>>,
    ) -> Result<Engine, StartError> {
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = tx.send(Cmd::SetPads(pads));
        let _ = tx.send(Cmd::SetMonitor(monitor));
        let stop = Arc::new(AtomicBool::new(false));
        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<u32, StartError>>();
        let flag = stop.clone();
        let st = status.clone();
        let thread = std::thread::Builder::new()
            .name("звук".into())
            .spawn(move || {
                imp::run(input, output, shared, params, st.clone(), rx, flag, ready_tx);
                st.clear();
            })
            .map_err(|e| StartError::Other(e.to_string()))?;
        match ready_rx.recv() {
            Ok(Ok(rate)) => {
                status.rate.store(rate, Ordering::Relaxed);
                *status.error.lock().unwrap() = None;
                Ok(Engine { stop, thread: Some(thread), tx })
            }
            Ok(Err(e)) => {
                let _ = thread.join();
                Err(e)
            }
            Err(_) => {
                let _ = thread.join();
                Err(StartError::Other("thread".into()))
            }
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Команды смесителю; возвращает новый выход прослушивания, если команда про него.
fn handle(cmd: Cmd, mix: &mut Mix) -> Option<Option<u32>> {
    match cmd {
        Cmd::PlayPad(i) => mix.play_pad(i),
        Cmd::PausePad(i) => mix.pause_pad(i),
        Cmd::MovePad(a, b) => mix.move_pad(a, b),
        Cmd::StopPads => mix.stop_pads(),
        Cmd::SetPads(p) => mix.set_pads(p),
        Cmd::SetMonitor(m) => return Some(m),
    }
    None
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::mem::size_of;
    use std::ptr::{addr_of, addr_of_mut};
    use std::time::{Duration, Instant};
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Media::Audio::*;
    use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
    use windows::core::{PCWSTR, PSTR};

    fn wide(name: &[u16; 32]) -> String {
        let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
        String::from_utf16_lossy(&name[..end])
    }

    fn mme_names() -> (Vec<String>, Vec<String>) {
        unsafe {
            let ins = (0..waveInGetNumDevs())
                .map(|i| {
                    let mut caps = WAVEINCAPSW::default();
                    if waveInGetDevCapsW(i as usize, &mut caps, size_of::<WAVEINCAPSW>() as u32) == 0 {
                        let n = caps.szPname;
                        wide(&n)
                    } else {
                        format!("MME {}", i + 1)
                    }
                })
                .collect();
            let outs = (0..waveOutGetNumDevs())
                .map(|i| {
                    let mut caps = WAVEOUTCAPSW::default();
                    if waveOutGetDevCapsW(i as usize, &mut caps, size_of::<WAVEOUTCAPSW>() as u32) == 0 {
                        let n = caps.szPname;
                        wide(&n)
                    } else {
                        format!("MME {}", i + 1)
                    }
                })
                .collect();
            (ins, outs)
        }
    }

    /// Полные имена активных устройств из Windows (в отдельном потоке со своим COM).
    fn endpoint_names() -> (Vec<String>, Vec<String>) {
        std::thread::spawn(|| unsafe {
            use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
            use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
            use windows::Win32::System::Com::*;
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let list = |flow: EDataFlow| -> Vec<String> {
                let mut out = Vec::new();
                let Ok(en) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) else { return out };
                let Ok(col) = en.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE) else { return out };
                for i in 0..col.GetCount().unwrap_or(0) {
                    let Ok(dev) = col.Item(i) else { continue };
                    let Ok(store) = dev.OpenPropertyStore(STGM_READ) else { continue };
                    let Ok(value) = store.GetValue(&PKEY_Device_FriendlyName) else { continue };
                    if let Ok(s) = PropVariantToStringAlloc(&value) {
                        out.push(s.to_string().unwrap_or_default());
                        CoTaskMemFree(Some(s.0 as _));
                    }
                }
                out
            };
            let r = (list(eCapture), list(eRender));
            CoUninitialize();
            r
        })
        .join()
        .unwrap_or_default()
    }

    pub fn devices() -> (Vec<Device>, Vec<Device>) {
        let (ins, outs) = mme_names();
        let (full_in, full_out) = endpoint_names();
        let ins = match_names(ins, &full_in);
        let outs = match_names(outs, &full_out);
        let wrap = |v: Vec<String>| v.into_iter().enumerate().map(|(i, name)| Device { id: i as u32, name }).collect();
        (wrap(ins), wrap(outs))
    }

    /// Заголовок буфера MME: выровнен, чтобы флаги, которые пишет Windows, читались целиком.
    #[repr(C, align(16))]
    struct Hdr(WAVEHDR);

    fn flags(h: &Hdr) -> u32 {
        unsafe { std::ptr::read_volatile(addr_of!(h.0.dwFlags)) }
    }

    fn format(rate: u32, channels: u16) -> WAVEFORMATEX {
        WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: channels,
            nSamplesPerSec: rate,
            nAvgBytesPerSec: rate * channels as u32 * 2,
            nBlockAlign: channels * 2,
            wBitsPerSample: 16,
            cbSize: 0,
        }
    }

    const IN_BUFS: usize = 8;
    const OUT_BUFS: usize = 8;
    /// Сколько блоков по 10 мс держим в очереди выхода: больше — отбрасываем, чтобы задержка не росла.
    const OUT_MAX_QUEUED: usize = 5;
    const HDR: u32 = size_of::<WAVEHDR>() as u32;

    /// Выход MME (эфир или «слышать себя»): очередь блоков по 10 мс, стерео или моно.
    struct Out {
        hwo: HWAVEOUT,
        ch: usize,
        data: Vec<Vec<i16>>,
        hdr: Vec<Hdr>,
        next: usize,
    }

    impl Out {
        fn open(id: u32, rate: u32, block: usize) -> Result<Out, u32> {
            let mut err = 0;
            for ch in [2u16, 1] {
                let mut hwo = HWAVEOUT::default();
                let f = format(rate, ch);
                let e = unsafe { waveOutOpen(Some(&mut hwo as *mut HWAVEOUT), id, &f, None, None, CALLBACK_NULL) };
                if e != 0 {
                    err = e;
                    continue;
                }
                let ch = ch as usize;
                let mut data: Vec<Vec<i16>> = (0..OUT_BUFS).map(|_| vec![0i16; block * ch]).collect();
                let mut hdr: Vec<Hdr> = data
                    .iter_mut()
                    .map(|d| Hdr(WAVEHDR { lpData: PSTR(d.as_mut_ptr() as *mut u8), dwBufferLength: (d.len() * 2) as u32, ..Default::default() }))
                    .collect();
                for h in hdr.iter_mut() {
                    unsafe { waveOutPrepareHeader(hwo, addr_of_mut!(h.0), HDR) };
                }
                let mut out = Out { hwo, ch, data, hdr, next: 0 };
                // Небольшая подушка тишины, чтобы не было щелчков в первые миллисекунды.
                out.send();
                out.send();
                return Ok(out);
            }
            Err(err)
        }

        fn send(&mut self) {
            unsafe { waveOutWrite(self.hwo, addr_of_mut!(self.hdr[self.next].0), HDR) };
            self.next = (self.next + 1) % OUT_BUFS;
        }

        fn write(&mut self, x: &[f32], gain: f32) {
            let queued = self.hdr.iter().filter(|h| flags(h) & WHDR_INQUEUE != 0).count();
            if queued >= OUT_MAX_QUEUED || flags(&self.hdr[self.next]) & WHDR_INQUEUE != 0 {
                return;
            }
            let ch = self.ch;
            let buf = &mut self.data[self.next];
            for (i, v) in x.iter().enumerate() {
                let s = ((v * gain).clamp(-1.0, 1.0) * 32767.0) as i16;
                for c in 0..ch {
                    buf[i * ch + c] = s;
                }
            }
            self.send();
        }
    }

    impl Drop for Out {
        fn drop(&mut self) {
            unsafe {
                waveOutReset(self.hwo);
                for h in self.hdr.iter_mut() {
                    waveOutUnprepareHeader(self.hwo, addr_of_mut!(h.0), HDR);
                }
                waveOutClose(self.hwo);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn run(
        input: u32,
        output: u32,
        shared: Arc<Shared>,
        params: Arc<Mutex<Params>>,
        status: Arc<Status>,
        rx: Receiver<Cmd>,
        stop: Arc<AtomicBool>,
        ready: Sender<Result<u32, StartError>>,
    ) {
        unsafe {
            let event: HANDLE = match CreateEventW(None, false, false, PCWSTR::null()) {
                Ok(e) => e,
                Err(e) => {
                    let _ = ready.send(Err(StartError::Other(e.to_string())));
                    return;
                }
            };
            let mut hwi = HWAVEIN::default();
            let mut rate = 0;
            let mut out = None;
            let mut last_err = StartError::Other(String::new());
            for r in [48000u32, 44100] {
                let fin = format(r, 1);
                let e = waveInOpen(Some(&mut hwi as *mut HWAVEIN), input, &fin, Some(event.0 as usize), None, CALLBACK_EVENT);
                if e != 0 {
                    last_err = StartError::Mic(e);
                    continue;
                }
                match Out::open(output, r, (r / 100) as usize) {
                    Ok(o) => {
                        out = Some(o);
                        rate = r;
                        break;
                    }
                    Err(e) => {
                        last_err = StartError::Out(e);
                        waveInClose(hwi);
                    }
                }
            }
            let Some(mut out) = out else {
                let _ = CloseHandle(event);
                let _ = ready.send(Err(last_err));
                return;
            };
            let block = (rate / 100) as usize;
            let mut in_data: Vec<Vec<i16>> = (0..IN_BUFS).map(|_| vec![0i16; block]).collect();
            let mut in_hdr: Vec<Hdr> = in_data
                .iter_mut()
                .map(|d| Hdr(WAVEHDR { lpData: PSTR(d.as_mut_ptr() as *mut u8), dwBufferLength: (block * 2) as u32, ..Default::default() }))
                .collect();
            for h in in_hdr.iter_mut() {
                waveInPrepareHeader(hwi, addr_of_mut!(h.0), HDR);
                waveInAddBuffer(hwi, addr_of_mut!(h.0), HDR);
            }
            waveInStart(hwi);
            let _ = ready.send(Ok(rate));

            let mut monitor: Option<Out> = None;
            let mut mix = Mix::new(rate as usize);
            let mut p = params.lock().map(|g| g.clone()).unwrap_or_default();
            let mut x = vec![0.0f32; block];
            let mut next_in = 0usize;
            let mut last_input = Instant::now();
            let mut warned = false;
            while !stop.load(Ordering::Relaxed) {
                let _ = WaitForSingleObject(event, 30);
                while let Ok(cmd) = rx.try_recv() {
                    if let Some(m) = handle(cmd, &mut mix) {
                        monitor = None;
                        if let Some(id) = m {
                            match Out::open(id, rate, block) {
                                Ok(o) => monitor = Some(o),
                                Err(e) => {
                                    *status.error.lock().unwrap() = Some(Notice::Monitor(e))
                                }
                            }
                        }
                    }
                }
                while flags(&in_hdr[next_in]) & WHDR_DONE != 0 {
                    let h = &mut in_hdr[next_in];
                    let got = (h.0.dwBytesRecorded as usize / 2).min(block);
                    for (dst, src) in x.iter_mut().zip(&in_data[next_in]).take(got) {
                        *dst = *src as f32 / 32768.0;
                    }
                    x[got..].fill(0.0);
                    if let Ok(g) = params.try_lock() {
                        p.clone_from(&g);
                    }
                    mix.process(&mut x, shared.active.load(Ordering::Relaxed), &p);
                    status.publish(&mix, p.out_gain);
                    out.write(&x, p.out_gain);
                    if let Some(m) = monitor.as_mut() {
                        m.write(&x, p.mon_gain);
                    }
                    waveInAddBuffer(hwi, addr_of_mut!(h.0), HDR);
                    next_in = (next_in + 1) % IN_BUFS;
                    last_input = Instant::now();
                    if warned {
                        warned = false;
                        *status.error.lock().unwrap() = None;
                    }
                }
                if !warned && last_input.elapsed() > Duration::from_secs(2) {
                    warned = true;
                    *status.error.lock().unwrap() = Some(Notice::MicSilent);
                }
            }
            waveInReset(hwi);
            for h in in_hdr.iter_mut() {
                waveInUnprepareHeader(hwi, addr_of_mut!(h.0), HDR);
            }
            waveInClose(hwi);
            drop(monitor);
            drop(out);
            let _ = CloseHandle(event);
            drop(in_data);
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    use std::time::Duration;

    pub fn devices() -> (Vec<Device>, Vec<Device>) {
        let mut outs = vec!["Наушники (тестовые)".to_string()];
        if std::env::var_os("YTP_NO_CABLE").is_none() {
            outs.push("CABLE Input (VB-Audio Virtual Cable)".into());
        }
        let wrap = |v: Vec<String>| v.into_iter().enumerate().map(|(i, name)| Device { id: i as u32, name }).collect();
        (wrap(vec!["Микрофон (тестовый голос)".into()]), wrap(outs))
    }

    /// Тестовый движок: вместо микрофона синтетический голос, вместо выхода — ничего.
    #[allow(clippy::too_many_arguments)]
    pub fn run(
        _input: u32,
        _output: u32,
        shared: Arc<Shared>,
        params: Arc<Mutex<Params>>,
        status: Arc<Status>,
        rx: Receiver<Cmd>,
        stop: Arc<AtomicBool>,
        ready: Sender<Result<u32, StartError>>,
    ) {
        let rate = 48000u32;
        let _ = ready.send(Ok(rate));
        let mut mix = Mix::new(rate as usize);
        let mut t = 0u64;
        let mut x = vec![0.0f32; 480];
        while !stop.load(Ordering::Relaxed) {
            while let Ok(cmd) = rx.try_recv() {
                let _ = handle(cmd, &mut mix);
            }
            for v in x.iter_mut() {
                let s = t as f64 / rate as f64;
                let env = (0.5 + 0.5 * (2.0 * std::f64::consts::PI * 3.0 * s).sin()).powi(2);
                *v = (0.4 * env * (2.0 * std::f64::consts::PI * 150.0 * s).sin()) as f32;
                t += 1;
            }
            let p = params.lock().unwrap().clone();
            mix.process(&mut x, shared.active.load(Ordering::Relaxed), &p);
            status.publish(&mix, p.out_gain);
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::match_names;

    #[test]
    fn full_names_replace_truncated() {
        let mme = vec!["CABLE Input (VB-Audio Virtual C".to_string(), "Динамики (Realtek(R) Audio)".to_string(), "Странное".to_string()];
        let full = vec!["Динамики (Realtek(R) Audio)".to_string(), "CABLE Input (VB-Audio Virtual Cable)".to_string()];
        assert_eq!(match_names(mme, &full), vec!["CABLE Input (VB-Audio Virtual Cable)", "Динамики (Realtek(R) Audio)", "Странное"]);
    }
}
