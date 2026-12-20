//! 3D-логотип txmui для вкладки «О программе», сделан по образцу звезды Telegram Premium:
//! «надутый» логотип со скруглённым краем, глянцевый градиент в цветах программы, блёстки и бегущий блик.
//! Мышкой логотип поворачивается, отпустишь — пружинит обратно (Android OvershootInterpolator, 600 мс);
//! в покое сам покачивается или делает оборот, щелчок — оборот. Позади разлетаются звёздочки,
//! при отпускании они на миг ускоряются (как flingParticles в Telegram).
//! Рисуется через OpenGL (glow) в свой буфер со сглаживанием 4× и копируется в окно.

use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use eframe::egui;
use eframe::egui_glow;
use eframe::glow::{self, HasContext as _};

/// Контур логотипа (из logo.png Даниила): центр в нуле, высота 2, обход против часовой стрелки.
pub const LOGO: [[f32; 2]; 12] = [
    [-0.8325, 0.336],
    [-0.3925, 0.336],
    [-0.4925, 0.0],
    [-0.1625, 0.0],
    [-0.4925, -0.9975],
    [0.1625, -0.9975],
    [0.4975, 0.0],
    [0.1675, 0.0],
    [0.2775, 0.336],
    [0.8325, 0.336],
    [1.1625, 0.9975],
    [-1.1625, 0.9975],
];

/// Толщина логотипа и скругление края: край — половина эллипса от лица через контур к спинке.
const DEPTH: f32 = 0.40;
const ROUND: f32 = 0.085;
/// Сколько шагов в скруглении края.
const PROFILE: usize = 14;
/// Выпуклость лица: нормали отклоняются от центра, как у надутой звезды (сама поверхность плоская).
const DOME: f32 = 0.22;

type V2 = [f32; 2];
type V3 = [f32; 3];

fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn norm(a: V3) -> V3 {
    let l = dot(a, a).sqrt().max(1e-9);
    [a[0] / l, a[1] / l, a[2] / l]
}

/// Сдвиг многоугольника внутрь на `d` (по биссектрисам углов, с ограничением на острых углах).
fn inset(p: &[V2], d: f32) -> Vec<V2> {
    let n = p.len();
    (0..n)
        .map(|i| {
            let a = p[(i + n - 1) % n];
            let b = p[i];
            let c = p[(i + 1) % n];
            let e0 = [b[0] - a[0], b[1] - a[1]];
            let e1 = [c[0] - b[0], c[1] - b[1]];
            let l0 = (e0[0] * e0[0] + e0[1] * e0[1]).sqrt();
            let l1 = (e1[0] * e1[0] + e1[1] * e1[1]).sqrt();
            // для обхода против часовой стрелки внутренняя нормаль — поворот ребра влево
            let n0 = [-e0[1] / l0, e0[0] / l0];
            let n1 = [-e1[1] / l1, e1[0] / l1];
            let m = [n0[0] + n1[0], n0[1] + n1[1]];
            let ml = (m[0] * m[0] + m[1] * m[1]).sqrt().max(1e-6);
            let m = [m[0] / ml, m[1] / ml];
            let k = (d / (m[0] * n0[0] + m[1] * n0[1]).max(0.3)).min(d * 3.0);
            [b[0] + m[0] * k, b[1] + m[1] * k]
        })
        .collect()
}

