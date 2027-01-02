//! Draws the game with the graphics card, through OpenGL 3.3 in the game's
//! own window. Pictures match the processor's renderer in `modes`: the same
//! `Plan`, the same pixels, no smoothing.
//!
//! `Gpu::new` fails where this isn't possible (no suitable driver, or a
//! Mac); the caller then keeps drawing on the processor. On iOS the same code
//! draws through OpenGL ES 3.0, in a view the app provides.

#[cfg(any(windows, target_os = "ios", target_os = "android", target_os = "linux"))]
pub use card::Gpu;

#[cfg(not(any(windows, target_os = "ios", target_os = "android", target_os = "linux")))]
pub use stub::Gpu;

#[cfg(not(any(windows, target_os = "ios", target_os = "android", target_os = "linux")))]
mod stub {
    use crate::modes::{Heightfield, Plan};

    pub struct Gpu(std::convert::Infallible);

    impl Gpu {
        pub fn new(_window: &minifb::Window) -> Result<Self, String> {
            Err("not available on this system".into())
        }
        pub fn name(&self) -> &str {
            match self.0 {}
        }
        pub fn draw_3d(&mut self, _: &Heightfield, _: &Plan, _: &[u32]) {
            match self.0 {}
        }
        pub fn draw_picture(&mut self, _: &[u32], _: (usize, usize), _: (usize, usize)) {
            match self.0 {}
        }
        pub fn redraw_picture(&mut self, _: (usize, usize)) {
            match self.0 {}
        }
        pub fn draw_overlays(&mut self, _: &[crate::modes::Overlay], _: (usize, usize)) {
            match self.0 {}
        }
        pub fn read_back(&mut self, _: usize, _: usize) -> Vec<u32> {
            match self.0 {}
        }
        pub fn present(&mut self) {
            match self.0 {}
        }
    }
}

/// The older OpenGL functions, which Windows has in its own library.
#[cfg(any(target_os = "ios", target_os = "android", target_os = "linux"))]
#[allow(non_snake_case)]
mod older {
    use std::ffi::c_void;

    pub const GL_BLEND: u32 = 0x0BE2;
    pub const GL_COLOR_BUFFER_BIT: u32 = 0x4000;
    pub const GL_DEPTH_BUFFER_BIT: u32 = 0x0100;
    pub const GL_DEPTH_TEST: u32 = 0x0B71;
    pub const GL_FLOAT: u32 = 0x1406;
    pub const GL_LESS: u32 = 0x0201;
    pub const GL_LINEAR_MIPMAP_LINEAR: u32 = 0x2703;
    pub const GL_NEAREST: u32 = 0x2600;
    pub const GL_ONE_MINUS_SRC_ALPHA: u32 = 0x0303;
    pub const GL_RENDERER: u32 = 0x1F01;
    pub const GL_REPEAT: u32 = 0x2901;
    pub const GL_SRC_ALPHA: u32 = 0x0302;
    pub const GL_TEXTURE_2D: u32 = 0x0DE1;
    pub const GL_TEXTURE_MAG_FILTER: u32 = 0x2800;
    pub const GL_TEXTURE_MIN_FILTER: u32 = 0x2801;
    pub const GL_TEXTURE_WRAP_S: u32 = 0x2802;
    pub const GL_TEXTURE_WRAP_T: u32 = 0x2803;
    pub const GL_TRIANGLES: u32 = 0x0004;
    pub const GL_UNSIGNED_BYTE: u32 = 0x1401;
    pub const GL_UNSIGNED_INT: u32 = 0x1405;

    #[cfg(any(target_os = "ios", target_os = "android"))]
    #[cfg_attr(target_os = "ios", link(name = "OpenGLES", kind = "framework"))]
    #[cfg_attr(target_os = "android", link(name = "GLESv3"))]
    extern "C" {
        pub fn glBindTexture(target: u32, texture: u32);
        pub fn glBlendFunc(from: u32, to: u32);
        pub fn glClear(what: u32);
        pub fn glClearColor(r: f32, g: f32, b: f32, a: f32);
        pub fn glDepthFunc(test: u32);
        pub fn glDepthMask(on: u8);
        pub fn glDisable(what: u32);
        pub fn glDrawArrays(shape: u32, first: i32, count: i32);
        pub fn glDrawElements(shape: u32, count: i32, kind: u32, first: *const c_void);
        pub fn glEnable(what: u32);
        pub fn glGenTextures(n: i32, out: *mut u32);
        pub fn glGetString(what: u32) -> *const u8;
        pub fn glReadPixels(x: i32, y: i32, w: i32, h: i32, format: u32, kind: u32, out: *mut c_void);
        pub fn glTexImage2D(
            target: u32, level: i32, internal: i32, w: i32, h: i32, border: i32, format: u32, kind: u32,
            pixels: *const c_void,
        );
        pub fn glTexSubImage2D(
            target: u32, level: i32, x: i32, y: i32, w: i32, h: i32, format: u32, kind: u32, pixels: *const c_void,
        );
        pub fn glTexParameteri(target: u32, name: u32, value: i32);
        pub fn glViewport(x: i32, y: i32, w: i32, h: i32);
    }

    /// Wraps functions the driver hands out by name, as with the newer ones.
    #[cfg(target_os = "linux")]
    macro_rules! by_name {
        ($(fn $name:ident($($arg:ident: $kind:ty),*) $(-> $ret:ty)?;)*) => {
            /// Checks that the driver has them all.
            pub fn load() -> Result<(), String> {
                $(if crate::linux::gl_function(concat!(stringify!($name), "\0")).is_none() {
                    return Err(concat!("the driver lacks ", stringify!($name)).into());
                })*
                Ok(())
            }
            $(#[allow(clippy::too_many_arguments)]
            pub unsafe fn $name($($arg: $kind),*) $(-> $ret)? {
                static AT: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
                let at = *AT.get_or_init(|| {
                    crate::linux::gl_function(concat!(stringify!($name), "\0")).expect("checked by `load`") as usize
                });
                std::mem::transmute::<usize, unsafe extern "C" fn($($kind),*) $(-> $ret)?>(at)($($arg),*)
            })*
        };
    }

    #[cfg(target_os = "linux")]
    by_name! {
        fn glBindTexture(target: u32, texture: u32);
        fn glBlendFunc(from: u32, to: u32);
        fn glClear(what: u32);
        fn glClearColor(r: f32, g: f32, b: f32, a: f32);
        fn glDepthFunc(test: u32);
        fn glDepthMask(on: u8);
        fn glDisable(what: u32);
        fn glDrawArrays(shape: u32, first: i32, count: i32);
        fn glDrawElements(shape: u32, count: i32, kind: u32, first: *const c_void);
        fn glEnable(what: u32);
        fn glGenTextures(n: i32, out: *mut u32);
        fn glGetString(what: u32) -> *const u8;
        fn glReadPixels(x: i32, y: i32, w: i32, h: i32, format: u32, kind: u32, out: *mut c_void);
        fn glTexImage2D(
            target: u32, level: i32, internal: i32, w: i32, h: i32, border: i32, format: u32, kind: u32,
            pixels: *const c_void
        );
        fn glTexSubImage2D(target: u32, level: i32, x: i32, y: i32, w: i32, h: i32, format: u32, kind: u32, pixels: *const c_void);
        fn glTexParameteri(target: u32, name: u32, value: i32);
        fn glViewport(x: i32, y: i32, w: i32, h: i32);
    }
}

#[cfg(any(windows, target_os = "ios", target_os = "android", target_os = "linux"))]
mod card {
    use std::collections::HashMap;
    use std::ffi::{c_char, c_void, CStr};
    use std::sync::Arc;

    #[cfg(windows)]
    use windows_sys::Win32::Foundation::HWND;
    #[cfg(windows)]
    use windows_sys::Win32::Graphics::Gdi::{GetDC, ReleaseDC, HDC};
    #[cfg(windows)]
    use windows_sys::Win32::Graphics::OpenGL::*;

    #[cfg(any(target_os = "ios", target_os = "android", target_os = "linux"))]
    use super::older::*;

    use crate::detail::{self, Detail};
    use crate::figures::{Figure, Model};
    use crate::light::{Lights, MAX_GLOWS, MAX_SHADES};
    use crate::modes::{strip_on_black, Heightfield, Overlay, Plan};
    use crate::scene::{EYE_BLACK, FIELD_ROWS, FIELD_TOP, H, W};
    use crate::terrain_mesh;

    /// The order of a pixel's bytes: BGRA. OpenGL ES only has RGBA for certain,
    /// so on Android `upload` has the card swap red and blue as it reads.
    const BGRA: u32 = if cfg!(target_os = "android") { 0x1908 } else { 0x80E1 };
    /// How pictures are kept: Apple takes BGRA pixels only for plain RGBA.
    const STORED: i32 = if cfg!(any(target_os = "ios", target_os = "android")) { 0x1908 } else { 0x8058 };
    const CLAMP_TO_EDGE: i32 = 0x812F;
    const TEXTURE_MAX_LEVEL: u32 = 0x813D;
    const TEXTURE0: u32 = 0x84C0;
    const ARRAY_BUFFER: u32 = 0x8892;
    const ELEMENT_ARRAY_BUFFER: u32 = 0x8893;
    const STREAM_DRAW: u32 = 0x88E0;
    const FRAGMENT_SHADER: u32 = 0x8B30;
    const VERTEX_SHADER: u32 = 0x8B31;
    const FRAMEBUFFER: u32 = 0x8D40;
    const DRAW_FRAMEBUFFER: u32 = 0x8CA9;
    const RENDERBUFFER: u32 = 0x8D41;
    const FRAMEBUFFER_COMPLETE: u32 = 0x8CD5;
    const COMPILE_STATUS: u32 = 0x8B81;
    const LINK_STATUS: u32 = 0x8B82;

