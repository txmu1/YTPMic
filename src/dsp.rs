//! Обработка звука YTP Mic: перенос engine.py, tune.py и mix.py версии 1.8 один в один
//! (те же формулы и коэффициенты) и новый YTP Chaos. Не зависит от Windows, проверяется тестами.

use std::f64::consts::PI;
use std::sync::Arc;

/// Номера эффектов совпадают с клавишами по умолчанию (F1–F12).
pub const REVERSE: u8 = 1;
pub const STUTTER: u8 = 2;
pub const LOW: u8 = 3;
pub const PITCH: u8 = 4;
pub const TAPE: u8 = 5;
pub const REVERB: u8 = 6;
pub const TUNE: u8 = 7;
pub const CENSOR: u8 = 8;
pub const ROBOT: u8 = 9;
pub const RADIO: u8 = 10;
pub const DEMON: u8 = 11;
pub const CHAOS: u8 = 12;

const SPEEDS: [f32; 3] = [0.66, 1.45, 1.8];

fn pick_speed() -> f32 {
    SPEEDS[fastrand::usize(..SPEEDS.len())]
}

/// Последние отсчёты входа (аналог deque(maxlen=rate)).
pub struct Hist {
    buf: Vec<f32>,
    pos: usize,
    len: usize,
}

impl Hist {
    pub fn new(cap: usize) -> Self {
        Self { buf: vec![0.0; cap.max(1)], pos: 0, len: 0 }
    }

    pub fn extend(&mut self, x: &[f32]) {
        let cap = self.buf.len();
        for &v in x {
            self.buf[self.pos] = v;
            self.pos = (self.pos + 1) % cap;
        }
        self.len = (self.len + x.len()).min(cap);
    }

    /// Не больше `n` последних отсчётов, старые первыми.
    pub fn last(&self, n: usize) -> Vec<f32> {
        let cap = self.buf.len();
        let n = n.min(self.len);
        (0..n).map(|i| self.buf[(self.pos + cap - n + i) % cap]).collect()
    }
}

/// Линия задержки фиксированной длины (deque: popleft + append).
struct Delay {
    buf: Vec<f32>,
    pos: usize,
}

impl Delay {
    fn new(n: usize) -> Self {
        Self { buf: vec![0.0; n.max(1)], pos: 0 }
    }

    fn pop_push(&mut self, push: impl FnOnce(f32) -> f32) -> f32 {
        let a = self.buf[self.pos];
        self.buf[self.pos] = push(a);
        self.pos = (self.pos + 1) % self.buf.len();
        a
    }
}