/// Триангуляция простого многоугольника (обход против часовой стрелки) отсечением ушей.
fn triangulate(p: &[V2]) -> Vec<[usize; 3]> {
    let cross2 = |o: V2, a: V2, b: V2| (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
    let inside = |pt: V2, a: V2, b: V2, c: V2| cross2(a, b, pt) >= 0.0 && cross2(b, c, pt) >= 0.0 && cross2(c, a, pt) >= 0.0;
    let mut idx: Vec<usize> = (0..p.len()).collect();
    let mut out = Vec::new();
    let mut guard = 0;
    while idx.len() > 3 && guard < 10_000 {
        guard += 1;
        let n = idx.len();
        let mut cut = None;
        for i in 0..n {
            let (ia, ib, ic) = (idx[(i + n - 1) % n], idx[i], idx[(i + 1) % n]);
            let (a, b, c) = (p[ia], p[ib], p[ic]);
            if cross2(a, b, c) <= 1e-7 {
                continue;
            }
            if idx.iter().any(|&j| j != ia && j != ib && j != ic && inside(p[j], a, b, c)) {
                continue;
            }
            out.push([ia, ib, ic]);
            cut = Some(i);
            break;
        }
        match cut {
            Some(i) => {
                idx.remove(i);
            }
            None => break,
        }
    }
    if idx.len() == 3 {
        out.push([idx[0], idx[1], idx[2]]);
    }
    out
}

/// Нормаль выпуклого лица (`side` = 1 — лицо, −1 — спинка) в точке `p`.
fn dome(p: V2, side: f32) -> V3 {
    norm([DOME * p[0], DOME * p[1], side])
}

/// Вершины: позиция, нормаль, тип (0 — лицо и спинка, 1 — скруглённый край). Нормали гладкие вдоль
/// скругления и непрерывные на стыке с лицом, на углах контура — свои у каждого ребра (углы чёткие).
pub fn build_mesh() -> Vec<f32> {
    let outer: Vec<V2> = LOGO.to_vec();
    let n = outer.len();
    let rz = DEPTH / 2.0;
    // кольца скругления: φ от −90° (спинка) через 0 (контур) до +90° (лицо)
    let rings: Vec<(Vec<V2>, f32, f32)> = (0..=PROFILE)
        .map(|k| {
            let phi = -FRAC_PI_2 + PI * k as f32 / PROFILE as f32;
            let d = ROUND * (1.0 - phi.cos());
            (if d > 1e-6 { inset(&outer, d) } else { outer.clone() }, rz * phi.sin(), phi)
        })
        .collect();
    let face = inset(&outer, ROUND);
    let mut v: Vec<f32> = Vec::new();
    let mut put = |p: V3, nrm: V3, kind: f32| {
        v.extend_from_slice(&p);
        v.extend_from_slice(&nrm);
        v.push(kind);
    };
    for t in triangulate(&face) {
        let [a, b, c] = t.map(|i| face[i]);
        for p in [a, b, c] {
            put([p[0], p[1], rz], dome(p, 1.0), 0.0);
        }
        for p in [a, c, b] {
            put([p[0], p[1], -rz], dome(p, -1.0), 0.0);
        }
    }
    for i in 0..n {
        let j = (i + 1) % n;
        let e = [outer[j][0] - outer[i][0], outer[j][1] - outer[i][1]];
        let o = norm([e[1], -e[0], 0.0]);
        // нормаль эллипса (u/ROUND)² + (z/rz)² = 1, у лица плавно переходит в нормаль выпуклого лица
        let nrm = |p: V2, phi: f32| {
            let f = dome(p, if phi < 0.0 { -1.0 } else { 1.0 });
            let (wo, wf) = (phi.cos().max(0.0) / ROUND, phi.sin().abs() / rz);
            norm([o[0] * wo + f[0] * wf, o[1] * wo + f[1] * wf, f[2] * wf])
        };
        for k in 0..PROFILE {
            let (r0, z0, f0) = (&rings[k].0, rings[k].1, rings[k].2);
            let (r1, z1, f1) = (&rings[k + 1].0, rings[k + 1].1, rings[k + 1].2);
            let a = ([r0[i][0], r0[i][1], z0], nrm(r0[i], f0));
            let b = ([r0[j][0], r0[j][1], z0], nrm(r0[j], f0));
            let c = ([r1[j][0], r1[j][1], z1], nrm(r1[j], f1));
            let d = ([r1[i][0], r1[i][1], z1], nrm(r1[i], f1));
            for (p, q) in [a, b, c, a, c, d] {
                put(p, q, 1.0);
            }
        }
    }
    v
}

type M4 = [f32; 16];

fn mul(a: &M4, b: &M4) -> M4 {
    let mut r = [0.0; 16];
    for c in 0..4 {
        for rr in 0..4 {
            r[c * 4 + rr] = (0..4).map(|k| a[k * 4 + rr] * b[c * 4 + k]).sum();
        }
    }
    r
}

fn perspective(fov_y: f32, aspect: f32, near: f32, far: f32) -> M4 {
    let f = 1.0 / (fov_y / 2.0).tan();
    let mut m = [0.0; 16];
    m[0] = f / aspect;
    m[5] = f;
    m[10] = (far + near) / (near - far);
    m[11] = -1.0;
    m[14] = 2.0 * far * near / (near - far);
    m
}

fn rot_y(a: f32) -> M4 {
    let (s, c) = a.sin_cos();
    [c, 0.0, -s, 0.0, 0.0, 1.0, 0.0, 0.0, s, 0.0, c, 0.0, 0.0, 0.0, 0.0, 1.0]
}

fn rot_x(a: f32) -> M4 {
    let (s, c) = a.sin_cos();
    [1.0, 0.0, 0.0, 0.0, 0.0, c, s, 0.0, 0.0, -s, c, 0.0, 0.0, 0.0, 0.0, 1.0]
}

fn translate(x: f32, y: f32, z: f32) -> M4 {
    [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, x, y, z, 1.0]
}

fn scale(s: f32) -> M4 {
    [s, 0.0, 0.0, 0.0, 0.0, s, 0.0, 0.0, 0.0, 0.0, s, 0.0, 0.0, 0.0, 0.0, 1.0]
}

const VS: &str = r#"
IN vec3 a_pos;
IN vec3 a_nrm;
IN float a_kind;
uniform mat4 u_model;
uniform mat4 u_viewproj;
OUT vec3 v_pos;
OUT vec3 v_nrm;
OUT vec3 v_obj;
OUT float v_kind;
void main() {
    vec4 w = u_model * vec4(a_pos, 1.0);
    v_pos = w.xyz;
    v_nrm = mat3(u_model) * a_nrm;
    v_obj = a_pos;
    v_kind = a_kind;
    gl_Position = u_viewproj * w;
}
"#;

const FS: &str = r#"
IN vec3 v_pos;
IN vec3 v_nrm;
IN vec3 v_obj;
IN float v_kind;
uniform vec3 u_cam;
uniform float u_time;
uniform float u_shine;
FRAGDECL

// Мягкая студия: тёмный низ, большой софтбокс сверху, тёплый свет справа, холодный контровой слева.
vec3 env(vec3 r) {
    vec3 c = mix(vec3(0.02, 0.018, 0.02), vec3(0.15, 0.13, 0.12), smoothstep(-0.4, 0.6, r.y));
    c += vec3(1.0, 0.96, 0.9) * 1.5 * smoothstep(0.55, 0.92, r.y) * smoothstep(-0.3, 0.4, r.z);
    c += vec3(1.0, 0.70, 0.40) * 1.2 * pow(max(dot(r, normalize(vec3(0.9, 0.2, 0.45))), 0.0), 10.0);
    c += vec3(0.75, 0.80, 1.0) * 0.55 * pow(max(dot(r, normalize(vec3(-0.9, 0.35, -0.2))), 0.0), 6.0);
    return c;
}

// Градиент по логотипу в цветах программы: сверху светлое золото, к низу медь и тёмная вишня.
vec3 grad(vec3 o) {
    float t = clamp(0.52 + 0.40 * o.y - 0.16 * o.x, 0.0, 1.0);
    vec3 lo = vec3(0.42, 0.10, 0.06);
    vec3 mid = vec3(0.88, 0.38, 0.12);
    vec3 hi = vec3(1.0, 0.80, 0.42);
    return t < 0.5 ? mix(lo, mid, t * 2.0) : mix(mid, hi, t * 2.0 - 1.0);
}

float hash(vec2 p) {
    return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453);
}