    /// Finds an OpenGL function by its nul-ended name.
    #[cfg(windows)]
    unsafe fn find(name: &'static str) -> Option<unsafe extern "system" fn() -> isize> {
        // Some drivers return 1, 2, 3 or -1 for "missing".
        wglGetProcAddress(name.as_ptr()).filter(|f| !matches!(*f as usize as isize, -1..=3))
    }

    #[cfg(any(target_os = "ios", target_os = "android"))]
    unsafe fn find(name: &'static str) -> Option<unsafe extern "system" fn() -> isize> {
        extern "C" {
            fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
        }
        // RTLD_DEFAULT, which Apple and Android number differently: look in
        // everything already loaded.
        let everywhere = if cfg!(target_os = "ios") { -2isize } else { 0 };
        let found = dlsym(everywhere as *mut c_void, name.as_ptr().cast());
        (!found.is_null()).then(|| std::mem::transmute(found))
    }

    #[cfg(target_os = "linux")]
    unsafe fn find(name: &'static str) -> Option<unsafe extern "system" fn() -> isize> {
        crate::linux::gl_function(name).map(|f| std::mem::transmute(f))
    }

    /// Declares the OpenGL functions newer than 1.1, which the driver hands
    /// out by name, and a loader for them.
    macro_rules! gl_functions {
        ($($name:ident: fn($($arg:ty),*) $(-> $ret:ty)?;)*) => {
            #[allow(non_snake_case)]
            struct Gl { $($name: unsafe extern "system" fn($($arg),*) $(-> $ret)?,)* }
            impl Gl {
                /// Needs a current OpenGL context.
                unsafe fn load() -> Result<Self, String> {
                    Ok(Self { $($name: {
                        match find(concat!(stringify!($name), "\0")) {
                            Some(f) => std::mem::transmute(f),
                            _ => return Err(concat!("the driver lacks ", stringify!($name)).into()),
                        }
                    },)* })
                }
            }
        };
    }

    gl_functions! {
        glActiveTexture: fn(u32);
        glAttachShader: fn(u32, u32);
        glBindBuffer: fn(u32, u32);
        glBindFramebuffer: fn(u32, u32);
        glBindRenderbuffer: fn(u32, u32);
        glBindVertexArray: fn(u32);
        glBlitFramebuffer: fn(i32, i32, i32, i32, i32, i32, i32, i32, u32, u32);
        glBufferData: fn(u32, isize, *const c_void, u32);
        glCheckFramebufferStatus: fn(u32) -> u32;
        glCompileShader: fn(u32);
        glCreateProgram: fn() -> u32;
        glCreateShader: fn(u32) -> u32;
        glEnableVertexAttribArray: fn(u32);
        glFramebufferRenderbuffer: fn(u32, u32, u32, u32);
        glGenBuffers: fn(i32, *mut u32);
        glGenFramebuffers: fn(i32, *mut u32);
        glGenRenderbuffers: fn(i32, *mut u32);
        glGenVertexArrays: fn(i32, *mut u32);
        glGetProgramInfoLog: fn(u32, i32, *mut i32, *mut c_char);
        glGetProgramiv: fn(u32, u32, *mut i32);
        glGetShaderInfoLog: fn(u32, i32, *mut i32, *mut c_char);
        glGetShaderiv: fn(u32, u32, *mut i32);
        glGetUniformLocation: fn(u32, *const c_char) -> i32;
        glLinkProgram: fn(u32);
        glRenderbufferStorage: fn(u32, u32, i32, i32);
        glShaderSource: fn(u32, i32, *const *const c_char, *const i32);
        glUniform1i: fn(i32, i32);
        glUniform1f: fn(i32, f32);
        glUniform2f: fn(i32, f32, f32);
        glUniform3f: fn(i32, f32, f32, f32);
        glUniform4f: fn(i32, f32, f32, f32, f32);
        glUniform4fv: fn(i32, i32, *const f32);
        glUseProgram: fn(u32);
        glVertexAttribPointer: fn(u32, i32, u32, u8, i32, *const c_void);
    }

    const TERRAIN_VERTEX: &str = "#version 330
layout(location=0) in vec3 pos;
layout(location=1) in vec3 outward;
layout(location=2) in vec2 info;
uniform vec3 eye;
uniform vec4 basis;      // forward xy, right xy
uniform vec4 view;       // focal, horizon, width, height
uniform vec2 clip;       // near, far
uniform vec2 bend;       // strength, start
out vec3 world;
out float dist;
flat out vec2 kind;
// How much lower the curved world is `z` away.
float drop(float z) {
    float past = max(z - bend.y, 0.0);
    return bend.x * past * past;
}
// The same for a place on the ground, but straight between the corners of
// `terrain_mesh`'s pieces. Shapes cut in different places then still meet.
float lower(vec2 p) {
    if (bend.x == 0.0) return 0.0;
    vec2 c = floor(p / PIECE) * PIECE;
    vec2 t = (p - c) / PIECE;
    float z = dot(c - eye.xy, basis.xy);
    vec2 on = basis.xy * PIECE;
    return mix(mix(drop(z), drop(z + on.x), t.x), mix(drop(z + on.y), drop(z + on.x + on.y), t.x), t.y);
}
void main() {
    float z0 = dot(pos.xy - eye.xy, basis.xy);
    // Overlap neighbours by a fiftieth of a pixel, so no seams show.
    world = pos + outward * (0.02 * abs(z0) / view.x);
    vec2 rel = world.xy - eye.xy;
    float z = dot(rel, basis.xy);
    dist = z;
    kind = info;
    float a = (clip.y + clip.x) / (clip.y - clip.x);
    float b = -2.0 * clip.y * clip.x / (clip.y - clip.x);
    gl_Position = vec4(dot(rel, basis.zw) * view.x * 2.0 / view.z,
        z * (1.0 - 2.0 * view.y / view.w) - 2.0 * (eye.z + lower(pos.xy) - world.z) * view.x / view.w,
        a * z + b, z);
}";

    // `ground` holds each cell's colour, with its Surface kind in alpha.
    const TERRAIN_FRAGMENT: &str = "#version 330
uniform sampler2D ground;
uniform sampler2D beyond;
uniform sampler2D pack;
uniform vec3 fog;
uniform vec2 haze;       // start, far
uniform vec2 dirt;       // height, wall texels per height unit
uniform int pack_scale;
in vec3 world;
in float dist;
flat in vec2 kind;
out vec4 colour;
const ivec2 FIELD = ivec2(FIELD_W, FIELD_H);
vec3 scaled(vec3 c, float f) { return floor(floor(c * 255.0 + 0.5) * f) / 255.0; }
int mirrored(int x) {
    int m = x % (2 * FIELD.x);
    if (m < 0) m += 2 * FIELD.x;
    return m < FIELD.x ? m : 2 * FIELD.x - 1 - m;
}
void main() {
    if (dist > haze.y) discard;
    ivec2 cell = ivec2(floor(world.xy));
    int side = int(kind.x + 0.5);
    bool wall_x = side == 1 || side == 3;
    bool wall_y = side == 2 || side == 4;
    if (wall_x) cell.x = int(floor(kind.y + 0.5));
    if (wall_y) cell.y = int(floor(kind.y + 0.5));
    float shade = wall_x ? 0.74 : wall_y ? 0.58 : 1.0;
    vec3 c;
    if (side >= 3) {
        int down = int(max((dirt.x - world.z) * dirt.y, 0.0));
        c = texelFetch(beyond, ivec2(mirrored(cell.x), clamp(cell.y + down, 0, FIELD.y - 1)), 0).rgb;
    } else if (cell.x >= 0 && cell.y >= 0 && cell.x < FIELD.x && cell.y < FIELD.y) {
        vec4 g = texelFetch(ground, cell, 0);
        c = g.rgb;
        int surface = int(g.a * 255.0 + 0.5);
        if (side == 0 && pack_scale > 0 && surface != 0) {
            ivec2 at = ivec2((world.xy + vec2(0.0, FIELD_Y)) * float(pack_scale));
            c = texelFetch(pack, clamp(at, ivec2(0), textureSize(pack, 0) - 1), 0).rgb;
            if (surface == 2) c = scaled(mix(c, vec3(32.0, 24.0, 16.0) / 255.0, 0.5), 0.45);
        }
    } else {
        c = scaled(texelFetch(beyond, ivec2(mirrored(cell.x), clamp(cell.y, 0, FIELD.y - 1)), 0).rgb, 0.6);
    }
    float t = pow(max((dist - haze.x) / (haze.y - haze.x), 0.0), 1.4);
    colour = vec4(mix(scaled(c, shade), fog, min(t, 1.0)), 1.0);
}";

