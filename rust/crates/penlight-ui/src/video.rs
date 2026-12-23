//! The picture behind everything, painted by the GPU. While the light is off the room is dim and
//! cool with one bright pool in it; switching on opens the pool until it fills the screen.

use eframe::egui::{pos2, Pos2, Rect};
use penlight_core::P2;

#[cfg(not(target_os = "ios"))]
pub use opengl::*;

#[cfg(target_os = "ios")]
pub use crate::video_metal::*;

/// How a picture of some shape covers the screen, and where its points end up.
#[derive(Debug, Clone, Copy)]
pub struct Cover {
    pub screen: Rect,
    origin: Pos2,
    /// Points per picture height.
    pub unit: f32,
    aspect: f32,
    mirror: bool,
}

impl Cover {
    /// Fills `screen`, enlarged by `zoom`, and keeps `focus` (0..=1 of the picture) as close to `at` (0..=1 of the
    /// screen) as it can without leaving an edge uncovered.
    pub fn new(screen: Rect, aspect: f32, mirror: bool, zoom: f32, focus: P2, at: P2) -> Self {
        let unit = screen.height().max(screen.width() / aspect) * zoom;
        let place = |size: f32, room: f32, start: f32, focus: f32, at: f32| {
            (start + room * at - size * focus).clamp(start + room - size, start)
        };
        let origin = pos2(
            place(unit * aspect, screen.width(), screen.left(), focus.x, at.x),
            place(unit, screen.height(), screen.top(), focus.y, at.y),
        );
        Self { screen, origin, unit, aspect, mirror }
    }

    /// Frame space to the screen.
    pub fn place(&self, p: P2) -> Pos2 {
        let x = if self.mirror { self.aspect - p.x } else { p.x };
        pos2(self.origin.x + x * self.unit, self.origin.y + p.y * self.unit)
    }

    /// Visible part of the picture as x, y, width, height in 0..=1.
    pub(crate) fn crop(&self) -> [f32; 4] {
        let (w, h) = (self.unit * self.aspect, self.unit);
        let c = [
            (self.screen.left() - self.origin.x) / w,
            (self.screen.top() - self.origin.y) / h,
            self.screen.width() / w,
            self.screen.height() / h,
        ];
        if self.mirror {
            [1.0 - c[0], c[1], -c[2], c[3]]
        } else {
            c
        }
    }
}

/// The pool of light.
#[derive(Debug, Clone, Copy)]
pub struct Pool {
    pub center: Pos2,
    pub radius: f32,
}

#[cfg(not(target_os = "ios"))]
mod opengl {
    use super::{Cover, Pool};
    use eframe::egui::PaintCallback;
    use eframe::egui_glow::{CallbackFn, ShaderVersion};
    use eframe::glow::{self, HasContext as _};
    use std::sync::Arc;

    const VERTEX: &str = r"
    out vec2 at;
    void main() {
        vec2 p = vec2(float((gl_VertexID & 1) * 2), float(gl_VertexID & 2));
        at = vec2(p.x, 1.0 - p.y);
        gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
    }";

    const FRAGMENT: &str = r"
    precision highp float;
    uniform sampler2D picture;
    uniform vec4 crop;
    uniform vec2 size;
    uniform vec2 pool;
    uniform float radius;
    in vec2 at;
    out vec4 color;
    void main() {
        vec3 c = texture(picture, crop.xy + at * crop.zw).rgb;
        float grey = dot(c, vec3(0.30, 0.59, 0.11));
        vec3 dim = mix(vec3(grey), c, 0.45) * vec3(0.27, 0.31, 0.35);
        float d = length(at * size - pool);
        float lit = 1.0 - smoothstep(radius * 0.86, radius * 1.05 + 1.0, d);
        // The warm edge a small lens throws.
        float rim = lit * smoothstep(radius * 0.60, radius * 0.92, d) * step(radius, length(size));
        color = vec4(mix(dim, c + rim * vec3(0.055, 0.040, 0.0), lit), 1.0);
    }";

    /// What pictures are drawn with.
    pub type Gpu = glow::Context;

    pub fn gpu_at_start<'a>(cc: &'a eframe::CreationContext<'_>) -> Option<&'a Gpu> {
        cc.gl.as_deref()
    }

    pub fn gpu_of(frame: &eframe::Frame) -> Option<&Gpu> {
        frame.gl().map(|gl| &**gl)
    }

    pub struct Picture {
        program: glow::Program,
        vertices: glow::VertexArray,
        texture: glow::Texture,
        size: (u32, u32),
    }

