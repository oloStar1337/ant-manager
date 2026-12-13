//! «Жидкое стекло» на шейдерах (в духе macOS Tahoe / iOS 26).
//!
//! Каждая стеклянная поверхность рисуется вставкой `egui::PaintCallback`
//! в общий поток фигур. В момент отрисовки вставки в кадре уже нарисовано
//! всё, что лежит *под* поверхностью (фон, карточка под кнопкой и т. д.).
//! Рендерер:
//! 1. копирует этот участок кадра в текстуру (`glBlitFramebuffer`, заодно
//!    «разрешает» MSAA) и строит для неё mip-уровни — это дешёвое размытие;
//! 2. рисует поверх поверхности шейдер, который:
//!    - размывает фон (сэмплы с нужного mip-уровня + 9 точек),
//!    - преломляет его у краёв, как толстая линза со скруглённой фаской,
//!    - даёт лёгкую радужную кайму (разное преломление каналов),
//!    - поднимает насыщенность и тонирует, как стекло Apple,
//!    - рисует блик по кромке со стороны света и отражённый с обратной.
//!
//! Если OpenGL 3.1 / GLSL 1.40 недоступен или шейдер не собрался,
//! [`available`] вернёт `false`, и интерфейс рисует прежнее «стекло» из
//! градиентов.

use eframe::egui::{self, Color32, Rect, Shape};
use eframe::egui_glow;
use eframe::glow::{self, HasContext};
use std::sync::{Arc, Mutex, OnceLock};

static RENDERER: OnceLock<Mutex<LensRenderer>> = OnceLock::new();

/// Параметры стеклянной поверхности (размеры — в пунктах egui).
#[derive(Clone, Copy, Debug)]
pub struct LensStyle {
    pub radius: f32,
    /// Сила размытия фона (≈ радиус размытия, пункты).
    pub blur: f32,
    /// Насколько сильно фаска сдвигает изображение (пункты).
    pub refraction: f32,
    /// Ширина преломляющей фаски у края (пункты).
    pub bezel: f32,
    /// Цвет тонировки (без premultiply) и её сила 0..1.
    pub tint: [f32; 3],
    pub tint_amount: f32,
    /// Насыщенность того, что видно сквозь стекло (1 = как есть).
    pub saturation: f32,
    /// Яркость бликов по кромке.
    pub rim: f32,
    /// Сдвиг яркости (+ светлее, − темнее).
    pub lift: f32,
    /// Радужная кайма у края (0 = выкл).
    pub dispersion: f32,
    /// Тонкий тёмный контур снаружи — для читаемости в светлой теме.
    pub outline: f32,
}

impl LensStyle {
    pub fn tinted(mut self, c: Color32, amount: f32) -> Self {
        let [r, g, b, _] = c.to_srgba_unmultiplied();
        self.tint = [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0];
        self.tint_amount = amount.clamp(0.0, 1.0);
        self
    }
}

/// Шейдерное стекло готово к работе.
pub fn available() -> bool {
    RENDERER.get().is_some()
}

/// Подготовить шейдеры. Вызывается один раз при создании окна.
pub fn init(gl: Option<&Arc<glow::Context>>) -> Result<(), String> {
    if std::env::var_os("ANT_UI_NO_LENS").is_some() {
        return Err("отключено ANT_UI_NO_LENS".into());
    }
    let gl = gl.ok_or("нет OpenGL-контекста")?;
    let renderer = unsafe { LensRenderer::new(gl)? };
    RENDERER
        .set(Mutex::new(renderer))
        .map_err(|_| "уже инициализировано".to_string())
}

/// Фигура-вставка: стеклянная поверхность в `rect`. Её нужно добавить в
/// painter *до* содержимого поверхности (текста, иконок).
pub fn shape(rect: Rect, style: LensStyle) -> Shape {
    let cb = egui_glow::CallbackFn::new(move |info, painter| {
        let Some(r) = RENDERER.get() else { return };
        if let Ok(mut r) = r.lock() {
            unsafe { r.draw(painter.gl(), painter.intermediate_fbo(), &info, rect, &style) };
        }
    });
    Shape::Callback(egui::PaintCallback {
        // +2 пункта: сглаженный край и внешний контур не обрезаются.
        rect: rect.expand(2.0),
        callback: Arc::new(cb),
    })
}

struct LensRenderer {
    program: glow::Program,
    vao: glow::VertexArray,
    fbo: glow::Framebuffer,
    tex: glow::Texture,
    tex_size: (i32, i32),
    u: Uniforms,
}