    // The detailed dirt. Tops come from `fine`, which has its shade in it;
    // tall walls are the layer's colour under a pattern of stones. The sums
    // are those of `detail::render_column` and `Lights::at`.
    const FINE_FRAGMENT: &str = "#version 330
uniform sampler2D fine;
uniform sampler2D plain;
uniform sampler2D layer;
uniform sampler2D stones;
uniform vec3 fog;
uniform vec2 haze;       // start, far
uniform float dirt;
uniform float ambient;
uniform int shades;
uniform int glows;
uniform vec4 shade_at[MAX_SHADES];     // place, radius
uniform vec4 shade_throw[MAX_SHADES];  // throw, strength
uniform vec4 glow_at[MAX_GLOWS];       // place, radius
uniform vec4 glow_rgb[MAX_GLOWS];      // colour, over
in vec3 world;
in float dist;
flat in vec2 kind;
out vec4 colour;
const vec2 FINE = vec2(FINE_W, FINE_H);
float mirrored(float x, float size) {
    float m = x - floor(x / (2.0 * size)) * 2.0 * size;
    return m < size ? m : 2.0 * size - m;
}
vec3 top(vec2 p, vec2 dx, vec2 dy) {
    if (p.x >= 0.0 && p.y >= 0.0 && p.x < FINE.x && p.y < FINE.y) {
        return textureGrad(fine, p / FINE, dx / FINE, dy / FINE).rgb;
    }
    float y = p.y < FINE.y ? max(p.y, 0.5) : FINE.y - mirrored(p.y - FINE.y, DEEP);
    return textureGrad(plain, vec2(mirrored(p.x, FINE.x), y) / FINE, dx / FINE, dy / FINE).rgb * 0.6;
}
vec3 light(vec3 p) {
    float dim = ambient;
    for (int i = 0; i < shades; i++) {
        vec4 at = shade_at[i];
        vec3 th = shade_throw[i].xyz;
        vec2 d = p.xy - at.xy;
        float t = clamp(dot(d, th.xy) / max(dot(th.xy, th.xy), 0.01), 0.0, 1.0);
        float far = length(d - th.xy * t) / (at.w * (1.0 - 0.3 * t));
        if (far < 1.0) {
            float above = clamp((p.z - at.z - 0.8) / 2.0, 0.0, 1.0);
            dim *= 1.0 - th.z * (1.0 - smoothstep(0.25, 1.0, far)) * (1.0 - above) * (1.0 - 0.45 * t);
        }
    }
    vec3 sum = vec3(dim);
    float surface = smoothstep(dirt - 1.2, dirt, p.z);
    for (int i = 0; i < glows; i++) {
        vec3 d = p - glow_at[i].xyz;
        float near = max(1.0 - dot(d, d) / (glow_at[i].w * glow_at[i].w), 0.0);
        sum += glow_rgb[i].rgb * near * near * mix(1.0, glow_rgb[i].w, surface);
    }
    return sum;
}
void main() {
    if (dist > haze.y) discard;
    vec3 p = world * D;
    vec3 dx = dFdx(p);
    vec3 dy = dFdy(p);
    int side = int(kind.x + 0.5);
    float owner = floor(kind.y + 0.5) + 0.5;
    vec3 c;
    if (side == 0) {
        c = top(p.xy, dx.xy, dy.xy);
    } else {
        bool across = side == 1 || side == 3;
        vec2 cell = across ? vec2(owner, p.y) : vec2(p.x, owner);
        float along = across ? p.y : p.x;
        int facing = across ? (p.x < owner ? 0 : 1) : (p.y < owner ? 2 : 3);
        float bright = facing == 0 ? SIDE0 : facing == 1 ? SIDE1 : facing == 2 ? SIDE2 : SIDE3;
        if (side >= 3) {
            vec2 soil = vec2(mirrored(floor(cell.x / D), FIELD.x), clamp(floor(cell.y / D), 0.0, FIELD.y - 1.0));
            vec2 size = vec2(WALL_W, WALL_H);
            vec2 at = vec2(along + float(facing) * 61.0, clamp((dirt - world.z) * D, 0.0, size.y - 0.5));
            vec2 gx = vec2(across ? dx.y : dx.x, dx.z);
            vec2 gy = vec2(across ? dy.y : dy.x, dy.z);
            vec4 stone = textureGrad(stones, at / size, gx / size, gy / size);
            c = texelFetch(layer, ivec2(soil), 0).rgb * stone.a * (255.0 / 128.0) + stone.rgb;
            c *= bright * (0.56 + 0.44 * smoothstep(0.0, 0.8 * dirt, world.z));
        } else {
            c = top(cell, dx.xy, dy.xy) * bright;
        }
    }
    float t = min(pow(max((dist - haze.x) / (haze.y - haze.x), 0.0), 1.4), 1.0);
    colour = vec4(mix(min(c, vec3(1.0)), fog, t) * (1.0 + (light(world) - 1.0) * (1.0 - t)), 1.0);
}";

    const FIGURE_VERTEX: &str = "#version 330
layout(location=0) in vec3 corner;
layout(location=1) in float side;
layout(location=2) in vec3 rgb;
uniform vec3 at;
uniform vec3 ahead;
uniform vec3 left;
uniform vec3 up;
uniform vec3 light_a;    // +x, -x, +y
uniform vec3 light_b;    // -y, +z, -z
uniform vec4 fog;        // colour, amount (below 0: by distance)
uniform vec2 haze;
uniform vec3 tint;
uniform float foot;
uniform float lead;
uniform vec3 eye;
uniform vec4 basis;
uniform vec4 view;
uniform vec2 clip;
uniform vec2 bend;
flat out vec3 colour;
// How much lower the curved world is `z` away.
float drop(float z) {
    float past = max(z - bend.y, 0.0);
    return bend.x * past * past;
}
void main() {
    int s = int(side + 0.5);
    float light = s < 3 ? light_a[s] : light_b[s - 3];
    vec3 p = at + ahead * corner.x + left * corner.y + up * corner.z;
    vec2 rel = p.xy - eye.xy;
    float z = dot(rel, basis.xy);
    float low = 1.0 - clamp((p.z - at.z) / FOOT, 0.0, 1.0);
    light *= 1.0 - foot * low * low;
    float t = fog.a < 0.0 ? min(pow(max((z - haze.x) / (haze.y - haze.x), 0.0), 1.4), 1.0) : fog.a;
    colour = mix(min(rgb * light * tint, vec3(1.0)), fog.rgb, t);
    float near = max(z - lead, clip.x);
    float a = (clip.y + clip.x) / (clip.y - clip.x);
    float b = -2.0 * clip.y * clip.x / (clip.y - clip.x);
    gl_Position = vec4(dot(rel, basis.zw) * view.x * 2.0 / view.z,
        z * (1.0 - 2.0 * view.y / view.w) - 2.0 * (eye.z + drop(z) - p.z) * view.x / view.w,
        (a + b / near) * z, z);
}";

    const FIGURE_FRAGMENT: &str = "#version 330
flat in vec3 colour;
out vec4 result;
void main() { result = vec4(colour, 1.0); }";

    const FLAT_VERTEX: &str = "#version 330
layout(location=0) in vec3 pos;      // screen pixels and distance
layout(location=1) in vec2 uv;
layout(location=2) in vec4 tint;
layout(location=3) in float mode;
uniform vec2 size;
uniform vec2 clip;
out vec2 at;
out vec4 shade;
flat out int what;
void main() {
    at = uv;
    shade = tint;
    what = int(mode + 0.5);
    float a = (clip.y + clip.x) / (clip.y - clip.x);
    float b = -2.0 * clip.y * clip.x / (clip.y - clip.x);
    gl_Position = vec4(2.0 * pos.x / size.x - 1.0, 1.0 - 2.0 * pos.y / size.y, a + b / pos.z, 1.0);
}";

    const FLAT_FRAGMENT: &str = "#version 330
uniform sampler2D picture;
in vec2 at;
in vec4 shade;
flat in int what;
out vec4 colour;
void main() {
    if (what == 0) { colour = shade; return; }
    vec4 p = texelFetch(picture, clamp(ivec2(floor(at)), ivec2(0), textureSize(picture, 0) - 1), 0);
    if (what == 1) {                 // sprite, fading into the haze
        if (p.a < 0.5) discard;
        colour = vec4(mix(p.rgb, shade.rgb, shade.a), 1.0);
    } else if (what == 2) {          // plain picture
        colour = vec4(p.rgb, 1.0);
    } else {                         // letters over a darkened band
        vec3 v = p.rgb * 255.0 + 0.5;
        bool letter = max(floor(v.r), floor(v.g)) > 96.0
            || (floor(v.b) > 192.0 && floor(v.r) > 64.0)
            || (what == 4 && floor(v.b) > 64.0);
        colour = letter ? vec4(p.rgb, 1.0) : vec4(0.0, 0.0, 0.0, 0.55);
    }
}";

    fn terrain_vertex() -> String {
        TERRAIN_VERTEX.replace("PIECE", &format!("{:.1}", terrain_mesh::PIECE))
    }

    const FLAT: f32 = 0.0;
    const SPRITE: f32 = 1.0;
    const PICTURE: f32 = 2.0;
    const LETTERS: f32 = 3.0;
    const LETTERS_ON_BLACK: f32 = 4.0;
    /// Floats per corner of a flat shape.
    const FLAT_FLOATS: usize = 10;
    const ATLAS_W: usize = 2048;
    /// Near and far limits for flat shapes at distance 1, whatever the camera.
    const ANY_DEPTH: [f32; 2] = [0.3, 900.0];

    /// Shapes drawn in screen pixels.
    #[derive(Default)]
    struct Shapes(Vec<f32>);