    impl Picture {
        pub fn new(gl: &glow::Context) -> Result<Self, String> {
            let version = ShaderVersion::get(gl);
            if !version.is_new_shader_interface() {
                return Err("Penlight needs OpenGL 3 or WebGL 2".into());
            }
            unsafe {
                let program = gl.create_program()?;
                for (kind, source) in [(glow::VERTEX_SHADER, VERTEX), (glow::FRAGMENT_SHADER, FRAGMENT)] {
                    let s = gl.create_shader(kind)?;
                    gl.shader_source(s, &format!("{}\n{source}", version.version_declaration()));
                    gl.compile_shader(s);
                    if !gl.get_shader_compile_status(s) {
                        return Err(gl.get_shader_info_log(s));
                    }
                    gl.attach_shader(program, s);
                    gl.delete_shader(s);
                }
                gl.link_program(program);
                if !gl.get_program_link_status(program) {
                    return Err(gl.get_program_info_log(program));
                }
                let texture = gl.create_texture()?;
                gl.bind_texture(glow::TEXTURE_2D, Some(texture));
                for (name, value) in [
                    (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
                    (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
                    (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                    (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
                ] {
                    gl.tex_parameter_i32(glow::TEXTURE_2D, name, value as i32);
                }
                Ok(Self { program, vertices: gl.create_vertex_array()?, texture, size: (0, 0) })
            }
        }

        pub fn is_empty(&self) -> bool {
            self.size.0 == 0
        }

        pub fn aspect(&self) -> f32 {
            self.size.0 as f32 / self.size.1.max(1) as f32
        }

        pub fn clear(&mut self) {
            self.size = (0, 0);
        }

        pub fn load_rgba(&mut self, gl: &glow::Context, w: u32, h: u32, px: &[u8]) {
            assert!(px.len() >= (w * h * 4) as usize);
            let (iw, ih) = (w as i32, h as i32);
            unsafe {
                gl.active_texture(glow::TEXTURE0);
                gl.bind_texture(glow::TEXTURE_2D, Some(self.texture));
                gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
                let data = glow::PixelUnpackData::Slice(Some(px));
                let (format, kind) = (glow::RGBA, glow::UNSIGNED_BYTE);
                if self.size == (w, h) {
                    gl.tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, 0, iw, ih, format, kind, data);
                } else {
                    gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, iw, ih, 0, format, kind, data);
                }
            }
            self.size = (w, h);
        }

        /// Straight from the browser's video decoder to the GPU, without a detour through memory.
        #[cfg(target_arch = "wasm32")]
        pub fn load_video(&mut self, gl: &glow::Context, w: u32, h: u32, v: &web_sys::HtmlVideoElement) {
            unsafe {
                gl.active_texture(glow::TEXTURE0);
                gl.bind_texture(glow::TEXTURE_2D, Some(self.texture));
                gl.tex_image_2d_with_html_video(
                    glow::TEXTURE_2D,
                    0,
                    glow::RGBA8 as i32,
                    glow::RGBA,
                    glow::UNSIGNED_BYTE,
                    v,
                );
            }
            self.size = (w, h);
        }

        pub fn paint(&self, cover: &Cover, pool: Pool) -> PaintCallback {
            let (program, vertices, texture) = (self.program, self.vertices, self.texture);
            let (crop, rect) = (cover.crop(), cover.screen);
            let center = pool.center - rect.min;
            let draw = move |gl: &glow::Context| unsafe {
                let find = |n: &str| gl.get_uniform_location(program, n);
                gl.disable(glow::BLEND);
                gl.use_program(Some(program));
                gl.bind_vertex_array(Some(vertices));
                gl.active_texture(glow::TEXTURE0);
                gl.bind_texture(glow::TEXTURE_2D, Some(texture));
                gl.uniform_1_i32(find("picture").as_ref(), 0);
                gl.uniform_4_f32(find("crop").as_ref(), crop[0], crop[1], crop[2], crop[3]);
                gl.uniform_2_f32(find("size").as_ref(), rect.width(), rect.height());
                gl.uniform_2_f32(find("pool").as_ref(), center.x, center.y);
                gl.uniform_1_f32(find("radius").as_ref(), pool.radius.max(0.001));
                gl.draw_arrays(glow::TRIANGLES, 0, 3);
                gl.bind_vertex_array(None);
                gl.enable(glow::BLEND);
            };
            PaintCallback { rect, callback: Arc::new(CallbackFn::new(move |_, p| draw(p.gl()))) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::vec2;

    #[test]
    fn covers_without_gaps_and_keeps_the_focus_in_view() {
        for (w, h) in [(390.0, 844.0), (1440.0, 900.0), (900.0, 400.0)] {
            let screen = Rect::from_min_size(Pos2::ZERO, vec2(w, h));
            let focus = P2::new(0.51, 0.3);
            let c = Cover::new(screen, 1.5, false, 1.2, focus, P2::new(0.5, 0.35));
            let k = c.crop();
            assert!(k[0] >= -1e-4 && k[1] >= -1e-4, "{k:?}");
            assert!(k[0] + k[2] <= 1.0001 && k[1] + k[3] <= 1.0001, "{k:?}");
            assert!(screen.contains(c.place(P2::new(focus.x * 1.5, focus.y))));
            assert!((w / h - 1.5 * k[2] / k[3]).abs() < 0.01, "not stretched");
        }
    }

    #[test]
    fn a_mirrored_picture_mirrors_its_marks() {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0));
        let half = P2::new(0.5, 0.5);
        let (a, b) = (
            Cover::new(screen, 16.0 / 9.0, false, 1.0, half, half),
            Cover::new(screen, 16.0 / 9.0, true, 1.0, half, half),
        );
        let p = P2::new(0.3, 0.4);
        assert!((a.place(p).x + b.place(p).x - 1600.0).abs() < 0.01);
        assert_eq!(b.crop()[2], -1.0);
    }
}