void main() {
    vec3 n = normalize(v_nrm);
    vec3 v = normalize(u_cam - v_pos);
    if (dot(n, v) < 0.0) n = -n;
    float ndv = max(dot(n, v), 0.0);
    vec3 base = pow(grad(v_obj), vec3(2.2));
    vec3 L1 = normalize(vec3(-0.45, 0.75, 0.8));
    vec3 L2 = normalize(vec3(0.85, -0.1, 0.55));
    // мягкий «леденцовый» свет: обёрнутый рассеянный и насыщенные края
    float wrap = max((dot(n, L1) + 0.35) / 1.35, 0.0);
    vec3 col = base * (0.16 + 0.95 * wrap + 0.35 * max(dot(n, L2), 0.0));
    col += base * 0.4 * pow(1.0 - ndv, 2.0);
    // лаковое покрытие: отражение студии по Френелю и два блика
    float fres = 0.04 + 0.96 * pow(1.0 - ndv, 5.0);
    col += env(reflect(-v, n)) * mix(0.10, 1.0, fres);
    col += vec3(1.0, 0.97, 0.92) * pow(max(dot(n, normalize(L1 + v)), 0.0), 80.0) * 1.4;
    col += vec3(1.0, 0.80, 0.60) * pow(max(dot(n, normalize(L2 + v)), 0.0), 30.0) * 0.35;
    // блёстки: редкие точки мерцают каждая в своём ритме
    vec2 g = v_obj.xy * 34.0;
    vec2 cell = floor(g);
    float h = hash(cell + floor(v_obj.z * 6.0 + 0.5) * 17.0);
    vec2 f = fract(g) - 0.5 - (vec2(hash(cell + 3.1), hash(cell + 7.7)) - 0.5) * 0.5;
    float twinkle = pow(max(0.0, sin(u_time * (1.5 + 3.0 * h) + h * 40.0)), 16.0);
    col += vec3(1.0, 0.95, 0.85) * smoothstep(0.22, 0.0, length(f)) * twinkle * step(0.86, h) * 1.2;
    // бегущий блик по диагонали
    float band = v_obj.x * 0.62 + v_obj.y * 0.78 - u_shine;
    col += vec3(1.0, 0.93, 0.82) * 0.6 * exp(-band * band * 14.0) * (0.35 + 0.65 * ndv);
    col = col / (col + vec3(0.85)) * 1.6;
    col = pow(max(col, vec3(0.0)), vec3(1.0 / 2.2));
    FRAGCOLOR = vec4(col, 1.0);
}
"#;

const BG_VS: &str = r#"
OUT vec2 v_uv;
void main() {
    vec2 p = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
    v_uv = p;
    gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}
"#;

// Фон: тёплое свечение за логотипом и звёздочки, которые вылетают из-за него и гаснут.
// Положение звёздочки — функция «часов» u_ptime: когда часы идут быстрее, звёздочки разлетаются быстрее.
const BG_FS: &str = r#"
IN vec2 v_uv;
uniform vec3 u_card;
uniform vec2 u_aspect;
uniform float u_time;
uniform float u_ptime;
FRAGDECL