    impl Shapes {
        /// A rectangle `[left, top, right, bottom]` showing the same of `uv`.
        fn rect(&mut self, r: [f32; 4], z: f32, uv: [f32; 4], top: [f32; 4], bottom: [f32; 4], mode: f32) {
            for (x, y) in [(0, 1), (2, 1), (0, 3), (0, 3), (2, 1), (2, 3)] {
                self.0.extend_from_slice(&[r[x], r[y], z, uv[x], uv[y]]);
                self.0.extend_from_slice(if y == 1 { &top } else { &bottom });
                self.0.push(mode);
            }
        }

        fn fill(&mut self, r: [f32; 4], z: f32, tint: [f32; 4]) {
            self.rect(r, z, [0.0; 4], tint, tint, FLAT);
        }

        fn picture(&mut self, r: [f32; 4], uv: [f32; 4], mode: f32) {
            self.rect(r, 1.0, uv, [0.0; 4], [0.0; 4], mode);
        }
    }

    fn rgba(rgb: u32, a: f32) -> [f32; 4] {
        let ch = |s: u32| ((rgb >> s) & 0xFF) as f32 / 255.0;
        [ch(16), ch(8), ch(0), a]
    }

    struct Program {
        id: u32,
        vao: u32,
        vbo: u32,
    }

    /// Frames are drawn here and only then copied to the window in one go, so
    /// that nothing outside the game (a screenshot, the desktop) can catch a
    /// frame without what is drawn last: the score, map and frame rate.
    struct Canvas {
        frame: u32,
        /// Its colours and distances.
        parts: [u32; 2],
        size: (i32, i32),
    }

    impl Canvas {
        unsafe fn new(gl: &Gl) -> Self {
            let (mut frame, mut parts) = (0, [0; 2]);
            (gl.glGenFramebuffers)(1, &mut frame);
            (gl.glGenRenderbuffers)(2, parts.as_mut_ptr());
            Self { frame, parts, size: (0, 0) }
        }

        /// Makes the next drawing land here. False if the card can't.
        unsafe fn aim(&mut self, gl: &Gl, size: (i32, i32)) -> bool {
            (gl.glBindFramebuffer)(FRAMEBUFFER, self.frame);
            if self.size == size {
                return true;
            }
            self.size = size;
            // Plain 8-bit colour with 24-bit distance.
            for (part, (kind, place)) in self.parts.iter().zip([(0x8058, 0x8CE0), (0x81A6, 0x8D00)]) {
                (gl.glBindRenderbuffer)(RENDERBUFFER, *part);
                (gl.glRenderbufferStorage)(RENDERBUFFER, kind, size.0, size.1);
                (gl.glFramebufferRenderbuffer)(FRAMEBUFFER, place, RENDERBUFFER, *part);
            }
            (gl.glCheckFramebufferStatus)(FRAMEBUFFER) == FRAMEBUFFER_COMPLETE
        }

        /// Copies the finished frame to the window.
        #[cfg_attr(any(target_os = "ios", target_os = "android"), allow(dead_code))]
        unsafe fn show(&self, gl: &Gl) {
            let (w, h) = self.size;
            (gl.glBindFramebuffer)(DRAW_FRAMEBUFFER, 0);
            (gl.glBlitFramebuffer)(0, 0, w, h, 0, 0, w, h, GL_COLOR_BUFFER_BIT, GL_NEAREST);
            (gl.glBindFramebuffer)(FRAMEBUFFER, 0);
        }
    }

    /// A figure's faces, those looking the same way together.
    struct Shape {
        buffers: Program,
        /// Where the corners of each direction start.
        starts: [i32; 7],
        /// The place along its axis of the hindmost face of each direction.
        edges: [f32; 6],
        /// Keeping it keeps its address.
        model: Arc<Model>,
    }

    /// Four-cornered pieces, and how many numbers of `Fine::order` they take.
    struct Piece {
        shape: Program,
        count: i32,
    }

    /// What the card holds of the detailed dirt.
    struct Fine {
        program: u32,
        /// Each chunk's shape near and far.
        chunks: Vec<[Piece; 2]>,
        /// The version each chunk is from.
        made: Vec<u64>,
        beyond: Piece,
        /// The order to draw corners in, and how many pieces it is long.
        order: (u32, usize),
        /// Tops, earth beyond, layers and stones.
        pictures: [u32; 4],
        /// The `Detail` these came from, and its versions.
        id: u64,
        version: u64,
        earth: u64,
    }

    /// The window's OpenGL context. On iOS the app owns it instead.
    #[cfg(windows)]
    struct Surface {
        window: HWND,
        dc: HDC,
        context: HGLRC,
    }

    #[cfg(any(target_os = "ios", target_os = "android"))]
    struct Surface;

    #[cfg(target_os = "linux")]
    use crate::linux::Surface;

    pub struct Gpu {
        gl: Gl,
        #[cfg_attr(any(target_os = "ios", target_os = "android"), allow(dead_code))]
        surface: Surface,
        name: String,
        terrain: Program,
        /// Set up when detailed dirt is first drawn.
        fine: Option<Fine>,
        /// The card can't draw it, so don't ask again.
        no_fine: bool,
        flat: Program,
        figure: u32,
        /// Figures already on the card. Keeping each `Arc` keeps its address.
        figures: HashMap<*const Model, Shape>,
        /// The last shape of each `Figure::loose` number.
        loose: Vec<Option<Shape>>,
        ground: u32,
        beyond: u32,
        pack: u32,
        arcade: u32,
        picture: u32,
        atlas: u32,
        /// Heights the mesh was built from, and its number of corners.
        heights: (Vec<f32>, Vec<f32>),
        /// They were split up for a curved view.
        curved: bool,
        corners: i32,
        /// The plain dirt may have changed since it was last drawn.
        plain_stale: bool,
        /// The pack picture on the card. Keeping it keeps its address, so a
        /// new one can't be taken for it.
        pack_kept: Option<Arc<Vec<u32>>>,
        /// Where frames are drawn before they are shown.
        canvas: Option<Canvas>,
        picture_size: (usize, usize),
        texels: Vec<u32>,
    }

    #[cfg(windows)]
    impl Drop for Surface {
        fn drop(&mut self) {
            // SAFETY: both handles came from `new` and are released once.
            unsafe {
                wglMakeCurrent(self.dc, std::ptr::null_mut());
                wglDeleteContext(self.context);
                ReleaseDC(self.window, self.dc);
            }
        }
    }

    impl Gpu {
        /// Takes over the OpenGL ES 3.0 context current on this thread, which
        /// must stay current for every later call.
        #[cfg(any(target_os = "ios", target_os = "android"))]
        pub fn current() -> Result<Self, String> {
            // SAFETY: the caller made a context current.
            unsafe { Self::set_up(Surface) }
        }

        /// Sets the window up for the graphics card. Call before anything
        /// else is drawn in it, and drop the `Gpu` before the window.
        #[cfg(windows)]
        pub fn new(window: &minifb::Window) -> Result<Self, String> {
            let hwnd = window.get_window_handle() as HWND;
            // SAFETY: the window is open, the context is made current on this
            // thread before any OpenGL call, and is destroyed on failure.
            unsafe {
                let dc = GetDC(hwnd);
                if dc.is_null() {
                    return Err("the window has no drawing surface".into());
                }
                let mut pfd: PIXELFORMATDESCRIPTOR = std::mem::zeroed();
                pfd.nSize = std::mem::size_of::<PIXELFORMATDESCRIPTOR>() as u16;
                pfd.nVersion = 1;
                pfd.dwFlags = PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL | PFD_DOUBLEBUFFER;
                pfd.iPixelType = PFD_TYPE_RGBA;
                pfd.cColorBits = 32;
                pfd.cDepthBits = 24;
                let format = ChoosePixelFormat(dc, &pfd);
                if format == 0 || SetPixelFormat(dc, format, &pfd) == 0 {
                    ReleaseDC(hwnd, dc);
                    return Err("no suitable pixel format".into());
                }
                let context = wglCreateContext(dc);
                if context.is_null() || wglMakeCurrent(dc, context) == 0 {
                    if !context.is_null() {
                        wglDeleteContext(context);
                    }
                    ReleaseDC(hwnd, dc);
                    return Err("OpenGL would not start".into());
                }
                // Dropping the surface on failure closes it.
                Self::set_up(Surface { window: hwnd, dc, context })
            }
        }

        /// As on Windows.
        #[cfg(target_os = "linux")]
        pub fn new(window: &minifb::Window) -> Result<Self, String> {
            let surface = Surface::new(window.get_window_handle() as std::ffi::c_ulong)?;
            load()?;
            // SAFETY: the surface's context is current on this thread.
            unsafe { Self::set_up(surface) }
        }