/// Двухполюсный фильтр (биквад, формулы RBJ) — полосы громкого микрофона.
#[derive(Default)]
pub struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl Biquad {
    fn angle(fs: f64, f0: f64, q: f64) -> (f64, f64) {
        let w0 = 2.0 * PI * (f0 / fs).clamp(1e-4, 0.45);
        let (sin, cos) = w0.sin_cos();
        (sin / (2.0 * q), cos)
    }

    /// Срез низа (ФВЧ второго порядка).
    pub fn set_highpass(&mut self, fs: f64, f0: f64, q: f64) {
        let (alpha, cos) = Self::angle(fs, f0, q);
        let a0 = 1.0 + alpha;
        self.b0 = (1.0 + cos) / 2.0 / a0;
        self.b1 = -(1.0 + cos) / a0;
        self.b2 = self.b0;
        self.a1 = -2.0 * cos / a0;
        self.a2 = (1.0 - alpha) / a0;
    }

    /// Срез верха (ФНЧ второго порядка).
    pub fn set_lowpass(&mut self, fs: f64, f0: f64, q: f64) {
        let (alpha, cos) = Self::angle(fs, f0, q);
        let a0 = 1.0 + alpha;
        self.b0 = (1.0 - cos) / 2.0 / a0;
        self.b1 = (1.0 - cos) / a0;
        self.b2 = self.b0;
        self.a1 = -2.0 * cos / a0;
        self.a2 = (1.0 - alpha) / a0;
    }

    /// Колокол: подъём (дБ) вокруг частоты `f0`.
    pub fn set_peak(&mut self, fs: f64, f0: f64, q: f64, db: f64) {
        let a = 10f64.powf(db / 40.0);
        let (alpha, cos) = Self::angle(fs, f0, q);
        let a0 = 1.0 + alpha / a;
        self.b0 = (1.0 + alpha * a) / a0;
        self.b1 = -2.0 * cos / a0;
        self.b2 = (1.0 - alpha * a) / a0;
        self.a1 = -2.0 * cos / a0;
        self.a2 = (1.0 - alpha / a) / a0;
    }

    pub fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }

    pub fn run(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

/// F3 «Громкий микрофон»: очень громкий и очень дешёвый — как когда в Discord орут в микрофон за 200 рублей.
/// Срез баса и низа (ниже ~380 Гц, 24 дБ/окт), резкая середина около 2,3 кГц, узкая полоса до ~4,8 кГц,
/// сильный подъём в жёсткий несимметричный клиппинг, огрубление отсчётов. Громкость — уже после искажения,
/// поэтому от неё меняется только громкость, а не характер звука.
pub struct LoudMic {
    rate: f32,
    hp: [Biquad; 2],
    peak: Biquad,
    lp: Biquad,
    env: f32,
    gate: f32,
    hold: f32,
    count: u32,
    dc_x: f32,
    dc_y: f32,
    /// Автоподстройка уровня, как у дешёвой гарнитуры: тихий голос тоже ревёт.
    agc_env: f32,
    agc: f32,
}

impl LoudMic {
    pub fn new(rate: usize) -> Self {
        let fs = rate as f64;
        let mut hp = [Biquad::default(), Biquad::default()];
        for h in hp.iter_mut() {
            h.set_highpass(fs, 380.0, 0.707);
        }
        let mut peak = Biquad::default();
        peak.set_peak(fs, 2300.0, 0.9, 10.0);
        let mut lp = Biquad::default();
        lp.set_lowpass(fs, 4800.0, 0.707);
        Self { rate: rate as f32, hp, peak, lp, env: 0.0, gate: 0.0, hold: 0.0, count: 0, dc_x: 0.0, dc_y: 0.0, agc_env: 0.0, agc: 1.0 }
    }

    pub fn reset(&mut self) {
        for h in self.hp.iter_mut() {
            h.reset();
        }
        self.peak.reset();
        self.lp.reset();
        self.env = 0.0;
        self.gate = 0.0;
        self.hold = 0.0;
        self.count = 0;
        self.dc_x = 0.0;
        self.dc_y = 0.0;
        self.agc_env = 0.0;
        self.agc = 1.0;
    }

    /// `drive` — жёсткость 0–100 % (подъём +14…+44 дБ перед клиппингом), `volume` — громкость после эффекта.
    pub fn run(&mut self, x: &mut [f32], drive: f32, volume: f32) {
        let gain = 10f32.powf((14.0 + 0.30 * drive.clamp(0.0, 100.0)) / 20.0);
        let att = (-1.0 / (0.002 * self.rate)).exp();
        let rel = (-1.0 / (0.12 * self.rate)).exp();
        let gate_step = (1.0 / (0.01 * self.rate)).min(1.0);
        let agc_att = (-1.0 / (0.003 * self.rate)).exp();
        let agc_rel = (-1.0 / (0.25 * self.rate)).exp();
        let agc_step = (1.0 / (0.02 * self.rate)).min(1.0);
        for v in x.iter_mut() {
            let a = v.abs();
            self.env = if a > self.env { att * self.env + (1.0 - att) * a } else { rel * self.env + (1.0 - rel) * a };
            // шумовой порог: между словами не ревёт, лёгкое шипение остаётся
            let open = if self.env > 0.012 { 1.0 } else { 0.06 };
            self.gate += (open - self.gate) * gate_step;
            let mut s = *v as f64;
            for h in self.hp.iter_mut() {
                s = h.run(s);
            }
            let s = self.lp.run(self.peak.run(s)) as f32;
            // тихий голос дотягивается до одного уровня (до +24 дБ), в паузах подъём не растёт — шум не ревёт
            let a = s.abs();
            self.agc_env = if a > self.agc_env { agc_att * self.agc_env + (1.0 - agc_att) * a } else { agc_rel * self.agc_env + (1.0 - agc_rel) * a };
            let target = if self.env > 0.012 { (0.25 / self.agc_env.max(1e-4)).clamp(1.0, 16.0) } else { 1.0 };
            self.agc += (target - self.agc) * agc_step;
            let y = (s * gain * self.agc * self.gate).clamp(-0.82, 1.0);
            // держим каждый третий отсчёт и режем разрядность: цифровая грязь дешёвой карты
            if self.count % 3 == 0 {
                self.hold = (y * 20.0).round() / 20.0;
            }
            self.count = self.count.wrapping_add(1);
            // убрать постоянную составляющую несимметричного клиппинга
            let d = self.hold - self.dc_x + 0.9995 * self.dc_y;
            self.dc_x = self.hold;
            self.dc_y = d;
            *v = (d * 0.45 * volume).clamp(-0.98, 0.98);
        }
    }
}

/// Смена тона голоса на ±12 полутонов: две перекрывающиеся «головки» читают задержку
/// с другой скоростью, окна sin² в сумме дают ровную громкость.
pub struct PitchShifter {
    buf: Vec<f32>,
    pos: usize,
    phase: f64,
    n: usize,
}

impl PitchShifter {
    pub fn new(rate: usize) -> Self {
        let n = ((rate as f64 * 0.06) as usize).max(8);
        Self { buf: vec![0.0; n * 2 + 2], pos: 0, phase: 0.0, n }
    }

    pub fn process(&mut self, x: &mut [f32], semitones: f32) {
        let len = self.buf.len() as i64;
        let shift = semitones.abs() > 0.01;
        let step = (1.0 - 2f64.powf(semitones as f64 / 12.0)) / self.n as f64;
        for v in x.iter_mut() {
            self.buf[self.pos] = *v;
            if shift {
                let mut out = 0.0f64;
                for q in [self.phase, (self.phase + 0.5) % 1.0] {
                    let rp = self.pos as f64 - q * self.n as f64;
                    let i = rp.floor();
                    let f = rp - i;
                    let i = i as i64;
                    let a = self.buf[i.rem_euclid(len) as usize] as f64;
                    let b = self.buf[(i + 1).rem_euclid(len) as usize] as f64;
                    out += (PI * q).sin().powi(2) * ((1.0 - f) * a + f * b);
                }
                *v = out as f32;
                self.phase = (self.phase + step).rem_euclid(1.0);
            }
            self.pos = (self.pos + 1) % self.buf.len();
        }
    }
}

/// Один обработчик (класс FX из engine.py): реверс, заикание, громкий микрофон, случайный тон,
/// торможение пластинки, реверберация, автотюн и части YTP Chaos (скретч, нарастание, «ору»).
pub struct Fx {
    rate: usize,
    pub history: Hist,
    echo: [Delay; 3],
    last: u8,
    clip: Vec<f32>,
    pos: f64,
    speed: f32,
    loud: LoudMic,
    /// Громкий микрофон: жёсткость 0–100 % и громкость после эффекта (1 = 100 %).
    pub drive: f32,
    pub volume: f32,
    tune: Option<Tune>,
    /// Длина кусочка заикания; `None` — 90 мс, как в 1.8.
    pub stutter_len: Option<usize>,
}

impl Fx {
    pub fn new(rate: usize) -> Self {
        let echo = [0.037, 0.061, 0.089].map(|t| Delay::new((rate as f64 * t) as usize));
        Self {
            rate,
            history: Hist::new(rate),
            echo,
            last: 0,
            clip: Vec::new(),
            pos: 0.0,
            speed: 1.0,
            loud: LoudMic::new(rate),
            drive: 60.0,
            volume: 1.0,
            tune: None,
            stutter_len: None,
        }
    }

    pub fn last(&self) -> u8 {
        self.last
    }

    pub fn has_clip(&self) -> bool {
        !self.clip.is_empty()
    }

    /// Сбросить состояние клавиши: следующий вызов снова захватит фрагмент.
    pub fn release(&mut self) {
        self.clip.clear();
        self.last = 0;
    }

    pub fn process(&mut self, x: &mut [f32], key: u8, ms: f32, root: usize, mode: usize, strength: f32) {
        if key == TUNE && self.last != TUNE {
            self.tune = Some(Tune::new(self.rate));
        }
        if key != self.last {
            if key == LOW {
                self.loud.reset();
            }
            if matches!(key, REVERSE | STUTTER | PITCH | TAPE) {
                let n = (self.rate as f32 * ms / 1000.0) as usize;
                let mut clip = self.history.last(n);
                if clip.is_empty() {
                    clip.push(0.0);
                }
                self.pos = 0.0;
                self.speed = pick_speed();
                if key == REVERSE {
                    clip.reverse();
                }
                if key == STUTTER {
                    let s = self.stutter_len.unwrap_or((0.09 * self.rate as f64) as usize).max(1);
                    if clip.len() > s {
                        clip.drain(..clip.len() - s);
                    }
                }
                self.clip = clip;
            } else if key != 0 || self.last != REVERSE {
                self.clip.clear();
            }
            self.last = key;
        }
        self.history.extend(x);

        if (key == 0 || key == REVERSE) && !self.clip.is_empty() {
            let p = self.pos as usize;
            let n = x.len().min(self.clip.len().saturating_sub(p));
            x[..n].copy_from_slice(&self.clip[p..p + n]);
            self.pos += n as f64;
            if self.pos as usize >= self.clip.len() {
                self.clip.clear();
            }
        } else if key == TAPE {
            let len = self.clip.len() as f64;
            let last = self.clip.len() - 1;
            for v in x.iter_mut() {
                let p = self.pos;
                let j = p as usize;
                let speed = (1.4 * (1.0 - p / len)).max(0.035);
                let a = self.clip[j];
                let b = self.clip[(j + 1).min(last)];
                *v = (a + (b - a) * (p - j as f64) as f32) * (speed * 3.0).min(1.0) as f32;
                self.pos = (p + speed) % len;
            }
        } else if key == STUTTER || key == PITCH {
            for v in x.iter_mut() {
                *v = self.clip[self.pos as usize];
                self.pos += if key == PITCH { self.speed as f64 } else { 1.0 };
                if self.pos >= self.clip.len() as f64 {
                    self.pos = 0.0;
                    if key == PITCH {
                        self.speed = pick_speed();
                    }
                }
            }
        } else if key == LOW {
            self.loud.run(x, self.drive, self.volume);
        } else if key == REVERB {
            for v in x.iter_mut() {
                let dry = *v;
                let mut wet = 0.0;
                for d in self.echo.iter_mut() {
                    wet += d.pop_push(|a| dry + 0.63 * a);
                }
                *v = (0.8 * dry + 0.21 * wet).tanh();
            }
        }
        if key == TUNE {
            if let Some(t) = self.tune.as_mut() {
                t.run(x, root, mode, strength);
            }
        }
    }
}

/// Автотюн (tune.py): поиск периода по разностной функции и сдвиг задержкой.
pub struct Tune {
    rate: usize,
    buf: Vec<f32>,
    idx: usize,
    tick: i64,
    delay: f64,
    step: f64,
    period: f64,
}

const SCALES: [&[i64]; 3] = [&[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11], &[0, 2, 4, 5, 7, 9, 11], &[0, 2, 3, 5, 7, 8, 10]];

impl Tune {
    pub fn new(rate: usize) -> Self {
        Self { rate, buf: vec![0.0; (rate / 12).max(1)], idx: 0, tick: 0, delay: 0.0, step: 0.0, period: rate as f64 / 200.0 }
    }

    fn detect(&mut self, root: usize, mode: usize, strength: f32) {
        self.step = 0.0;
        let Some(p) = find_period(&self.buf, self.idx, self.rate) else { return };
        let note = 69.0 + 12.0 * (self.rate as f64 / (440.0 * p)).log2();
        let scale = SCALES[mode.min(2)];
        let r = note.round() as i64;
        let mut target = None;
        let mut dist = f64::INFINITY;
        for n in r - 3..=r + 3 {
            if scale.contains(&(n - root as i64).rem_euclid(12)) && (n as f64 - note).abs() < dist {
                dist = (n as f64 - note).abs();
                target = Some(n);
            }
        }
        let Some(target) = target else { return };
        self.period = p;
        self.step = 1.0 - 2f64.powf((target as f64 - note) * strength as f64 / 1200.0);
    }

    pub fn run(&mut self, x: &mut [f32], root: usize, mode: usize, strength: f32) {
        if strength == 0.0 {
            return;
        }
        let len = self.buf.len() as i64;
        for v in x.iter_mut() {
            self.buf[self.idx] = *v;
            self.idx = (self.idx + 1) % self.buf.len();
            if self.tick <= 0 {
                self.detect(root, mode, strength);
                self.tick = (self.rate / 80) as i64;
            }
            self.tick -= 1;
            self.delay += self.step;
            if self.delay < 0.0 {
                self.delay += self.period;
            }
            if self.delay > self.period {
                self.delay -= self.period;
            }
            let d = self.delay as i64;
            let t = (self.delay - d as f64) as f32;
            let a = self.buf[(self.idx as i64 - 1 - d).rem_euclid(len) as usize];
            let b = self.buf[(self.idx as i64 - 2 - d).rem_euclid(len) as usize];
            *v = (1.0 - t) * a + t * b;
        }
    }
}

/// Период основного тона (в отсчётах) по разностной функции, как в tune.py; `None` — тишина или шум.
fn find_period(buf: &[f32], idx: usize, rate: usize) -> Option<f64> {
    let len = buf.len() as i64;
    let stride = ((rate as f64 / 4000.0).round() as i64).max(1);
    let hz = rate as f64 / stride as f64;
    let high = (hz / 72.0) as usize;
    let x: Vec<f32> = (0..high + 80).map(|j| buf[(idx as i64 - 1 - j as i64 * stride).rem_euclid(len) as usize]).collect();
    let energy: f32 = x[..80].iter().map(|a| a.abs()).sum();
    if energy < 0.28 {
        return None;
    }
    let costs: Vec<f32> = (0..=high).map(|k| x[..80].iter().zip(&x[k..k + 80]).map(|(a, b)| (a - b).abs()).sum()).collect();
    let low = 2usize.max((hz / 600.0) as usize);
    if low >= high {
        return None;
    }
    let best = costs[low..high].iter().cloned().fold(f32::INFINITY, f32::min);
    if best > energy * 0.37 {
        return None;
    }
    let k = (low..high).find(|&j| costs[j] <= best + energy * 0.09 && costs[j] < costs[j - 1] && costs[j] <= costs[j + 1])?;
    let (a, b, c) = (costs[k - 1] as f64, costs[k] as f64, costs[k + 1] as f64);
    Some((k as f64 + 0.5 * (a - c) / (a - 2.0 * b + c).max(1e-9)) * stride as f64)
}

/// Профили тональностей Крумхансла–Кесслер (мажор и минор, от тоники).
const MAJOR_PROFILE: [f64; 12] = [6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88];
const MINOR_PROFILE: [f64; 12] = [6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17];

/// Автотюн «Авто»: слушает голос, копит, какие ноты звучат (старое забывается примерно за 12 с),
/// и подбирает мажор или минор, который лучше всего им подходит. Меняет тональность, только если новая
/// заметно лучше — иначе автотюн «прыгал» бы от каждой ноты.
pub struct KeyFinder {
    rate: usize,
    buf: Vec<f32>,
    idx: usize,
    tick: i64,
    hist: [f64; 12],
    total: f64,
    checks: u32,
    /// Найденная тональность: (тоника 0–11, лад 1 — мажор, 2 — минор).
    pub key: Option<(usize, usize)>,
}

impl KeyFinder {
    pub fn new(rate: usize) -> Self {
        Self { rate, buf: vec![0.0; (rate / 12).max(1)], idx: 0, tick: 0, hist: [0.0; 12], total: 0.0, checks: 0, key: None }
    }

    pub fn feed(&mut self, x: &[f32]) {
        for &v in x {
            self.buf[self.idx] = v;
            self.idx = (self.idx + 1) % self.buf.len();
            self.tick -= 1;
            if self.tick > 0 {
                continue;
            }
            self.tick = (self.rate / 40) as i64;
            let decay = 0.998_56;
            for h in self.hist.iter_mut() {
                *h *= decay;
            }
            self.total *= decay;
            if let Some(p) = find_period(&self.buf, self.idx, self.rate) {
                let note = 69.0 + 12.0 * (self.rate as f64 / (440.0 * p)).log2();
                self.hist[(note.round() as i64).rem_euclid(12) as usize] += 1.0;
                self.total += 1.0;
            }
            self.checks += 1;
            if self.checks % 20 == 0 {
                self.choose();
            }
        }
    }

    fn score(&self, root: usize, mode: usize) -> f64 {
        let prof = if mode == 1 { &MAJOR_PROFILE } else { &MINOR_PROFILE };
        let h: Vec<f64> = (0..12).map(|i| self.hist[(root + i) % 12]).collect();
        let mh = h.iter().sum::<f64>() / 12.0;
        let mp = prof.iter().sum::<f64>() / 12.0;
        let (mut num, mut dh, mut dp) = (0.0, 0.0, 0.0);
        for i in 0..12 {
            num += (h[i] - mh) * (prof[i] - mp);
            dh += (h[i] - mh).powi(2);
            dp += (prof[i] - mp).powi(2);
        }
        num / (dh * dp).sqrt().max(1e-9)
    }

    fn choose(&mut self) {
        // около секунды пения — раньше судить рано
        if self.total < 30.0 {
            return;
        }
        let mut best = (0, 1, f64::MIN);
        for root in 0..12 {
            for mode in [1, 2] {
                let sc = self.score(root, mode);
                if sc > best.2 {
                    best = (root, mode, sc);
                }
            }
        }
        match self.key {
            Some((r, m)) if (r, m) != (best.0, best.1) && best.2 < self.score(r, m) + 0.05 => {}
            _ => self.key = Some((best.0, best.1)),
        }
    }
}

/// Части хаоса (в случайном порядке, без повтора подряд): реверс, заикание на секунды и торможение пластинки.
pub const CHAOS_PARTS: [u8; 3] = [REVERSE, STUTTER, TAPE];

/// Хаос (F12): пока клавиша зажата, по кругу идут куски из свежего голоса.
pub struct Chaos {
    fx: Fx,
    rate: usize,
    active: bool,
    kind: u8,
    left: i64,
    order: usize,
    /// Что звучит сейчас (0 — ничего), для подсветки в окне.
    pub current: u8,
}

impl Chaos {
    pub fn new(rate: usize) -> Self {
        Self { fx: Fx::new(rate), rate, active: false, kind: 0, left: 0, order: CHAOS_PARTS.len() - 1, current: 0 }
    }

    fn next_kind(&mut self, random: bool) -> u8 {
        if random {
            loop {
                let k = CHAOS_PARTS[fastrand::usize(..CHAOS_PARTS.len())];
                if k != self.kind {
                    return k;
                }
            }
        }
        self.order = (self.order + 1) % CHAOS_PARTS.len();
        CHAOS_PARTS[self.order]
    }

    fn seconds(&self, lo: f64, hi: f64) -> i64 {
        ((lo + fastrand::f64() * (hi - lo)) * self.rate as f64) as i64
    }

    /// Возвращает true, если `x` заменён звуком хаоса. `tempo` — темп смены кусков (1 = как было, 2 — вдвое
    /// чаще), `madness` — безумие 0..1.
    pub fn process(&mut self, x: &mut [f32], held: bool, ms: f32, random: bool, tempo: f32, madness: f32) -> bool {
        if !held {
            if self.active {
                self.active = false;
                self.fx.release();
                self.kind = 0;
                self.current = 0;
                self.order = CHAOS_PARTS.len() - 1;
            }
            self.fx.history.extend(x);
            return false;
        }
        if !self.active {
            self.active = true;
            self.left = 0;
        }
        if self.left <= 0 {
            let kind = self.next_kind(random);
            let t = 1.0 / tempo.clamp(0.25, 4.0) as f64;
            // безумие: заикание мельче, торможение короче и резче
            let m = madness.clamp(0.0, 1.0) as f64;
            self.left = match kind {
                REVERSE => ((self.rate as f32 * ms / 1000.0) as i64).max(self.rate as i64 / 5),
                STUTTER => self.seconds(1.0 * t, 2.2 * t),
                _ => self.seconds((0.9 - 0.3 * m) * t, (1.5 - 0.5 * m) * t),
            };
            if kind == STUTTER {
                self.fx.stutter_len = Some((self.rate as f64 * (0.14 - 0.09 * m + fastrand::f64() * 0.05)) as usize);
            }
            self.kind = kind;
            self.fx.release();
        }
        self.fx.process(x, self.kind, ms, 0, 0, 0.0);
        self.left -= x.len() as i64;
        self.current = self.kind;
        true
    }
}

/// Звук саундборда, уже декодированный в моно.
#[derive(Clone)]
pub struct Clip {
    pub data: Arc<Vec<f32>>,
    pub rate: u32,
}

struct Voice {
    pad: usize,
    clip: Arc<Vec<f32>>,
    pos: f64,
    step: f64,
    gain: f32,
    paused: bool,
}

/// Параметры из окна (как список state в mic.py).
#[derive(Clone, Debug)]
pub struct Params {
    pub ms: f32,
    pub root: usize,
    pub mode: usize,
    pub power: f32,
    /// Сила эффектов 0..1, по номерам 1–12.
    pub gains: [f32; 12],
    /// Громкий микрофон (F3): громкость после эффекта, %.
    pub boost: f32,
    pub chaos_random: bool,
    /// YTP Chaos: темп смены кусков (1 = 100 %) и безумие 0..1.
    pub chaos_tempo: f32,
    pub chaos_madness: f32,
    /// Автотюн сам подбирает тональность по голосу.
    pub auto_key: bool,
    /// Громкость голоса (после эффектов, без саундборда), 1 = 100 %.
    pub voice_gain: f32,
    /// Пока играет звук саундборда, голос не слышно (плавно, за 15 мс).
    pub mute_on_pads: bool,
    pub pad_volume: f32,
    /// Тон голоса, полутоны (0 — без изменений).
    pub pitch: f32,
    /// Громкий микрофон (F3): жёсткость, %.
    pub drive: f32,
    /// Громкость в эфире и в прослушивании (1 = 100 %).
    pub out_gain: f32,
    #[cfg_attr(not(windows), allow(dead_code))]
    pub mon_gain: f32,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            ms: 280.0,
            root: 0,
            mode: 0,
            power: 100.0,
            gains: [1.0; 12],
            boost: 100.0,
            chaos_random: true,
            chaos_tempo: 1.0,
            chaos_madness: 0.5,
            auto_key: false,
            voice_gain: 1.0,
            mute_on_pads: false,
            pad_volume: 1.0,
            pitch: 0.0,
            drive: 60.0,
            out_gain: 1.0,
            mon_gain: 1.0,
        }
    }
}