float hash1(float n) {
    return fract(sin(n * 12.9898) * 43758.5453);
}

void main() {
    vec2 q = (v_uv - vec2(0.5)) * u_aspect;
    vec3 col = u_card;
    col += vec3(0.11, 0.06, 0.03) * smoothstep(0.65, 0.0, length(q));
    vec3 sp = vec3(0.0);
    for (int i = 0; i < 44; i++) {
        float fi = float(i);
        float life = 2.4 + 1.8 * hash1(fi + 0.37);
        float t = u_ptime / life + hash1(fi + 5.1);
        float age = fract(t);
        float s = fi * 7.13 + floor(t) * 3.71;
        float ang = 6.2831853 * hash1(s);
        float dist = 0.12 + 0.10 * hash1(s + 1.3) + (0.35 + 0.55 * hash1(s + 2.9)) * age;
        vec2 pos = vec2(cos(ang), sin(ang)) * dist * vec2(1.35, 1.0);
        float size = (0.010 + 0.016 * hash1(s + 4.4)) * (1.0 - 0.35 * age);
        vec2 p = abs(q - pos) / size;
        if (p.x > 1.2 || p.y > 1.2) continue;
        float star = max(0.0, 1.0 - sqrt(p.x) - sqrt(p.y));
        star = star * star * 2.0 + exp(-dot(p, p) * 18.0);
        float alpha = smoothstep(0.0, 0.12, age) * (1.0 - smoothstep(0.55, 1.0, age));
        float tw = 0.7 + 0.3 * sin(u_time * (3.0 + 4.0 * hash1(s + 6.6)) + fi);
        sp += mix(vec3(1.0, 0.86, 0.6), vec3(1.0, 0.98, 0.94), hash1(s + 8.8)) * star * alpha * tw;
    }
    col += sp * 0.9;
    float edge = smoothstep(0.42, 0.5, max(abs(v_uv.x - 0.5), abs(v_uv.y - 0.5)));
    col = mix(col, u_card, edge);
    FRAGCOLOR = vec4(col, 1.0);
}
"#;

fn shader_source(header: &str, new_iface: bool, body: &str, vertex: bool) -> String {
    let mut s = String::from(header);
    if header.contains("es") {
        s.push_str("precision highp float;\n");
    }
    // сначала выход фрагментного шейдера, потом входы/выходы (иначе «FRAGCOLOR» задело бы замену «OUT »)
    let body = if new_iface {
        body.replace("FRAGDECL", "out vec4 frag_color;").replace("FRAGCOLOR", "frag_color").replace("IN ", "in ").replace("OUT ", "out ")
    } else {
        let b = body.replace("FRAGDECL", "").replace("FRAGCOLOR", "gl_FragColor");
        if vertex { b.replace("IN ", "attribute ").replace("OUT ", "varying ") } else { b.replace("IN ", "varying ") }
    };
    s.push_str(&body);
    s
}

unsafe fn program(gl: &glow::Context, vs: &str, fs: &str) -> Result<glow::Program, String> {
    let version = egui_glow::ShaderVersion::get(gl);
    let header = version.version_declaration();
    let new_iface = version.is_new_shader_interface();
    unsafe {
        let prog = gl.create_program()?;
        let mut shaders = Vec::new();
        for (kind, src, vertex) in [(glow::VERTEX_SHADER, vs, true), (glow::FRAGMENT_SHADER, fs, false)] {
            let sh = gl.create_shader(kind)?;
            gl.shader_source(sh, &shader_source(header, new_iface, src, vertex));
            gl.compile_shader(sh);
            if !gl.get_shader_compile_status(sh) {
                return Err(gl.get_shader_info_log(sh));
            }
            gl.attach_shader(prog, sh);
            shaders.push(sh);
        }
        gl.bind_attrib_location(prog, 0, "a_pos");
        gl.bind_attrib_location(prog, 1, "a_nrm");
        gl.bind_attrib_location(prog, 2, "a_kind");
        gl.link_program(prog);
        if !gl.get_program_link_status(prog) {
            return Err(gl.get_program_info_log(prog));
        }
        for sh in shaders {
            gl.detach_shader(prog, sh);
            gl.delete_shader(sh);
        }
        Ok(prog)
    }
}

struct Target {
    fbo: glow::Framebuffer,
    color: glow::Renderbuffer,
    depth: glow::Renderbuffer,
    size: (i32, i32),
}

/// Ресурсы OpenGL логотипа: создаются при первом кадре вкладки, живут до выхода.
pub struct LogoGl {
    prog: glow::Program,
    bg: glow::Program,
    vao: glow::VertexArray,
    bg_vao: glow::VertexArray,
    vbo: glow::Buffer,
    count: i32,
    samples: i32,
    target: Option<Target>,
}