        unsafe fn set_up(surface: Surface) -> Result<Self, String> {
            let text = |what: u32| {
                let p = glGetString(what);
                if p.is_null() {
                    String::new()
                } else {
                    CStr::from_ptr(p as *const c_char).to_string_lossy().into_owned()
                }
            };
            let name = text(GL_RENDERER);
            #[cfg(windows)]
            {
                let version = text(GL_VERSION);
                let mut parts = version.split(['.', ' ']).map(|n| n.parse::<u32>().unwrap_or(0));
                let number = (parts.next().unwrap_or(0), parts.next().unwrap_or(0));
                if number < (3, 3) || name.contains("GDI Generic") {
                    return Err(format!("needs OpenGL 3.3, but {name} has {version}"));
                }
                // No waiting for the monitor: `--fps` sets the pace.
                if let Some(f) = find("wglSwapIntervalEXT\0") {
                    let set: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(f);
                    set(0);
                }
            }
            let gl = Gl::load()?;
            let field = |s: &str| {
                s.replace("FIELD_W", &W.to_string())
                    .replace("FIELD_H", &FIELD_ROWS.to_string())
                    .replace("FIELD_Y", &format!("{FIELD_TOP}.0"))
            };
            let terrain = program(&gl, &terrain_vertex(), &field(TERRAIN_FRAGMENT), &[3, 3, 2])?;
            let flat = program(&gl, FLAT_VERTEX, FLAT_FRAGMENT, &[3, 2, 4, 1])?;
            let vertex = FIGURE_VERTEX.replace("FOOT", &format!("{:.1}", crate::figures::FOOT));
            let figure = link(&gl, &vertex, FIGURE_FRAGMENT)?;
            let mut t = [0u32; 6];
            glGenTextures(6, t.as_mut_ptr());
            for id in t {
                glBindTexture(GL_TEXTURE_2D, id);
                for (key, value) in [
                    (GL_TEXTURE_MIN_FILTER, GL_NEAREST as i32),
                    (GL_TEXTURE_MAG_FILTER, GL_NEAREST as i32),
                    (GL_TEXTURE_WRAP_S, CLAMP_TO_EDGE),
                    (GL_TEXTURE_WRAP_T, CLAMP_TO_EDGE),
                ] {
                    glTexParameteri(GL_TEXTURE_2D, key, value);
                }
                upload(id, &[0], 1, 1);
            }
            glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
            glDepthFunc(GL_LESS);
            let [ground, beyond, pack, arcade, picture, atlas] = t;
            // On iOS the app has its own, shown only when it is finished.
            let canvas = (!cfg!(any(target_os = "ios", target_os = "android"))).then(|| Canvas::new(&gl));
            Ok(Self {
                gl,
                surface,
                name,
                terrain,
                fine: None,
                no_fine: false,
                flat,
                figure,
                figures: HashMap::new(),
                loose: Vec::new(),
                ground,
                beyond,
                pack,
                arcade,
                picture,
                atlas,
                heights: (Vec::new(), Vec::new()),
                curved: false,
                corners: 0,
                plain_stale: true,
                pack_kept: None,
                canvas,
                picture_size: (1, 1),
                texels: Vec::new(),
            })
        }

        /// The graphics card's name.
        pub fn name(&self) -> &str {
            &self.name
        }

        /// Starts a frame of this size.
        unsafe fn start(&mut self, (w, h): (usize, usize)) {
            if let Some(canvas) = self.canvas.as_mut() {
                if !canvas.aim(&self.gl, (w as i32, h as i32)) {
                    // Straight to the window, then.
                    (self.gl.glBindFramebuffer)(FRAMEBUFFER, 0);
                    self.canvas = None;
                }
            }
        }

        /// Draws one 3D frame. Call `present` to show it.
        pub fn draw_3d(&mut self, hf: &Heightfield, plan: &Plan, arcade: &[u32]) {
            assert!(arcade.len() >= W * H);
            let size = [plan.width as f32, plan.height as f32];
            let cam = &plan.cam;
            // Nothing is nearer than this; a later start keeps depth precise.
            let near = if cam.z > hf.dirt + 3.0 { 2.0 } else { 0.3 };
            let clip = [near, cam.far];
            // SAFETY: the context is current on this thread, buffers outlive
            // each call, and texture sizes are checked in `upload`.
            unsafe {
                self.start((plan.width, plan.height));
                if self.curved != hf.curved {
                    // Every shape has to be cut up differently.
                    self.curved = hf.curved;
                    self.heights = (Vec::new(), Vec::new());
                    self.plain_stale = true;
                    if let Some(fine) = &mut self.fine {
                        fine.id = 0;
                    }
                }
                let detail = hf.detail.as_deref().filter(|_| self.prepare_fine());
                if let Some(detail) = detail {
                    self.load_fine(hf, detail);
                    // The plain dirt isn't kept up meanwhile.
                    self.plain_stale = true;
                } else if plan.terrain_changed || self.plain_stale {
                    self.load_terrain(hf);
                    self.plain_stale = false;
                }
                upload(self.arcade, arcade, W, H);
                let [hose, sprites] = self.load_sprites(plan);

                glViewport(0, 0, plan.width as i32, plan.height as i32);
                glDisable(GL_BLEND);
                glDisable(GL_DEPTH_TEST);
                glDepthMask(1);
                glClear(GL_DEPTH_BUFFER_BIT);
                let (top, bottom) = plan.backdrop.colours();
                let mut sky = Shapes::default();
                let full = [0.0, 0.0, size[0], size[1]];
                sky.rect(full, 1.0, [0.0; 4], rgba(top, 1.0), rgba(bottom, 1.0), FLAT);
                self.draw_shapes(&sky, self.arcade, size, ANY_DEPTH);

                glEnable(GL_DEPTH_TEST);
                let (f, r) = cam.basis();
                let gl = &self.gl;
                let fine = self.fine.as_ref().filter(|_| detail.is_some());
                let program = fine.map_or(self.terrain.id, |f| f.program);
                (gl.glUseProgram)(program);
                let at = |name: &CStr| (gl.glGetUniformLocation)(program, name.as_ptr());
                (gl.glUniform3f)(at(c"eye"), cam.x, cam.y, cam.z);
                (gl.glUniform4f)(at(c"basis"), f.0, f.1, r.0, r.1);
                (gl.glUniform4f)(at(c"view"), cam.focal(plan.width), cam.horizon, size[0], size[1]);
                (gl.glUniform2f)(at(c"clip"), clip[0], clip[1]);
                (gl.glUniform2f)(at(c"bend"), cam.bend, cam.bend_from);
                (gl.glUniform2f)(at(c"haze"), cam.fog_start, cam.far);
                let fog = rgba(plan.fog, 1.0);
                (gl.glUniform3f)(at(c"fog"), fog[0], fog[1], fog[2]);
                if let Some(fine) = fine {
                    (gl.glUniform1f)(at(c"dirt"), hf.dirt);
                    self.draw_fine(fine, plan);
                } else {
                (gl.glUniform2f)(at(c"dirt"), hf.dirt, crate::modes::DIRT_HEIGHT / hf.dirt);
                let scale = hf.hd_bg.as_ref().map_or(0, |(_, k)| *k as i32);
                (gl.glUniform1i)(at(c"pack_scale"), scale);
                for (unit, (name, id)) in
                    [(c"ground", self.ground), (c"beyond", self.beyond), (c"pack", self.pack)].iter().enumerate()
                {
                    (gl.glActiveTexture)(TEXTURE0 + unit as u32);
                    glBindTexture(GL_TEXTURE_2D, *id);
                    (gl.glUniform1i)(at(name), unit as i32);
                }
                (gl.glActiveTexture)(TEXTURE0);
                (gl.glBindVertexArray)(self.terrain.vao);
                glDrawArrays(GL_TRIANGLES, 0, self.corners);
                }

                // The hose lies under everyone; then the solid figures; then
                // sprites, in order from far to near, so they only need
                // testing against what is already there.
                glDepthMask(0);
                self.draw_shapes(&hose, self.atlas, size, clip);
                glDepthMask(1);
                for figure in &plan.figures {
                    self.draw_figure(figure, plan, clip);
                }
                glDepthMask(0);
                self.draw_shapes(&sprites, self.atlas, size, clip);
                glDisable(GL_DEPTH_TEST);
                glEnable(GL_BLEND);
                self.draw_shapes(&overlay_shapes(&plan.overlays), self.arcade, size, ANY_DEPTH);
                glDepthMask(1);
            }
        }

        /// Draws a finished picture, as large as fits with its shape kept.
        pub fn draw_picture(&mut self, pixels: &[u32], (w, h): (usize, usize), window: (usize, usize)) {
            // SAFETY: the context is current; `upload` checks the size.
            unsafe { upload(self.picture, pixels, w, h) };
            self.picture_size = (w, h);
            self.redraw_picture(window);
        }

        /// Draws the last picture again, without sending it to the card.
        pub fn redraw_picture(&mut self, (ww, wh): (usize, usize)) {
            let (w, h) = self.picture_size;
            let size = [ww as f32, wh as f32];
            let k = (size[0] / w as f32).min(size[1] / h as f32);
            let (sw, sh) = ((w as f32 * k).round(), (h as f32 * k).round());
            let (x, y) = (((size[0] - sw) / 2.0).floor(), ((size[1] - sh) / 2.0).floor());
            let mut shape = Shapes::default();
            shape.picture([x, y, x + sw, y + sh], [0.0, 0.0, w as f32, h as f32], PICTURE);
            // SAFETY: as in `draw_3d`.
            unsafe {
                self.start((ww, wh));
                glViewport(0, 0, ww as i32, wh as i32);
                glDisable(GL_BLEND);
                glDisable(GL_DEPTH_TEST);
                glClearColor(0.0, 0.0, 0.0, 1.0);
                glClear(GL_COLOR_BUFFER_BIT);
                self.draw_shapes(&shape, self.picture, size, ANY_DEPTH);
            }
        }

        /// Draws overlays over the picture, in window pixels. `Map` and
        /// `Strip` need the arcade picture `draw_3d` sent, so not those.
        pub fn draw_overlays(&mut self, list: &[Overlay], (w, h): (usize, usize)) {
            // SAFETY: as in `draw_3d`.
            unsafe {
                glDisable(GL_DEPTH_TEST);
                glEnable(GL_BLEND);
                self.draw_shapes(&overlay_shapes(list), self.arcade, [w as f32, h as f32], ANY_DEPTH);
            }
        }