struct Uniforms {
    tex: Option<glow::UniformLocation>,
    rect: Option<glow::UniformLocation>,
    region: Option<glow::UniformLocation>,
    radius: Option<glow::UniformLocation>,
    lod: Option<glow::UniformLocation>,
    refract: Option<glow::UniformLocation>,
    bezel: Option<glow::UniformLocation>,
    tint: Option<glow::UniformLocation>,
    sat: Option<glow::UniformLocation>,
    rim: Option<glow::UniformLocation>,
    lift: Option<glow::UniformLocation>,
    disp: Option<glow::UniformLocation>,
    outline: Option<glow::UniformLocation>,
    px: Option<glow::UniformLocation>,
}

const VERT: &str = r#"
const vec2 POS[4] = vec2[4](vec2(-1.0, -1.0), vec2(1.0, -1.0), vec2(-1.0, 1.0), vec2(1.0, 1.0));
void main() {
    gl_Position = vec4(POS[gl_VertexID], 0.0, 1.0);
}
"#;

const FRAG: &str = r#"
uniform sampler2D u_tex;
uniform vec4  u_rect;     // поверхность: x, y (низ-лево, px кадра), w, h
uniform vec4  u_region;   // скопированный участок кадра: x, y, w, h
uniform float u_radius;   // px
uniform float u_lod;      // mip-уровень размытия
uniform float u_refract;  // px
uniform float u_bezel;    // px
uniform vec4  u_tint;     // rgb + сила
uniform float u_sat;
uniform float u_rim;
uniform float u_lift;
uniform float u_disp;
uniform float u_outline;
uniform float u_px;       // пикселей в пункте
out vec4 o_color;

float sd_round(vec2 p, vec2 b, float r) {
    vec2 q = abs(p) - b + r;
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
}

vec2 to_uv(vec2 fb) {
    return clamp((fb - u_region.xy) / u_region.zw, vec2(0.0), vec2(1.0));
}

// Размытие: mip-уровень + 9 точек вокруг, чтобы не было «квадратиков».
vec3 blurred(vec2 fb) {
    vec2 uv = to_uv(fb);
    vec2 s = exp2(u_lod) / u_region.zw;
    vec3 c = textureLod(u_tex, uv, u_lod).rgb * 0.25;
    c += textureLod(u_tex, uv + vec2( s.x, 0.0), u_lod).rgb * 0.125;
    c += textureLod(u_tex, uv + vec2(-s.x, 0.0), u_lod).rgb * 0.125;
    c += textureLod(u_tex, uv + vec2(0.0,  s.y), u_lod).rgb * 0.125;
    c += textureLod(u_tex, uv + vec2(0.0, -s.y), u_lod).rgb * 0.125;
    c += textureLod(u_tex, uv + s, u_lod).rgb * 0.0625;
    c += textureLod(u_tex, uv - s, u_lod).rgb * 0.0625;
    c += textureLod(u_tex, uv + vec2(s.x, -s.y), u_lod).rgb * 0.0625;
    c += textureLod(u_tex, uv + vec2(-s.x, s.y), u_lod).rgb * 0.0625;
    return c;
}

void main() {
    vec2 p  = gl_FragCoord.xy;
    vec2 hb = u_rect.zw * 0.5;
    vec2 c  = u_rect.xy + hb;
    float r = min(u_radius, min(hb.x, hb.y));
    float d = sd_round(p - c, hb, r);

    // Внешний тонкий контур (светлая тема) — чуть за краем.
    float edge_aa = clamp(0.5 - d, 0.0, 1.0);
    float outer = clamp(1.0 - abs(d - 0.5 * u_px) / (0.75 * u_px), 0.0, 1.0) * u_outline;
    if (edge_aa <= 0.0 && outer <= 0.0) discard;

    // Нормаль края из градиента SDF.
    float e = 0.75;
    vec2 g = vec2(
        sd_round(p - c + vec2(e, 0.0), hb, r) - sd_round(p - c - vec2(e, 0.0), hb, r),
        sd_round(p - c + vec2(0.0, e), hb, r) - sd_round(p - c - vec2(0.0, e), hb, r));
    vec2 n = g / max(length(g), 1e-4);

    // Профиль фаски: 0 в глубине, 1 у самого края; круговая «линза».
    float inside = max(-d, 0.0);
    float t = clamp(1.0 - inside / max(u_bezel, 1.0), 0.0, 1.0);
    float bend = 1.0 - sqrt(max(1.0 - t * t, 0.0));

    // Преломление: у края видно то, что ближе к центру (как в толстом стекле).
    vec2 off = -n * u_refract * bend;
    vec3 col;
    if (u_disp > 0.0) {
        float k = u_disp * bend;
        col.r = blurred(p + off * (1.0 + k)).r;
        col.g = blurred(p + off).g;
        col.b = blurred(p + off * (1.0 - k)).b;
    } else {
        col = blurred(p + off);
    }

    // Насыщенность и тонировка «как у Apple».
    float l = dot(col, vec3(0.2126, 0.7152, 0.0722));
    col = mix(vec3(l), col, u_sat);
    col = mix(col, u_tint.rgb, u_tint.a);
    col = clamp(col + u_lift, 0.0, 1.0);

    // Свет сверху-слева (y вверх в координатах кадра).
    vec2 L = normalize(vec2(-0.55, 0.84));
    float facing = dot(n, L);
    float rim_band = 1.0 - smoothstep(0.0, 1.6 * u_px, inside);
    float bevel = t * t * t;
    float spec = rim_band * (0.30 + 0.70 * max(facing, 0.0))   // кромка к свету
               + rim_band * 0.45 * max(-facing, 0.0)          // отражённый свет снизу
               + bevel * 0.22 * max(facing, 0.0);             // мягкое свечение фаски
    // Лёгкий блик по верху поверхности.
    float ty = clamp((p.y - u_rect.y) / max(u_rect.w, 1.0), 0.0, 1.0);
    spec += 0.05 * smoothstep(0.55, 1.0, ty);
    col += vec3(spec) * u_rim;

    col = clamp(col, 0.0, 1.0);
    // Контур снаружи: тёмный полупрозрачный.
    vec4 inner = vec4(col * edge_aa, edge_aa);
    vec4 line = vec4(vec3(0.0), outer * 0.16);
    o_color = inner + line * (1.0 - inner.a);
}
"#;