/// Смеситель (класс Mix из mix.py) + YTP Chaos + саундборд с несколькими звуками сразу.
pub struct Mix {
    r: usize,
    fx: Vec<Fx>,
    pub chaos: Chaos,
    shifter: PitchShifter,
    bass: f32,
    high: f32,
    t: u64,
    buf: Vec<f32>,
    pub keys: KeyFinder,
    voices: Vec<Voice>,
    pads: Vec<Option<(Clip, f32)>>,
    /// Громкость голоса при «глушить микрофон» (1 — слышно, 0 — заглушён).
    duck: f32,
    pub level_in: f32,
    pub level_out: f32,
}

impl Mix {
    pub fn new(r: usize) -> Self {
        Self {
            r,
            fx: (0..7).map(|_| Fx::new(r)).collect(),
            chaos: Chaos::new(r),
            shifter: PitchShifter::new(r),
            bass: 0.0,
            high: 0.0,
            t: 0,
            buf: vec![0.0; (r / 12).max(1)],
            keys: KeyFinder::new(r),
            voices: Vec::new(),
            pads: Vec::new(),
            duck: 1.0,
            level_in: 0.0,
            level_out: 0.0,
        }
    }

    pub fn set_pads(&mut self, pads: Vec<Option<(Clip, f32)>>) {
        self.voices.retain(|v| v.pad < pads.len() && pads[v.pad].is_some());
        self.pads = pads;
    }