impl LogoGl {
    pub fn new(gl: &glow::Context) -> Result<Self, String> {
        unsafe {
            let prog = program(gl, VS, FS)?;
            let bg = program(gl, BG_VS, BG_FS)?;
            let data = build_mesh();
            let vao = gl.create_vertex_array()?;
            let bg_vao = gl.create_vertex_array()?;
            let vbo = gl.create_buffer()?;
            gl.bind_vertex_array(Some(vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
            let bytes: Vec<u8> = data.iter().flat_map(|f| f.to_le_bytes()).collect();
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &bytes, glow::STATIC_DRAW);
            let stride = 7 * 4;
            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_f32(0, 3, glow::FLOAT, false, stride, 0);
            gl.enable_vertex_attrib_array(1);
            gl.vertex_attrib_pointer_f32(1, 3, glow::FLOAT, false, stride, 12);
            gl.enable_vertex_attrib_array(2);
            gl.vertex_attrib_pointer_f32(2, 1, glow::FLOAT, false, stride, 24);
            gl.bind_vertex_array(None);
            gl.bind_buffer(glow::ARRAY_BUFFER, None);
            let samples = gl.get_parameter_i32(glow::MAX_SAMPLES).clamp(1, 4);
            Ok(Self { prog, bg, vao, bg_vao, vbo, count: (data.len() / 7) as i32, samples, target: None })
        }
    }

    unsafe fn target(&mut self, gl: &glow::Context, w: i32, h: i32) -> Result<glow::Framebuffer, String> {
        if let Some(t) = &self.target {
            if t.size == (w, h) {
                return Ok(t.fbo);
            }
        }
        unsafe {
            if let Some(t) = self.target.take() {
                gl.delete_framebuffer(t.fbo);
                gl.delete_renderbuffer(t.color);
                gl.delete_renderbuffer(t.depth);
            }
            let fbo = gl.create_framebuffer()?;
            let color = gl.create_renderbuffer()?;
            let depth = gl.create_renderbuffer()?;
            gl.bind_renderbuffer(glow::RENDERBUFFER, Some(color));
            gl.renderbuffer_storage_multisample(glow::RENDERBUFFER, self.samples, glow::RGBA8, w, h);
            gl.bind_renderbuffer(glow::RENDERBUFFER, Some(depth));
            gl.renderbuffer_storage_multisample(glow::RENDERBUFFER, self.samples, glow::DEPTH_COMPONENT24, w, h);
            gl.bind_renderbuffer(glow::RENDERBUFFER, None);
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::RENDERBUFFER, Some(color));
            gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::DEPTH_ATTACHMENT, glow::RENDERBUFFER, Some(depth));
            let status = gl.check_framebuffer_status(glow::FRAMEBUFFER);
            if status != glow::FRAMEBUFFER_COMPLETE {
                return Err(format!("framebuffer 0x{status:x}"));
            }
            self.target = Some(Target { fbo, color, depth, size: (w, h) });
            Ok(fbo)
        }
    }

    /// Рисует логотип в прямоугольник вкладки. `card` — цвет карточки вокруг (края фона совпадают с ним).
    pub fn paint(&mut self, gl: &glow::Context, info: &egui::PaintCallbackInfo, pose: &Pose, time: f32, card: [f32; 3]) -> Result<(), String> {
        let vp = info.viewport_in_pixels();
        let clip = info.clip_rect_in_pixels();
        let (w, h) = (vp.width_px.max(1), vp.height_px.max(1));
        unsafe {
            let screen = gl.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING);
            let fbo = self.target(gl, w, h)?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            gl.viewport(0, 0, w, h);
            gl.disable(glow::SCISSOR_TEST);
            gl.disable(glow::BLEND);
            gl.disable(glow::CULL_FACE);
            gl.color_mask(true, true, true, true);
            gl.depth_mask(true);
            gl.clear_color(card[0], card[1], card[2], 1.0);
            gl.clear_depth_f32(1.0);
            gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);

            gl.disable(glow::DEPTH_TEST);
            gl.use_program(Some(self.bg));
            let aspect = w as f32 / h as f32;
            gl.uniform_3_f32(gl.get_uniform_location(self.bg, "u_card").as_ref(), card[0], card[1], card[2]);
            gl.uniform_2_f32(gl.get_uniform_location(self.bg, "u_aspect").as_ref(), aspect.max(1.0), (1.0 / aspect).max(1.0));
            gl.uniform_1_f32(gl.get_uniform_location(self.bg, "u_time").as_ref(), time);
            gl.uniform_1_f32(gl.get_uniform_location(self.bg, "u_ptime").as_ref(), pose.ptime);
            gl.bind_vertex_array(Some(self.bg_vao));
            gl.draw_arrays(glow::TRIANGLES, 0, 3);

            gl.enable(glow::DEPTH_TEST);
            gl.depth_func(glow::LESS);
            gl.use_program(Some(self.prog));
            let cam = [0.0f32, 0.0, 6.2];
            let fov = if aspect >= 1.0 { 0.62 } else { 0.62 / aspect };
            let proj = perspective(fov, aspect, 0.1, 50.0);
            let view = translate(-cam[0], -cam[1], -cam[2]);
            let bob = (time * 1.1).sin() * 0.04;
            let model = mul(&translate(0.0, bob, 0.0), &mul(&rot_x(pose.pitch), &mul(&rot_y(pose.yaw), &scale(pose.scale))));
            let viewproj = mul(&proj, &view);
            gl.uniform_matrix_4_f32_slice(gl.get_uniform_location(self.prog, "u_model").as_ref(), false, &model);
            gl.uniform_matrix_4_f32_slice(gl.get_uniform_location(self.prog, "u_viewproj").as_ref(), false, &viewproj);
            gl.uniform_3_f32(gl.get_uniform_location(self.prog, "u_cam").as_ref(), cam[0], cam[1], cam[2]);
            gl.uniform_1_f32(gl.get_uniform_location(self.prog, "u_time").as_ref(), time);
            gl.uniform_1_f32(gl.get_uniform_location(self.prog, "u_shine").as_ref(), pose.shine);
            gl.bind_vertex_array(Some(self.vao));
            gl.draw_arrays(glow::TRIANGLES, 0, self.count);
            gl.bind_vertex_array(None);
            gl.disable(glow::DEPTH_TEST);

            // Сглаженную картинку — в окно, в пределах видимой части вкладки.
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(fbo));
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, screen);
            gl.enable(glow::SCISSOR_TEST);
            gl.scissor(clip.left_px, clip.from_bottom_px, clip.width_px.max(0), clip.height_px.max(0));
            gl.blit_framebuffer(0, 0, w, h, vp.left_px, vp.from_bottom_px, vp.left_px + w, vp.from_bottom_px + h, glow::COLOR_BUFFER_BIT, glow::NEAREST);
            gl.bind_framebuffer(glow::FRAMEBUFFER, screen);
        }
        Ok(())
    }

    pub fn destroy(&mut self, gl: &glow::Context) {
        unsafe {
            gl.delete_program(self.prog);
            gl.delete_program(self.bg);
            gl.delete_vertex_array(self.vao);
            gl.delete_vertex_array(self.bg_vao);
            gl.delete_buffer(self.vbo);
            if let Some(t) = self.target.take() {
                gl.delete_framebuffer(t.fbo);
                gl.delete_renderbuffer(t.color);
                gl.delete_renderbuffer(t.depth);
            }
        }
    }
}