        /// Copies the drawn, not yet shown picture back, for checks.
        pub fn read_back(&mut self, w: usize, h: usize) -> Vec<u32> {
            let mut raw = vec![0u32; w * h];
            // SAFETY: `raw` holds w * h 4-byte pixels.
            unsafe { glReadPixels(0, 0, w as i32, h as i32, BGRA, GL_UNSIGNED_BYTE, raw.as_mut_ptr().cast()) };
            if cfg!(target_os = "android") {
                raw.iter_mut().for_each(|p| *p = *p & 0xFF00_FF00 | (*p & 0xFF) << 16 | *p >> 16 & 0xFF);
            }
            raw.chunks(w).rev().flatten().map(|p| p & 0xFFFFFF).collect()
        }

        /// Shows what was drawn.
        #[cfg(windows)]
        pub fn present(&mut self) {
            // SAFETY: `dc` belongs to the open window, whose context is current.
            unsafe {
                if let Some(canvas) = &self.canvas {
                    canvas.show(&self.gl);
                }
                SwapBuffers(self.surface.dc)
            };
        }

        /// Compiles what the detailed dirt needs, once. False where the card
        /// can't, which leaves the plain dirt.
        unsafe fn prepare_fine(&mut self) -> bool {
            if self.fine.is_some() || self.no_fine {
                return !self.no_fine;
            }
            let number = |v: f32| format!("{v:?}");
            let mut fragment = FINE_FRAGMENT.to_string();
            // Longer names first, where one holds another.
            for (name, value) in [
                ("MAX_SHADES", MAX_SHADES.to_string()),
                ("MAX_GLOWS", MAX_GLOWS.to_string()),
                ("FINE_W", number(detail::FINE_W as f32)),
                ("FINE_H", number(detail::FINE_ROWS as f32)),
                ("WALL_W", number(detail::WALL_W as f32)),
                ("WALL_H", number(detail::WALL_H as f32)),
                ("DEEP", number(detail::DEEP as f32)),
                ("FIELD.x", number(W as f32)),
                ("FIELD.y", number(FIELD_ROWS as f32)),
                ("SIDE0", number(detail::SIDES[0])),
                ("SIDE1", number(detail::SIDES[1])),
                ("SIDE2", number(detail::SIDES[2])),
                ("SIDE3", number(detail::SIDES[3])),
                (" D)", format!(" {})", number(detail::D as f32))),
                (" D;", format!(" {};", number(detail::D as f32))),
                (" D,", format!(" {},", number(detail::D as f32))),
            ] {
                fragment = fragment.replace(name, &value);
            }
            let program = match link(&self.gl, &terrain_vertex(), &fragment) {
                Ok(id) => id,
                Err(e) => {
                    eprintln!("digdug: drawing plain dirt: {e}");
                    self.no_fine = true;
                    return false;
                }
            };
            let sizes = [3, 3, 2];
            let mut order = 0;
            (self.gl.glGenBuffers)(1, &mut order);
            let empty = || {
                let shape = buffers(&self.gl, program, &sizes);
                (self.gl.glBindBuffer)(ELEMENT_ARRAY_BUFFER, order);
                Piece { shape, count: 0 }
            };
            let number = detail::CHUNKS_X * detail::CHUNKS_Y;
            let chunks = (0..number).map(|_| [empty(), empty()]).collect();
            let beyond = empty();
            (self.gl.glBindVertexArray)(0);
            let mut pictures = [0u32; 4];
            glGenTextures(4, pictures.as_mut_ptr());
            for (i, id) in pictures.into_iter().enumerate() {
                glBindTexture(GL_TEXTURE_2D, id);
                // Sharp up close; smaller sizes far away, so it doesn't glitter.
                let levels = [detail::LEVELS as i32, detail::LEVELS as i32, 1, 3][i];
                let small = if levels > 1 { GL_LINEAR_MIPMAP_LINEAR } else { GL_NEAREST };
                for (key, value) in [
                    (GL_TEXTURE_MIN_FILTER, small as i32),
                    (GL_TEXTURE_MAG_FILTER, GL_NEAREST as i32),
                    (GL_TEXTURE_WRAP_S, if i == 3 { GL_REPEAT as i32 } else { CLAMP_TO_EDGE }),
                    (GL_TEXTURE_WRAP_T, CLAMP_TO_EDGE),
                    (TEXTURE_MAX_LEVEL, levels - 1),
                ] {
                    glTexParameteri(GL_TEXTURE_2D, key, value);
                }
            }
            for level in 0..3 {
                upload_level(pictures[3], level, detail::wall_pattern(level), detail::WALL_W >> level, detail::WALL_H >> level);
            }
            self.fine = Some(Fine { program, chunks, made: vec![0; number], beyond, order: (order, 0), pictures, id: 0, version: 0, earth: 0 });
            true
        }

        /// Sends the card whatever changed in the detailed dirt.
        unsafe fn load_fine(&mut self, hf: &Heightfield, from: &Detail) {
            let Some(mut fine) = self.fine.take() else { return };
            if fine.id != from.id {
                (fine.id, fine.version, fine.earth) = (from.id, 0, 0);
                fine.made.fill(0);
            }
            let (fw, rows) = (detail::FINE_W, detail::FINE_ROWS);
            if fine.earth != from.earth_version {
                fine.earth = from.earth_version;
                for level in 0..detail::LEVELS {
                    upload_level(fine.pictures[0], level, &from.ground[level], fw >> level, rows >> level);
                    upload_level(fine.pictures[1], level, &from.plain[level], fw >> level, rows >> level);
                }
                upload(fine.pictures[2], &from.layer, W, FIELD_ROWS);
                self.fill_piece(&mut fine.beyond, &mut fine.order, &terrain_mesh::build_beyond(hf));
            } else if fine.version != from.version {
                glBindTexture(GL_TEXTURE_2D, fine.pictures[0]);
                // Neighbouring rows of blocks go together.
                let stale = |r: usize| from.rows[r] > fine.version;
                let mut row = 0;
                while row < from.rows.len() {
                    let first = row;
                    while row < from.rows.len() && stale(row) {
                        row += 1;
                    }
                    if row > first {
                        for level in 0..detail::LEVELS {
                            let (w, y, h) = (fw >> level, (first * detail::SIDE) >> level, ((row - first) * detail::SIDE) >> level);
                            let part = &from.ground[level][y * w..(y + h) * w];
                            let (level, y, w, h) = (level as i32, y as i32, w as i32, h as i32);
                            glTexSubImage2D(GL_TEXTURE_2D, level, 0, y, w, h, BGRA, GL_UNSIGNED_BYTE, part.as_ptr().cast());
                        }
                    }
                    row += 1;
                }
            }
            fine.version = from.version;
            let stale: Vec<usize> = (0..from.chunks.len()).filter(|c| fine.made[*c] != from.chunks[*c]).collect();
            let build = |c: &usize| (*c, [false, true].map(|far| terrain_mesh::build_fine(from, hf, *c, far)));
            let made: Vec<(usize, [Vec<f32>; 2])> = if stale.len() < 4 {
                stale.iter().map(build).collect()
            } else {
                let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, 16);
                std::thread::scope(|scope| {
                    let share = stale.len().div_ceil(threads);
                    let jobs: Vec<_> =
                        stale.chunks(share).map(|part| scope.spawn(move || part.iter().map(build).collect::<Vec<_>>())).collect();
                    jobs.into_iter().flat_map(|j| j.join().expect("shaping dirt")).collect()
                })
            };
            for (c, meshes) in made {
                fine.made[c] = from.chunks[c];
                for (piece, mesh) in fine.chunks[c].iter_mut().zip(meshes) {
                    self.fill_piece(piece, &mut fine.order, &mesh);
                }
            }
            self.fine = Some(fine);
        }

        unsafe fn fill_piece(&self, piece: &mut Piece, order: &mut (u32, usize), mesh: &[f32]) {
            let pieces = mesh.len() / terrain_mesh::FLOATS / 4;
            piece.count = pieces as i32 * 6;
            self.fill_buffer(&piece.shape, mesh);
            if pieces > order.1 {
                order.1 = pieces.next_power_of_two();
                let list: Vec<u32> = (0..order.1 as u32).flat_map(|q| [0, 1, 2, 2, 1, 3].map(|i| q * 4 + i)).collect();
                // Not bound to any shape's own state, only refilled.
                (self.gl.glBindVertexArray)(0);
                (self.gl.glBindBuffer)(ARRAY_BUFFER, order.0);
                let bytes = std::mem::size_of_val(&list[..]) as isize;
                (self.gl.glBufferData)(ARRAY_BUFFER, bytes, list.as_ptr().cast(), STREAM_DRAW);
            }
        }