    /// Запустить звук кнопки саундборда; повторное нажатие запускает его сначала.
    pub fn play_pad(&mut self, pad: usize) {
        let Some(Some((clip, gain))) = self.pads.get(pad) else { return };
        let (clip, gain) = (clip.clone(), *gain);
        self.voices.retain(|v| v.pad != pad);
        self.voices.push(Voice { pad, step: clip.rate as f64 / self.r as f64, clip: clip.data, pos: 0.0, gain, paused: false });
    }

    /// Пауза звука кнопки: повторный вызов продолжает с того же места. Если звук не играет — ничего.
    pub fn pause_pad(&mut self, pad: usize) {
        for v in self.voices.iter_mut().filter(|v| v.pad == pad) {
            v.paused = !v.paused;
        }
    }

    /// Звук переставили в списке: номера играющих звуков сдвигаются вместе с ним.
    pub fn move_pad(&mut self, from: usize, to: usize) {
        if from >= self.pads.len() || to >= self.pads.len() || from == to {
            return;
        }
        let item = self.pads.remove(from);
        self.pads.insert(to, item);
        for v in self.voices.iter_mut() {
            v.pad = if v.pad == from {
                to
            } else if from < to && v.pad > from && v.pad <= to {
                v.pad - 1
            } else if to < from && v.pad >= to && v.pad < from {
                v.pad + 1
            } else {
                v.pad
            };
        }
    }