impl LensRenderer {
    unsafe fn new(gl: &glow::Context) -> Result<Self, String> {
        let ver = egui_glow::ShaderVersion::get(gl);
        if !matches!(
            ver,
            egui_glow::ShaderVersion::Gl140 | egui_glow::ShaderVersion::Es300
        ) {
            return Err(format!("нужен GLSL 1.40 / ES 3.0, а есть {ver:?}"));
        }
        let header = format!(
            "{}{}",
            ver.version_declaration(),
            if ver.is_embedded() { "precision highp float;\n" } else { "" }
        );
        let program = gl.create_program()?;
        let mut shaders = Vec::new();
        for (kind, src) in [(glow::VERTEX_SHADER, VERT), (glow::FRAGMENT_SHADER, FRAG)] {
            let s = gl.create_shader(kind)?;
            gl.shader_source(s, &format!("{header}{src}"));
            gl.compile_shader(s);
            if !gl.get_shader_compile_status(s) {
                let log = gl.get_shader_info_log(s);
                gl.delete_shader(s);
                gl.delete_program(program);
                return Err(format!("шейдер не собрался: {log}"));
            }
            gl.attach_shader(program, s);
            shaders.push(s);
        }
        gl.link_program(program);
        for s in shaders {
            gl.detach_shader(program, s);
            gl.delete_shader(s);
        }
        if !gl.get_program_link_status(program) {
            let log = gl.get_program_info_log(program);
            gl.delete_program(program);
            return Err(format!("шейдер не слинковался: {log}"));
        }

        let loc = |n: &str| gl.get_uniform_location(program, n);
        let u = Uniforms {
            tex: loc("u_tex"),
            rect: loc("u_rect"),
            region: loc("u_region"),
            radius: loc("u_radius"),
            lod: loc("u_lod"),
            refract: loc("u_refract"),
            bezel: loc("u_bezel"),
            tint: loc("u_tint"),
            sat: loc("u_sat"),
            rim: loc("u_rim"),
            lift: loc("u_lift"),
            disp: loc("u_disp"),
            outline: loc("u_outline"),
            px: loc("u_px"),
        };

        let vao = gl.create_vertex_array()?;
        let fbo = gl.create_framebuffer()?;
        let tex = gl.create_texture()?;
        let prev_tex = gl.get_parameter_texture(glow::TEXTURE_BINDING_2D);
        gl.bind_texture(glow::TEXTURE_2D, Some(tex));
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR_MIPMAP_LINEAR as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
        gl.bind_texture(glow::TEXTURE_2D, prev_tex);

        Ok(Self {
            program,
            vao,
            fbo,
            tex,
            tex_size: (0, 0),
            u,
        })
    }