        /// Draws the detailed dirt; its program is in use, with the camera set.
        unsafe fn draw_fine(&self, fine: &Fine, plan: &Plan) {
            let gl = &self.gl;
            let at = |name: &CStr| (gl.glGetUniformLocation)(fine.program, name.as_ptr());
            for (unit, name) in [c"fine", c"plain", c"layer", c"stones"].into_iter().enumerate() {
                (gl.glActiveTexture)(TEXTURE0 + unit as u32);
                glBindTexture(GL_TEXTURE_2D, fine.pictures[unit]);
                (gl.glUniform1i)(at(name), unit as i32);
            }
            (gl.glActiveTexture)(TEXTURE0);
            let Lights { ambient, shades, glows } = &plan.lights;
            (gl.glUniform1f)(at(c"ambient"), *ambient);
            let (mut a, mut b) = (Vec::new(), Vec::new());
            for g in glows.iter().take(MAX_GLOWS) {
                a.extend_from_slice(&[g.at[0], g.at[1], g.at[2], g.radius]);
                b.extend_from_slice(&[g.rgb[0], g.rgb[1], g.rgb[2], g.over]);
            }
            let count = a.len() as i32 / 4;
            (gl.glUniform1i)(at(c"glows"), count);
            if count > 0 {
                (gl.glUniform4fv)(at(c"glow_at"), count, a.as_ptr());
                (gl.glUniform4fv)(at(c"glow_rgb"), count, b.as_ptr());
            }
            // Only chunks that can be seen, the nearest first, so that what
            // they hide needn't be painted.
            let cam = &plan.cam;
            let (f, r) = cam.basis();
            let wide = (cam.fov / 2.0).tan();
            let side = detail::CHUNK as f32;
            let mut order: Vec<(f32, usize)> = Vec::new();
            for c in 0..fine.chunks.len() {
                let (x, y) = ((c % detail::CHUNKS_X) as f32 * side, (c / detail::CHUNKS_X) as f32 * side);
                let corners = [(x, y), (x + side, y), (x, y + side), (x + side, y + side)].map(|(x, y)| {
                    let (dx, dy) = (x - cam.x, y - cam.y);
                    (dx * f.0 + dy * f.1, dx * r.0 + dy * r.1)
                });
                let near = corners.iter().map(|c| c.0).fold(f32::INFINITY, f32::min);
                let hidden = corners.iter().all(|c| c.0 < 0.0)
                    || near > cam.far
                    || corners.iter().all(|c| c.1 > c.0 * wide + 1.0)
                    || corners.iter().all(|c| -c.1 > c.0 * wide + 1.0);
                if !hidden {
                    order.push((near, c));
                }
            }
            order.sort_by(|a, b| a.0.total_cmp(&b.0));
            let (count, shade_at, shade_throw) = (at(c"shades"), at(c"shade_at"), at(c"shade_throw"));
            let mut last: Vec<f32> = Vec::new();
            // Each chunk is told only of the shadows that touch it.
            let mut tell = |[x0, y0, x1, y1]: [f32; 4]| {
                (a.clear(), b.clear());
                for s in shades.iter().take(MAX_SHADES) {
                    let (ex, ey) = (s.at[0] + s.throw[0], s.at[1] + s.throw[1]);
                    let clear = s.at[0].max(ex) + s.radius < x0
                        || s.at[0].min(ex) - s.radius > x1
                        || s.at[1].max(ey) + s.radius < y0
                        || s.at[1].min(ey) - s.radius > y1;
                    if !clear {
                        a.extend_from_slice(&[s.at[0], s.at[1], s.at[2], s.radius]);
                        b.extend_from_slice(&[s.throw[0], s.throw[1], s.strength, 0.0]);
                    }
                }
                if a != last {
                    let n = a.len() as i32 / 4;
                    (gl.glUniform1i)(count, n);
                    if n > 0 {
                        (gl.glUniform4fv)(shade_at, n, a.as_ptr());
                        (gl.glUniform4fv)(shade_throw, n, b.as_ptr());
                    }
                    last.clone_from(&a);
                }
            };
            (gl.glUniform1i)(count, 0);
            let draw = |piece: &Piece| {
                (gl.glBindVertexArray)(piece.shape.vao);
                glDrawElements(GL_TRIANGLES, piece.count, GL_UNSIGNED_INT, std::ptr::null());
            };
            // Bumps smaller than a pixel or so are left out.
            let far = cam.focal(plan.width) / detail::D as f32 / 1.6;
            for (near, c) in order {
                let (x, y) = ((c % detail::CHUNKS_X) as f32 * side, (c / detail::CHUNKS_X) as f32 * side);
                tell([x, y, x + side, y + side]);
                draw(&fine.chunks[c][usize::from(near > far)]);
            }
            tell([f32::NEG_INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::INFINITY]);
            draw(&fine.beyond);
        }

        /// Shows what was drawn.
        #[cfg(target_os = "linux")]
        pub fn present(&mut self) {
            if let Some(canvas) = &self.canvas {
                // SAFETY: the context is current.
                unsafe { canvas.show(&self.gl) };
            }
            self.surface.swap();
        }

        unsafe fn draw_figure(&mut self, figure: &Figure, plan: &Plan, clip: [f32; 2]) {
            let key = Arc::as_ptr(&figure.model);
            let shape = if let Some(number) = figure.loose.map(usize::from) {
                while self.loose.len() <= number {
                    self.loose.push(None);
                }
                if self.loose[number].as_ref().map(|s| Arc::as_ptr(&s.model)) != Some(key) {
                    let old = self.loose[number].take().map(|s| s.buffers);
                    self.loose[number] = Some(self.make_shape(old, &figure.model));
                }
                self.loose[number].as_ref()
            } else {
                if !self.figures.contains_key(&key) {
                    let shape = self.make_shape(None, &figure.model);
                    self.figures.insert(key, shape);
                }
                self.figures.get(&key)
            };
            let Some(shape) = shape.filter(|s| s.starts[6] > 0) else { return };
            let gl = &self.gl;
            (gl.glUseProgram)(self.figure);
            let at = |name: &CStr| (gl.glGetUniformLocation)(self.figure, name.as_ptr());
            let l = figure.light;
            for (name, v) in [
                (c"at", figure.at),
                (c"ahead", figure.axes[0]),
                (c"left", figure.axes[1]),
                (c"up", figure.axes[2]),
                (c"light_a", [l[0], l[1], l[2]]),
                (c"light_b", [l[3], l[4], l[5]]),
                (c"eye", [plan.cam.x, plan.cam.y, plan.cam.z]),
            ] {
                (gl.glUniform3f)(at(name), v[0], v[1], v[2]);
            }
            let (f, r) = plan.cam.basis();
            let (w, h) = (plan.width as f32, plan.height as f32);
            (gl.glUniform4f)(at(c"basis"), f.0, f.1, r.0, r.1);
            (gl.glUniform4f)(at(c"view"), plan.cam.focal(plan.width), plan.cam.horizon, w, h);
            (gl.glUniform2f)(at(c"clip"), clip[0], clip[1]);
            (gl.glUniform2f)(at(c"bend"), plan.cam.bend, plan.cam.bend_from);
            (gl.glUniform1f)(at(c"lead"), figure.lead);
            (gl.glUniform1f)(at(c"foot"), figure.foot);
            (gl.glUniform3f)(at(c"tint"), figure.tint[0], figure.tint[1], figure.tint[2]);
            (gl.glUniform2f)(at(c"haze"), plan.cam.fog_start, plan.cam.far);
            let fog = rgba(plan.fog, figure.fog);
            (gl.glUniform4f)(at(c"fog"), fog[0], fog[1], fog[2], fog[3]);
            (gl.glBindVertexArray)(shape.buffers.vao);
            // Faces that all look away from the eye needn't be sent.
            let (dx, dy) = (figure.at[0] - plan.cam.x, figure.at[1] - plan.cam.y);
            let eye = [plan.cam.x, plan.cam.y, plan.cam.above(dx * f.0 + dy * f.1)];
            // Loose shapes lie all over, each part with a drop of its own.
            let any = figure.loose.is_some() && plan.cam.bend > 0.0;
            for dir in 0..6 {
                let axis = figure.axes[dir / 2];
                let along: f32 = (0..3).map(|k| (eye[k] - figure.at[k]) * axis[k]).sum();
                let along = along / axis.iter().map(|v| v * v).sum::<f32>().max(1e-9);
                let seen = if dir % 2 == 0 { along > shape.edges[dir] } else { along < shape.edges[dir] };
                let (start, end) = (shape.starts[dir], shape.starts[dir + 1]);
                if (seen || any) && end > start {
                    glDrawArrays(GL_TRIANGLES, start, end - start);
                }
            }
        }

        /// Sends a figure to the card, into old buffers if there are some.
        unsafe fn make_shape(&self, old: Option<Program>, model: &Arc<Model>) -> Shape {
            let mut data = Vec::with_capacity(model.faces.len() * 42);
            let (mut starts, mut edges) = ([0; 7], [0.0; 6]);
            for dir in 0..6 {
                let mut edge = if dir % 2 == 0 { f32::INFINITY } else { f32::NEG_INFINITY };
                for face in model.faces.iter().filter(|f| usize::from(f.dir) == dir) {
                    let at = face.corners[0][dir / 2];
                    edge = if dir % 2 == 0 { edge.min(at) } else { edge.max(at) };
                    let c = rgba(face.rgb, 1.0);
                    for i in [0, 1, 2, 0, 2, 3] {
                        data.extend_from_slice(&face.corners[i]);
                        data.extend_from_slice(&[f32::from(face.dir), c[0], c[1], c[2]]);
                    }
                }
                (starts[dir + 1], edges[dir]) = ((data.len() / 7) as i32, edge);
            }
            let buffers = old.unwrap_or_else(|| buffers(&self.gl, self.figure, &[3, 1, 3]));
            self.fill_buffer(&buffers, &data);
            Shape { buffers, starts, edges, model: model.clone() }
        }