    pub fn stop_pads(&mut self) {
        self.voices.clear();
    }

    pub fn playing_pads(&self) -> Vec<usize> {
        self.voices.iter().map(|v| v.pad).collect()
    }

    pub fn paused_pads(&self) -> Vec<usize> {
        self.voices.iter().filter(|v| v.paused).map(|v| v.pad).collect()
    }

    /// Сколько секунд уже проиграл каждый звук (номер кнопки, секунды).
    pub fn pad_progress(&self) -> Vec<(usize, f32)> {
        self.voices.iter().map(|v| (v.pad, (v.pos / (v.step * self.r as f64)) as f32)).collect()
    }

    /// `keys` — битовая маска: бит n означает, что эффект n (1–12) включён.
    pub fn process(&mut self, x: &mut [f32], keys: u32, p: &Params) {
        let on = |k: u8| keys & (1 << k) != 0;
        let peak_in = x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        self.level_in = peak_in.max(self.level_in * 0.85);
        self.shifter.process(x, p.pitch);
        self.keys.feed(x);
        self.fx[LOW as usize - 1].drive = p.drive;
        self.fx[LOW as usize - 1].volume = p.boost / 100.0;
        // «Авто»: тональность, которую подобрал KeyFinder (пока не подобрал — ручная)
        let (root, mode) = if p.auto_key { self.keys.key.unwrap_or((p.root, p.mode)) } else { (p.root, p.mode) };
        let mut y = vec![0.0f32; x.len()];
        for i in 1..=7u8 {
            let f = &mut self.fx[i as usize - 1];
            if !on(i) && f.last() == 0 && !(i == REVERSE && f.has_clip()) {
                f.history.extend(x);
                continue;
            }
            y.copy_from_slice(x);
            f.process(&mut y, if on(i) { i } else { 0 }, p.ms, root, mode, p.power);
            let g = p.gains[i as usize - 1];
            for (a, b) in x.iter_mut().zip(&y) {
                *a += g * (b - *a);
            }
        }
        y.copy_from_slice(x);
        if self.chaos.process(&mut y, on(CHAOS), p.ms, p.chaos_random, p.chaos_tempo, p.chaos_madness) {
            let g = p.gains[CHAOS as usize - 1];
            for (a, b) in x.iter_mut().zip(&y) {
                *a += g * (b - *a);
            }
        }
        let r = self.r as f64;
        let n = self.buf.len();
        let tau = 2.0 * PI;
        let duck_to = if p.mute_on_pads && self.voices.iter().any(|v| !v.paused) { 0.0 } else { 1.0 };
        let duck_k = 1.0 / (0.015 * self.r as f32);
        for v in x.iter_mut() {
            let t = self.t;
            let mut s = *v;
            self.buf[(t % n as u64) as usize] = s;
            for k in [ROBOT, RADIO, DEMON] {
                if !on(k) {
                    continue;
                }
                let w = match k {
                    ROBOT => s * (tau * 83.0 * t as f64 / r).sin() as f32,
                    RADIO => {
                        self.bass += 0.05 * (s - self.bass);
                        self.high += 0.32 * (s - self.high);
                        0.45 * (12.0 * (self.high - self.bass)).tanh() + (fastrand::f32() * 0.024 - 0.012)
                    }
                    _ => {
                        let mut w = 0.28 * s;
                        for speed in [0.26, 0.39] {
                            let p = (t as f64 * speed / n as f64) % 1.0;
                            for q in [p, (p + 0.5) % 1.0] {
                                let back = (q * n as f64) as u64;
                                let idx = ((t + n as u64 - back % n as u64) % n as u64) as usize;
                                w += 0.42 * (q * PI).sin().powi(2) as f32 * self.buf[idx];
                            }
                        }
                        w
                    }
                };
                s += (w - s) * p.gains[k as usize - 1];
            }
            // громкость голоса — после эффектов, до саундборда; «глушить микрофон» — пока играет звук
            self.duck += (duck_to - self.duck) * duck_k;
            s *= p.voice_gain * self.duck;
            let mut pad = 0.0;
            for voice in self.voices.iter_mut().filter(|v| !v.paused) {
                let j = voice.pos as usize;
                if j + 1 < voice.clip.len() {
                    let f = (voice.pos - j as f64) as f32;
                    pad += (voice.clip[j] + (voice.clip[j + 1] - voice.clip[j]) * f) * voice.gain;
                } else if j < voice.clip.len() {
                    pad += voice.clip[j] * voice.gain;
                }
                voice.pos += voice.step;
            }
            s += pad * 0.7 * p.pad_volume;
            if on(CENSOR) {
                s = 0.22 * p.gains[CENSOR as usize - 1] * (tau * 1000.0 * t as f64 / r).sin() as f32;
            }
            *v = s.clamp(-1.0, 1.0);
            self.t += 1;
        }
        self.voices.retain(|v| (v.pos as usize) < v.clip.len());
        let peak_out = x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        self.level_out = peak_out.max(self.level_out * 0.85);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const R: usize = 48000;

    /// Голосоподобный сигнал: основной тон с гармониками и слоговой огибающей.
    fn voice(len: usize, f0: f64) -> Vec<f32> {
        (0..len)
            .map(|i| {
                let t = i as f64 / R as f64;
                let env = 0.55 + 0.45 * (2.0 * PI * 4.0 * t).sin();
                let s: f64 = (1..8).map(|h| (2.0 * PI * f0 * h as f64 * t).sin() / h as f64).sum();
                (0.3 * env * s) as f32
            })
            .collect()
    }

    fn run(mix: &mut Mix, input: &[f32], keys: u32, p: &Params) -> Vec<f32> {
        let mut out = Vec::with_capacity(input.len());
        for block in input.chunks(480) {
            let mut b = block.to_vec();
            mix.process(&mut b, keys, p);
            out.extend(b);
        }
        out
    }

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
    }