/// Положение логотипа на этот кадр.
pub struct Pose {
    pub yaw: f32,
    pub pitch: f32,
    pub scale: f32,
    /// Где бегущий блик (вне −2,6…3 его не видно).
    pub shine: f32,
    /// «Часы» звёздочек.
    pub ptime: f32,
}

/// Что сделала мышь за кадр.
#[derive(Default, Clone, Copy)]
pub struct Input {
    pub drag: Option<egui::Vec2>,
    pub released: bool,
    pub clicked: bool,
}

/// Анимация в покое.
enum Idle {
    /// Покачивание: поворот туда-обратно и лёгкий наклон.
    Wobble { t: f32, dur: f32, yaw: f32, pitch: f32 },
    /// Полный оборот.
    Turn { t: f32, dur: f32 },
}

/// Android OvershootInterpolator с натяжением 2: к концу чуть проскакивает за 1 и возвращается.
fn overshoot(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0) - 1.0;
    t * t * (3.0 * t + 2.0) + 1.0
}

fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (2.0 - 2.0 * t).powi(3) / 2.0 }
}

/// Угол в пределах (−π, π].
fn wrap(a: f32) -> f32 {
    let a = a.rem_euclid(TAU);
    if a > PI { a - TAU } else { a }
}

/// Движение логотипа как у звезды Telegram Premium.
pub struct Spin {
    yaw: f32,
    pitch: f32,
    turn: f32,
    /// Пружина обратно: с какого поворота и сколько прошло (0…1 за 600 мс).
    back: Option<(f32, f32, f32)>,
    idle: Option<Idle>,
    idle_in: f32,
    appear: f32,
    speed: f32,
    /// Ускорение звёздочек: с какой скорости, до какой, сколько прошло (0…1 за 600 мс).
    fling: Option<(f32, f32, f32)>,
    ptime: f32,
    shine: f32,
    seen: Option<Instant>,
    rng: u32,
    pub gl: Arc<Mutex<Option<Result<LogoGl, String>>>>,
}

impl Spin {
    pub fn new() -> Self {
        Self {
            yaw: 0.0,
            pitch: 0.0,
            turn: 0.0,
            back: None,
            idle: None,
            idle_in: 2.0,
            appear: 0.0,
            speed: 1.0,
            fling: None,
            ptime: 0.0,
            shine: 3.0,
            seen: None,
            rng: 0x9e37_79b9,
            gl: Arc::new(Mutex::new(None)),
        }
    }