        unsafe fn load_terrain(&mut self, hf: &Heightfield) {
            self.texels.clear();
            let cells = hf.color.iter().zip(&hf.kind);
            self.texels.extend(cells.map(|(c, k)| (c & 0xFFFFFF) | (*k as u32) << 24));
            upload(self.ground, &self.texels, W, FIELD_ROWS);
            upload(self.beyond, &hf.outside, W, FIELD_ROWS);
            if let Some((bg, k)) = &hf.hd_bg {
                if !self.pack_kept.as_ref().is_some_and(|kept| Arc::ptr_eq(kept, bg)) {
                    upload(self.pack, bg, W * k, H * k);
                    self.pack_kept = Some(bg.clone());
                }
            }
            if self.heights.0 != hf.height || self.heights.1 != hf.outside_height {
                let mesh = terrain_mesh::build(hf);
                self.corners = (mesh.len() / terrain_mesh::FLOATS) as i32;
                self.fill_buffer(&self.terrain, &mesh);
                self.heights.0.clone_from(&hf.height);
                self.heights.1.clone_from(&hf.outside_height);
            }
        }

        /// Packs this frame's sprite pictures into one texture and lays the
        /// hose and the sprites out from far to near.
        unsafe fn load_sprites(&mut self, plan: &Plan) -> [Shapes; 2] {
            let [mut hose, mut shapes] = [Shapes::default(), Shapes::default()];
            for d in &plan.hose {
                let r = [d.x - d.half, d.y - d.half, d.x + d.half, d.y + d.half];
                hose.fill(r, d.distance, rgba(d.rgb, 1.0));
            }
            let mut order: Vec<_> = plan.sprites.iter().collect();
            order.sort_by(|a, b| b.distance.total_cmp(&a.distance));
            let (mut x, mut y, mut row) = (0, 0, 0);
            self.texels.clear();
            for b in order {
                let (sw, sh) = (b.image.w, b.image.h);
                let k = b.hd.map_or(1, |(_, k)| k);
                let (w, h) = (sw * k, sh * k);
                if w > ATLAS_W {
                    continue;
                }
                if x + w > ATLAS_W {
                    (x, y, row) = (0, y + row, 0);
                }
                row = row.max(h);
                if self.texels.len() < (y + row) * ATLAS_W {
                    self.texels.resize((y + row) * ATLAS_W, 0);
                }
                for py in 0..h {
                    for px in 0..w {
                        let original = b.image.pixels[py / k * sw + px / k];
                        let p = match b.hd {
                            Some((pack, _)) if original != EYE_BLACK => pack[py * w + px],
                            _ => original,
                        };
                        self.texels[(y + py) * ATLAS_W + x + px] = if p == 0 { 0 } else { p | 0xFF00_0000 };
                    }
                }
                let uv = [x as f32, y as f32, (x + w) as f32, (y + h) as f32];
                let haze = rgba(plan.fog, b.fog.min(1.0));
                shapes.rect([b.left, b.top, b.right, b.bottom], b.near.max(0.5), uv, haze, haze, SPRITE);
                x += w;
            }
            if !self.texels.is_empty() {
                upload(self.atlas, &self.texels, ATLAS_W, self.texels.len() / ATLAS_W);
            }
            [hose, shapes]
        }

        unsafe fn fill_buffer(&self, p: &Program, data: &[f32]) {
            (self.gl.glBindBuffer)(ARRAY_BUFFER, p.vbo);
            let bytes = std::mem::size_of_val(data) as isize;
            (self.gl.glBufferData)(ARRAY_BUFFER, bytes, data.as_ptr().cast(), STREAM_DRAW);
        }

        unsafe fn draw_shapes(&self, shapes: &Shapes, texture: u32, size: [f32; 2], clip: [f32; 2]) {
            if shapes.0.is_empty() {
                return;
            }
            let gl = &self.gl;
            self.fill_buffer(&self.flat, &shapes.0);
            (gl.glUseProgram)(self.flat.id);
            let at = |name: &CStr| (gl.glGetUniformLocation)(self.flat.id, name.as_ptr());
            (gl.glUniform2f)(at(c"size"), size[0], size[1]);
            (gl.glUniform2f)(at(c"clip"), clip[0], clip[1]);
            (gl.glUniform1i)(at(c"picture"), 0);
            glBindTexture(GL_TEXTURE_2D, texture);
            (gl.glBindVertexArray)(self.flat.vao);
            glDrawArrays(GL_TRIANGLES, 0, (shapes.0.len() / FLAT_FLOATS) as i32);
        }
    }

    fn overlay_shapes(list: &[Overlay]) -> Shapes {
        let mut s = Shapes::default();
        let at = |x: i32, y: i32, w: i32, h: i32| [x as f32, y as f32, (x + w) as f32, (y + h) as f32];
        for o in list {
            match *o {
                Overlay::Fill { x, y, w, h, rgb } => s.fill(at(x, y, w, h), 1.0, rgba(rgb, 1.0)),
                Overlay::Dim { x, y, w, h, keep } => s.fill(at(x, y, w, h), 1.0, [0.0, 0.0, 0.0, 1.0 - keep]),
                Overlay::Map { x, y, w, h } => {
                    s.picture(at(x, y, w, h), [0.0, 0.0, W as f32, H as f32], PICTURE)
                }
                Overlay::Strip { x, y, row, rows, scale } => {
                    let (w, h) = ((W * scale) as i32, (rows * scale) as i32);
                    let mode = if strip_on_black(row) { LETTERS_ON_BLACK } else { LETTERS };
                    let uv = [0.0, row as f32, W as f32, (row + rows) as f32];
                    s.picture(at(x, y, w, h), uv, mode);
                }
            }
        }
        s
    }

    /// Replaces a texture's picture (0xAARRGGBB pixels).
    unsafe fn upload(texture: u32, pixels: &[u32], w: usize, h: usize) {
        upload_level(texture, 0, pixels, w, h);
    }

    /// The same for one of its smaller sizes.
    unsafe fn upload_level(texture: u32, level: usize, pixels: &[u32], w: usize, h: usize) {
        assert!(pixels.len() >= w * h);
        glBindTexture(GL_TEXTURE_2D, texture);
        let (level, w, h) = (level as i32, w as i32, h as i32);
        glTexImage2D(GL_TEXTURE_2D, level, STORED, w, h, 0, BGRA, GL_UNSIGNED_BYTE, pixels.as_ptr().cast());
        if cfg!(target_os = "android") {
            // Red is read from blue, and blue from red.
            glTexParameteri(GL_TEXTURE_2D, 0x8E42, 0x1905);
            glTexParameteri(GL_TEXTURE_2D, 0x8E44, 0x1903);
        }
    }

    /// Compiles a program and describes its corners: `sizes` lists how many
    /// floats each input takes.
    unsafe fn program(gl: &Gl, vertex: &str, fragment: &str, sizes: &[i32]) -> Result<Program, String> {
        Ok(buffers(gl, link(gl, vertex, fragment)?, sizes))
    }

    unsafe fn link(gl: &Gl, vertex: &str, fragment: &str) -> Result<u32, String> {
        let mut ok = 0;
        let mut log = [0u8; 1024];
        let mut len = 0;
        let message = |log: &[u8], len: i32| String::from_utf8_lossy(&log[..len.max(0) as usize]).into_owned();
        let id = (gl.glCreateProgram)();
        for (kind, source) in [(VERTEX_SHADER, vertex), (FRAGMENT_SHADER, fragment)] {
            let shader = (gl.glCreateShader)(kind);
            #[cfg(any(target_os = "ios", target_os = "android"))]
            let source = &source.replace(
                "#version 330",
                "#version 300 es\nprecision highp float;\nprecision highp int;\nprecision highp sampler2D;",
            );
            let (text, size) = (source.as_ptr() as *const c_char, source.len() as i32);
            (gl.glShaderSource)(shader, 1, &text, &size);
            (gl.glCompileShader)(shader);
            (gl.glGetShaderiv)(shader, COMPILE_STATUS, &mut ok);
            if ok == 0 {
                (gl.glGetShaderInfoLog)(shader, 1024, &mut len, log.as_mut_ptr().cast());
                return Err(format!("shader: {}", message(&log, len)));
            }
            (gl.glAttachShader)(id, shader);
        }
        (gl.glLinkProgram)(id);
        (gl.glGetProgramiv)(id, LINK_STATUS, &mut ok);
        if ok == 0 {
            (gl.glGetProgramInfoLog)(id, 1024, &mut len, log.as_mut_ptr().cast());
            return Err(format!("shader link: {}", message(&log, len)));
        }
        Ok(id)
    }

    unsafe fn buffers(gl: &Gl, id: u32, sizes: &[i32]) -> Program {
        let (mut vao, mut vbo) = (0, 0);
        (gl.glGenVertexArrays)(1, &mut vao);
        (gl.glGenBuffers)(1, &mut vbo);
        (gl.glBindVertexArray)(vao);
        (gl.glBindBuffer)(ARRAY_BUFFER, vbo);
        let stride = sizes.iter().sum::<i32>() * 4;
        let mut offset = 0usize;
        for (i, n) in sizes.iter().enumerate() {
            (gl.glVertexAttribPointer)(i as u32, *n, GL_FLOAT, 0, stride, offset as *const c_void);
            (gl.glEnableVertexAttribArray)(i as u32);
            offset += *n as usize * 4;
        }
        Program { id, vao, vbo }
    }
}