    #[test]
    fn every_effect_is_finite_and_bounded() {
        let input = voice(R * 2, 140.0);
        for k in 1..=12u8 {
            let mut mix = Mix::new(R);
            let p = Params::default();
            let _ = run(&mut mix, &input[..R / 2], 0, &p);
            let out = run(&mut mix, &input[R / 2..], 1 << k, &p);
            assert!(out.iter().all(|v| v.is_finite() && v.abs() <= 1.0), "эффект {k}");
            assert!(rms(&out) > 0.01, "эффект {k} молчит");
        }
    }

    #[test]
    fn clean_voice_passes_through() {
        let input = voice(R, 140.0);
        let mut mix = Mix::new(R);
        let out = run(&mut mix, &input, 0, &Params::default());
        assert_eq!(out, input);
    }

    #[test]
    fn reverse_plays_once_after_release() {
        let input = voice(R, 140.0);
        let mut mix = Mix::new(R);
        let p = Params::default();
        run(&mut mix, &input[..R / 2], 0, &p);
        let mut b = input[R / 2..R / 2 + 480].to_vec();
        mix.process(&mut b, 1 << REVERSE, &p);
        let rest = run(&mut mix, &input[R / 2 + 480..], 0, &p);
        let clip_len = (R as f32 * p.ms / 1000.0) as usize;
        assert_ne!(&rest[..480], &input[R / 2 + 480..R / 2 + 960], "реверс продолжается после отпускания");
        let after = clip_len + 960;
        assert_eq!(&rest[after..after + 480], &input[R / 2 + 480 + after..R / 2 + 960 + after], "после фрагмента чистый голос");
    }