    unsafe fn draw(
        &mut self,
        gl: &glow::Context,
        target_fbo: Option<glow::Framebuffer>,
        info: &egui::PaintCallbackInfo,
        rect: Rect,
        s: &LensStyle,
    ) {
        let ppp = info.pixels_per_point;
        let [sw, sh] = [info.screen_size_px[0] as i32, info.screen_size_px[1] as i32];
        if sw <= 0 || sh <= 0 {
            return;
        }
        // Поверхность в пикселях кадра (низ-лево).
        let x0 = rect.min.x * ppp;
        let x1 = rect.max.x * ppp;
        let y0 = sh as f32 - rect.max.y * ppp;
        let y1 = sh as f32 - rect.min.y * ppp;
        if x1 - x0 < 2.0 || y1 - y0 < 2.0 {
            return;
        }

        // Участок под копирование: с запасом на размытие и преломление.
        let blur_px = (s.blur * ppp).max(1.0);
        let margin = (blur_px * 1.5 + s.refraction * ppp + 4.0).ceil();
        let rx0 = ((x0 - margin).floor() as i32).clamp(0, sw);
        let ry0 = ((y0 - margin).floor() as i32).clamp(0, sh);
        let rx1 = ((x1 + margin).ceil() as i32).clamp(0, sw);
        let ry1 = ((y1 + margin).ceil() as i32).clamp(0, sh);
        let (rw, rh) = (rx1 - rx0, ry1 - ry0);
        if rw < 2 || rh < 2 {
            return;
        }

        // --- 1. Копия фона под поверхностью ---
        let scissor_on = gl.is_enabled(glow::SCISSOR_TEST);
        let mut scissor = [0i32; 4];
        gl.get_parameter_i32_slice(glow::SCISSOR_BOX, &mut scissor);
        let prev_tex = gl.get_parameter_texture(glow::TEXTURE_BINDING_2D);

        gl.bind_texture(glow::TEXTURE_2D, Some(self.tex));
        if self.tex_size != (rw, rh) {
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA8 as i32,
                rw,
                rh,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(None),
            );
            self.tex_size = (rw, rh);
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(self.fbo));
            gl.framebuffer_texture_2d(
                glow::DRAW_FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_2D,
                Some(self.tex),
                0,
            );
        }
        gl.disable(glow::SCISSOR_TEST);
        gl.bind_framebuffer(glow::READ_FRAMEBUFFER, target_fbo);
        gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(self.fbo));
        // Из MSAA-кадра можно копировать только 1:1 — так и делаем.
        gl.blit_framebuffer(
            rx0,
            ry0,
            rx1,
            ry1,
            0,
            0,
            rw,
            rh,
            glow::COLOR_BUFFER_BIT,
            glow::NEAREST,
        );
        gl.bind_framebuffer(glow::FRAMEBUFFER, target_fbo);
        gl.generate_mipmap(glow::TEXTURE_2D);
        if scissor_on {
            gl.enable(glow::SCISSOR_TEST);
        }
        gl.scissor(scissor[0], scissor[1], scissor[2], scissor[3]);

        // --- 2. Стекло ---
        let max_lod = ((rw.min(rh) as f32).log2() - 1.0).max(0.0);
        let lod = (blur_px.log2() - 0.5).clamp(0.0, max_lod);

        gl.use_program(Some(self.program));
        gl.active_texture(glow::TEXTURE0);
        gl.uniform_1_i32(self.u.tex.as_ref(), 0);
        gl.uniform_4_f32(self.u.rect.as_ref(), x0, y0, x1 - x0, y1 - y0);
        gl.uniform_4_f32(self.u.region.as_ref(), rx0 as f32, ry0 as f32, rw as f32, rh as f32);
        gl.uniform_1_f32(self.u.radius.as_ref(), s.radius * ppp);
        gl.uniform_1_f32(self.u.lod.as_ref(), lod);
        gl.uniform_1_f32(self.u.refract.as_ref(), s.refraction * ppp);
        gl.uniform_1_f32(self.u.bezel.as_ref(), (s.bezel * ppp).max(1.0));
        gl.uniform_4_f32(self.u.tint.as_ref(), s.tint[0], s.tint[1], s.tint[2], s.tint_amount);
        gl.uniform_1_f32(self.u.sat.as_ref(), s.saturation);
        gl.uniform_1_f32(self.u.rim.as_ref(), s.rim);
        gl.uniform_1_f32(self.u.lift.as_ref(), s.lift);
        gl.uniform_1_f32(self.u.disp.as_ref(), s.dispersion);
        gl.uniform_1_f32(self.u.outline.as_ref(), s.outline);
        gl.uniform_1_f32(self.u.px.as_ref(), ppp);

        gl.enable(glow::BLEND);
        gl.blend_func_separate(
            glow::ONE,
            glow::ONE_MINUS_SRC_ALPHA,
            glow::ONE_MINUS_DST_ALPHA,
            glow::ONE,
        );
        gl.bind_vertex_array(Some(self.vao));
        gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
        gl.bind_vertex_array(None);
        gl.bind_texture(glow::TEXTURE_2D, prev_tex);
        // Остальное состояние egui_glow восстановит сам (prepare_painting).
    }
}