    fn rand(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        (self.rng >> 8) as f32 / (1u32 << 24) as f32
    }

    fn fling(&mut self, peak: f32) {
        self.fling = Some((self.speed, peak, 0.0));
    }

    /// Кадр вкладки: мышь из ответа egui, `dt` — секунды с прошлого кадра.
    pub fn update(&mut self, resp: &egui::Response, dt: f32) {
        // вкладку открыли снова — логотип появляется заново
        let now = Instant::now();
        if self.seen.is_none_or(|t| now.duration_since(t).as_secs_f32() > 0.3) {
            self.restart();
        }
        self.seen = Some(now);
        let input = Input { drag: resp.dragged().then(|| resp.drag_delta()), released: resp.drag_stopped(), clicked: resp.clicked() };
        self.step(input, dt);
    }

    fn restart(&mut self) {
        let rng = self.rng;
        let gl = self.gl.clone();
        *self = Self { rng, gl, ..Self::new() };
        self.fling(6.0);
    }

    /// Один шаг анимации (без egui — для проверки).
    pub fn step(&mut self, input: Input, dt: f32) {
        let dt = dt.clamp(0.0, 0.05);
        self.appear = (self.appear + dt / 0.7).min(1.0);
        if let Some(d) = input.drag {
            // тянешь — поворачивается за мышью, всё остальное прерывается
            if self.back.is_some() || self.idle.is_some() {
                self.yaw = wrap(self.yaw + self.turn);
                self.turn = 0.0;
                self.back = None;
                self.idle = None;
            }
            self.yaw += d.x * 0.0105;
            self.pitch = (self.pitch + d.y * 0.0105).clamp(-0.7, 0.7);
            self.idle_in = 2.5;
        }
        if input.released {
            self.yaw = wrap(self.yaw);
            let sum = (self.yaw.abs() + self.pitch.abs()).to_degrees();
            self.fling(if sum < 60.0 { 5.0 } else if sum < 180.0 { 9.0 } else { 15.0 });
            self.back = Some((self.yaw, self.pitch, 0.0));
            self.idle_in = 2.0;
        }
        if input.clicked && self.idle.is_none() {
            self.idle = Some(Idle::Turn { t: 0.0, dur: 1.1 });
            self.fling(9.0);
        }
        if let Some((y0, p0, t)) = self.back.as_mut() {
            *t = (*t + dt / 0.6).min(1.0);
            let k = 1.0 - overshoot(*t);
            (self.yaw, self.pitch) = (*y0 * k, *p0 * k);
            if *t >= 1.0 {
                self.back = None;
                (self.yaw, self.pitch) = (0.0, 0.0);
            }
        }
        // в покое: через 2–4,5 с покачивание или оборот, иногда пробегает блик
        if input.drag.is_none() && self.back.is_none() && self.idle.is_none() && self.appear >= 1.0 {
            self.idle_in -= dt;
            if self.idle_in <= 0.0 {
                let turn = self.rand() < 0.3;
                let side = if self.rand() < 0.5 { -1.0 } else { 1.0 };
                self.idle = Some(if turn {
                    Idle::Turn { t: 0.0, dur: 1.3 }
                } else {
                    Idle::Wobble { t: 0.0, dur: 1.8, yaw: side * (0.35 + 0.2 * self.rand()), pitch: 0.12 + 0.1 * self.rand() }
                });
                if turn {
                    self.fling(5.0);
                }
                if self.rand() < 0.6 {
                    self.shine = -2.6;
                }
            }
        }
        let mut done = false;
        match self.idle.as_mut() {
            Some(Idle::Wobble { t, dur, yaw, pitch }) => {
                *t = (*t + dt / *dur).min(1.0);
                let k = *t;
                self.yaw = *yaw * (TAU * k).sin() * (1.0 - 0.35 * k);
                self.pitch = *pitch * (PI * k).sin();
                done = k >= 1.0;
            }
            Some(Idle::Turn { t, dur }) => {
                *t = (*t + dt / *dur).min(1.0);
                self.turn = TAU * ease_in_out(*t);
                done = *t >= 1.0;
            }
            None => {}
        }
        if done {
            self.idle = None;
            self.turn = 0.0;
            (self.yaw, self.pitch) = (0.0, 0.0);
            self.idle_in = 2.0 + 2.5 * self.rand();
        }
        // звёздочки: треугольный рывок скорости за 600 мс и обратно к обычной
        if let Some((from, peak, t)) = self.fling.as_mut() {
            *t = (*t + dt / 0.6).min(1.0);
            let k = *t;
            self.speed = if k < 0.5 { *from + (*peak - *from) * k * 2.0 } else { 1.0 + (*peak - 1.0) * (2.0 - 2.0 * k) };
            if k >= 1.0 {
                self.fling = None;
                self.speed = 1.0;
            }
        }
        self.ptime += dt * self.speed;
        if self.shine < 3.0 {
            self.shine += dt * 4.2;
        }
    }