    #[test]
    fn chaos_cycles_all_parts() {
        let input = voice(R * 30, 130.0);
        let mut mix = Mix::new(R);
        let p = Params::default();
        run(&mut mix, &input[..R], 0, &p);
        let mut seen = std::collections::BTreeSet::new();
        let mut switches = 0;
        let mut prev = 0;
        for block in input[R..].chunks(480) {
            let mut b = block.to_vec();
            mix.process(&mut b, 1 << CHAOS, &p);
            assert!(b.iter().all(|v| v.is_finite()));
            let c = mix.chaos.current;
            seen.insert(c);
            if c != prev {
                switches += 1;
                prev = c;
            }
        }
        assert_eq!(seen.into_iter().collect::<Vec<_>>(), vec![REVERSE, STUTTER, TAPE]);
        assert!(switches >= 12, "переключений {switches}");
        let mut b = input[..480].to_vec();
        mix.process(&mut b, 0, &p);
        assert_eq!(mix.chaos.current, 0, "после отпускания хаос молчит");
    }

    #[test]
    fn chaos_in_order_goes_round() {
        let mut chaos = Chaos::new(R);
        let input = voice(R * 12, 150.0);
        let mut order = Vec::new();
        for block in input.chunks(480) {
            let mut b = block.to_vec();
            chaos.process(&mut b, true, 280.0, false, 1.0, 0.5);
            if order.last() != Some(&chaos.current) {
                order.push(chaos.current);
            }
        }
        assert!(order.len() >= 6);
        for w in order.windows(2) {
            let a = CHAOS_PARTS.iter().position(|&k| k == w[0]).unwrap();
            assert_eq!(CHAOS_PARTS[(a + 1) % CHAOS_PARTS.len()], w[1]);
        }
    }

    #[test]
    fn stutter_lasts_seconds_in_chaos() {
        let mut chaos = Chaos::new(R);
        let input = voice(R * 30, 150.0);
        let mut run_len = 0usize;
        let mut longest = 0usize;
        for block in input.chunks(480) {
            let mut b = block.to_vec();
            chaos.process(&mut b, true, 280.0, true, 1.0, 0.5);
            if chaos.current == STUTTER {
                run_len += b.len();
                longest = longest.max(run_len);
            } else {
                run_len = 0;
            }
        }
        assert!(longest >= R, "заикание {} с", longest as f32 / R as f32);
    }

    #[test]
    fn autotune_moves_pitch_towards_scale() {
        // 452 Гц — между A (440) и A# (466): в хроматике должен уйти к 440.
        let input = voice(R * 2, 452.0);
        let mut f = Fx::new(R);
        let mut out = Vec::new();
        for block in input.chunks(480) {
            let mut b = block.to_vec();
            f.process(&mut b, TUNE, 280.0, 0, 0, 100.0);
            out.extend(b);
        }
        let tail = &out[R..];
        let crossings = tail.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count() as f64;
        let hz = crossings / (tail.len() as f64 / R as f64);
        assert!((hz - 440.0).abs() < (hz - 452.0).abs() + 2.0, "частота после автотюна {hz:.1}");
    }

    /// Мощность сигнала на частоте `f` (алгоритм Гёрцеля).
    fn goertzel(x: &[f32], f: f64) -> f64 {
        let w = 2.0 * PI * f / R as f64;
        let c = 2.0 * w.cos();
        let (mut s1, mut s2) = (0.0f64, 0.0f64);
        for &v in x {
            let s = v as f64 + c * s1 - s2;
            s2 = s1;
            s1 = s;
        }
        s1 * s1 + s2 * s2 - c * s1 * s2
    }

    fn sines(len: usize, freqs: &[f64], amp: f64) -> Vec<f32> {
        (0..len).map(|i| freqs.iter().map(|f| amp * (2.0 * PI * f * i as f64 / R as f64).sin()).sum::<f64>() as f32).collect()
    }

    fn loud(input: &[f32], drive: f32, volume: f32) -> Vec<f32> {
        let mut f = Fx::new(R);
        f.drive = drive;
        f.volume = volume;
        let mut out = Vec::new();
        for block in input.chunks(480) {
            let mut b = block.to_vec();
            f.process(&mut b, LOW, 280.0, 0, 0, 100.0);
            out.extend(b);
        }
        out
    }

    #[test]
    fn loud_mic_is_loud_without_bass() {
        // тихий и громкий голос звучат почти одинаково громко: всё упирается в клиппинг
        let quiet = loud(&voice(R, 140.0).iter().map(|v| v * 0.15).collect::<Vec<_>>(), 60.0, 1.0);
        let normal = loud(&voice(R, 140.0), 60.0, 1.0);
        let (rq, rn) = (rms(&quiet[R / 4..]), rms(&normal[R / 4..]));
        assert!(rn > 0.2, "громкий микрофон тихий: {rn:.3}");
        assert!(20.0 * (rn / rq).log10() < 4.0, "громкость сильно зависит от голоса: {rq:.3} против {rn:.3}");
        // баса нет: 100 Гц срезано относительно 2 кГц
        let input = sines(R, &[100.0, 2000.0], 0.01);
        let out = loud(&input, 0.0, 1.0);
        let before = 10.0 * (goertzel(&input[R / 2..], 100.0) / goertzel(&input[R / 2..], 2000.0)).log10();
        let after = 10.0 * (goertzel(&out[R / 2..], 100.0) / goertzel(&out[R / 2..], 2000.0)).log10();
        assert!(before - after > 18.0, "бас срезан только на {:.1} дБ", before - after);
        assert!(out.iter().chain(&normal).all(|v| v.is_finite() && v.abs() <= 1.0));
    }