    pub fn pose(&self) -> Pose {
        let a = self.appear;
        Pose {
            yaw: self.yaw + self.turn - 1.4 * (1.0 - a).powi(3),
            pitch: self.pitch,
            scale: 0.55 + 0.45 * overshoot(a),
            shine: self.shine,
            ptime: self.ptime,
        }
    }

    /// Логотип стоит ровно и ничего не играет (для проверки).
    #[cfg(test)]
    fn at_rest(&self) -> bool {
        self.back.is_none() && self.idle.is_none() && self.yaw == 0.0 && self.pitch == 0.0 && self.turn == 0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mesh_is_closed_and_sane() {
        let v = build_mesh();
        assert_eq!(v.len() % 21, 0, "тройки вершин по 7 чисел");
        let tris = v.len() / 21;
        // 12 вершин: лицо и спинка по 10 треугольников, скруглённый край 12 рёбер × 14 шагов × 2
        assert_eq!(tris, 10 * 2 + 12 * PROFILE * 2);
        assert!(v.iter().all(|x| x.is_finite()));
        for t in v.chunks(7) {
            let n = [t[3], t[4], t[5]];
            assert!((dot(n, n) - 1.0).abs() < 1e-3);
            assert!(t[0].abs() <= 1.2 && t[1].abs() <= 1.05 && t[2].abs() <= DEPTH / 2.0 + 1e-4);
        }
        // нормали края смотрят наружу от середины толщины, у лица — совпадают с нормалью лица
        for t in v.chunks(7).filter(|t| t[6] > 0.5) {
            assert!(t[2] * t[5] >= -1e-4, "нормаль края смотрит внутрь");
        }
    }

    #[test]
    fn rounded_rings_stay_simple() {
        let area = |p: &[V2]| p.iter().enumerate().map(|(i, a)| { let b = p[(i + 1) % p.len()]; a[0] * b[1] - b[0] * a[1] }).sum::<f32>() / 2.0;
        let crosses = |a: V2, b: V2, c: V2, d: V2| {
            let o = |p: V2, q: V2, r: V2| (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]);
            o(a, b, c) * o(a, b, d) < 0.0 && o(c, d, a) * o(c, d, b) < 0.0
        };
        let inner = inset(&LOGO, ROUND);
        assert!(area(&inner) > 0.0 && area(&inner) < area(&LOGO));
        let n = inner.len();
        for i in 0..n {
            for j in i + 2..n {
                if (j + 1) % n == i {
                    continue;
                }
                assert!(!crosses(inner[i], inner[(i + 1) % n], inner[j], inner[(j + 1) % n]), "контур лица пересекает себя: рёбра {i} и {j}");
            }
        }
        assert_eq!(triangulate(&inner).len(), n - 2);
    }

    #[test]
    fn springs_back_with_overshoot() {
        let mut s = Spin::new();
        for _ in 0..60 {
            s.step(Input::default(), 1.0 / 60.0);
        }
        // тянем вправо на 120 пикселей и отпускаем
        s.step(Input { drag: Some(egui::vec2(120.0, 0.0)), ..Default::default() }, 1.0 / 60.0);
        assert!((s.pose().yaw - 1.26).abs() < 0.01);
        s.step(Input { released: true, ..Default::default() }, 1.0 / 60.0);
        let mut min_yaw = f32::MAX;
        for _ in 0..40 {
            s.step(Input::default(), 1.0 / 60.0);
            min_yaw = min_yaw.min(s.yaw);
        }
        assert!(min_yaw < -0.05, "пружина не проскочила за ноль: {min_yaw}");
        assert!(s.at_rest(), "через 0,7 с логотип не вернулся");
        // звёздочки на отпускании разогнались и успокоились
        assert_eq!(s.speed, 1.0);
    }

    #[test]
    fn idles_and_spins_on_click() {
        let mut s = Spin::new();
        let mut moved = false;
        for _ in 0..(60 * 8) {
            s.step(Input::default(), 1.0 / 60.0);
            moved |= s.yaw != 0.0 || s.turn != 0.0;
        }
        assert!(moved, "за 8 с в покое логотип ни разу не шевельнулся");
        let mut s = Spin::new();
        for _ in 0..60 {
            s.step(Input::default(), 1.0 / 60.0);
        }
        s.step(Input { clicked: true, ..Default::default() }, 1.0 / 60.0);
        let mut max_turn = 0.0f32;
        for _ in 0..70 {
            s.step(Input::default(), 1.0 / 60.0);
            max_turn = max_turn.max(s.turn);
        }
        assert!(max_turn > 6.0, "щелчок не дал оборот: {max_turn}");
        assert!((wrap(3.0 * PI) - PI).abs() < 1e-4);
        assert!((wrap(-3.5 * PI) - 0.5 * PI).abs() < 1e-4);
    }
}