    #[test]
    fn loud_mic_volume_does_not_change_the_sound() {
        let input = voice(R, 140.0);
        let full = loud(&input, 70.0, 1.0);
        let half = loud(&input, 70.0, 0.5);
        let double = loud(&input, 70.0, 2.0);
        for i in 0..R {
            assert!((half[i] - 0.5 * full[i]).abs() < 1e-5, "громкость 50 % меняет звук");
            assert!((double[i] - 2.0 * full[i]).abs() < 1e-5, "громкость 200 % клиппирует сильнее");
        }
    }

    #[test]
    fn key_finder_hears_the_key() {
        // мелодия в до мажоре (тоника держится дольше) и в ля миноре
        for (notes, want) in [
            (vec![60, 62, 64, 65, 67, 69, 71, 72, 67, 64, 60, 60], (0, 1)),
            (vec![57, 59, 60, 62, 64, 65, 67, 69, 64, 60, 57, 57], (9, 2)),
        ] {
            let mut kf = KeyFinder::new(R);
            for _ in 0..3 {
                for &n in &notes {
                    let f = 440.0 * 2f64.powf((n as f64 - 69.0) / 12.0);
                    kf.feed(&voice(R / 3, f));
                }
            }
            assert_eq!(kf.key, Some(want), "мелодия {notes:?}");
        }
    }

    #[test]
    fn pads_pause_and_move() {
        let mut mix = Mix::new(R);
        let a = Clip { data: Arc::new(vec![0.5; R]), rate: R as u32 };
        let b = Clip { data: Arc::new(vec![0.25; R]), rate: R as u32 };
        mix.set_pads(vec![Some((a, 1.0)), Some((b, 1.0)), None]);
        mix.play_pad(0);
        let silence = vec![0.0f32; 4800];
        let out = run(&mut mix, &silence, 0, &Params::default());
        assert!((out[100] - 0.35).abs() < 1e-3);
        mix.pause_pad(0);
        let out = run(&mut mix, &silence, 0, &Params::default());
        assert!(out.iter().all(|v| v.abs() < 1e-6), "на паузе тихо");
        assert_eq!(mix.paused_pads(), vec![0]);
        // переставили первый звук в конец: играющий звук переехал вместе с ним
        mix.move_pad(0, 2);
        assert_eq!(mix.playing_pads(), vec![2]);
        mix.pause_pad(2);
        let out = run(&mut mix, &silence, 0, &Params::default());
        assert!((out[100] - 0.35).abs() < 1e-3, "после паузы звук продолжился");
        mix.play_pad(0);
        let out = run(&mut mix, &silence, 0, &Params::default());
        assert!((out[100] - 0.35 - 0.175).abs() < 1e-3, "на первом месте теперь второй звук");
    }

    #[test]
    fn mute_mic_while_pads_play() {
        let mut mix = Mix::new(R);
        mix.set_pads(vec![Some((Clip { data: Arc::new(vec![0.0; R / 2]), rate: R as u32 }, 1.0))]);
        let input = voice(R, 200.0);
        let p = Params { mute_on_pads: true, ..Params::default() };
        mix.play_pad(0);
        let out = run(&mut mix, &input[..R / 4], 0, &p);
        assert!(rms(&out[R / 10..]) < 1e-3, "пока играет звук, голос слышно: {}", rms(&out[R / 10..]));
        let pos = mix.pad_progress();
        assert!(pos.len() == 1 && (pos[0].1 - 0.25).abs() < 0.02, "позиция звука {pos:?}");
        // звук кончился (0,5 с) — голос вернулся
        let out = run(&mut mix, &input[R / 4..], 0, &p);
        assert!(rms(&out[R / 2 - R / 5..]) > 0.05, "голос не вернулся");
        // без галочки голос слышно и во время звука
        let mut mix = Mix::new(R);
        mix.set_pads(vec![Some((Clip { data: Arc::new(vec![0.0; R / 2]), rate: R as u32 }, 1.0))]);
        mix.play_pad(0);
        let out = run(&mut mix, &input[..R / 4], 0, &Params::default());
        assert!(rms(&out[R / 20..]) > 0.05);
    }

    #[test]
    fn voice_volume_keeps_pads() {
        let mut mix = Mix::new(R);
        mix.set_pads(vec![Some((Clip { data: Arc::new(vec![0.5; R]), rate: R as u32 }, 1.0))]);
        mix.play_pad(0);
        let p = Params { voice_gain: 0.0, ..Params::default() };
        let out = run(&mut mix, &voice(4800, 140.0), 0, &p);
        assert!((out[100] - 0.35).abs() < 1e-3, "голос выключен, саундборд слышно");
    }

    #[test]
    fn pitch_shift_moves_tone() {
        for (semi, expect) in [(12.0f32, 400.0), (-12.0, 100.0), (5.0, 200.0 * 2f64.powf(5.0 / 12.0))] {
            let input = sines(R * 2, &[200.0], 0.3);
            let mut ps = PitchShifter::new(R);
            let mut out = Vec::new();
            for block in input.chunks(480) {
                let mut b = block.to_vec();
                ps.process(&mut b, semi);
                out.extend(b);
            }
            let tail = &out[R / 2..];
            let at_new = goertzel(tail, expect);
            let at_old = goertzel(tail, 200.0);
            assert!(at_new > 20.0 * at_old, "{semi} полутонов: {expect:.0} Гц слабее, чем 200 Гц");
        }
        let input = sines(4800, &[200.0], 0.3);
        let mut same = input.clone();
        PitchShifter::new(R).process(&mut same, 0.0);
        assert_eq!(same, input, "при 0 полутонов голос не меняется");
    }

    #[test]
    fn pads_mix_and_stop() {
        let mut mix = Mix::new(R);
        let clip = Clip { data: Arc::new(vec![0.5; 24000]), rate: 24000 };
        mix.set_pads(vec![Some((clip, 1.0))]);
        mix.play_pad(0);
        let silence = vec![0.0f32; R * 3 / 2];
        let out = run(&mut mix, &silence, 0, &Params::default());
        assert!((out[100] - 0.35).abs() < 1e-3);
        assert!((out[R - 100] - 0.35).abs() < 1e-3, "звук идёт ровно 1 с");
        assert!(out[R + 100].abs() < 1e-6, "звук длиной 1 с при 24 кГц закончился");
        assert!(mix.playing_pads().is_empty());
    }
}
