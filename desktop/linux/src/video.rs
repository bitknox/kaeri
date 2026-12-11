//! The video area: a `GtkGLArea` mpv draws into through the render API, inside a
//! `GtkGraphicsOffload`, so the compositor can scan the video out directly when nothing covers
//! it and the native controls draw over it when they do. Celluloid 0.30's arrangement.

use std::{
    cell::{Cell, OnceCell, RefCell},
    ffi::{CString, c_char, c_void},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

use gtk::{gdk, glib, prelude::*};
use kaeri_mpv_host::{GlRenderer, Mpv, NativeDisplay};

#[link(name = "EGL")]
unsafe extern "C" {
    fn eglGetProcAddress(name: *const c_char) -> *mut c_void;
}

const GL_FRAMEBUFFER_BINDING: u32 = 0x8CA6;
type GetIntegerv = unsafe extern "C" fn(u32, *mut i32);

const GL_FRAMEBUFFER: u32 = 0x8D40;
const GL_READ_FRAMEBUFFER: u32 = 0x8CA8;
const GL_DRAW_FRAMEBUFFER: u32 = 0x8CA9;
const GL_COLOR_ATTACHMENT0: u32 = 0x8CE0;
const GL_COLOR_BUFFER_BIT: u32 = 0x4000;
const GL_TEXTURE_2D: u32 = 0x0DE1;
const GL_TEXTURE_BINDING_2D: u32 = 0x8069;
const GL_TEXTURE_MIN_FILTER: u32 = 0x2801;
const GL_TEXTURE_MAG_FILTER: u32 = 0x2800;
const GL_NEAREST: i32 = 0x2600;
const GL_LINEAR: i32 = 0x2601;
const GL_RGBA: u32 = 0x1908;
const GL_RGBA8: i32 = 0x8058;
const GL_UNSIGNED_BYTE: u32 = 0x1401;

type GenNames = unsafe extern "C" fn(i32, *mut u32);
type DeleteNames = unsafe extern "C" fn(i32, *const u32);
type BindName = unsafe extern "C" fn(u32, u32);
type TexImage2d = unsafe extern "C" fn(u32, i32, i32, i32, i32, i32, u32, u32, *const c_void);
type TexParameteri = unsafe extern "C" fn(u32, u32, i32);
type FramebufferTexture2d = unsafe extern "C" fn(u32, u32, u32, u32, i32);
type BlitFramebuffer = unsafe extern "C" fn(i32, i32, i32, i32, i32, i32, i32, i32, u32, u32);
type Finish = unsafe extern "C" fn();

/// The few GL calls the frame keeper makes, looked up once the area's context is current.
#[derive(Clone, Copy)]
struct Gl {
    get_integerv: GetIntegerv,
    gen_textures: GenNames,
    delete_textures: DeleteNames,
    bind_texture: BindName,
    tex_image_2d: TexImage2d,
    tex_parameteri: TexParameteri,
    gen_framebuffers: GenNames,
    delete_framebuffers: DeleteNames,
    bind_framebuffer: BindName,
    framebuffer_texture_2d: FramebufferTexture2d,
    blit_framebuffer: BlitFramebuffer,
    finish: Finish,
}

impl Gl {
    fn load() -> Option<Self> {
        macro_rules! f {
            ($name:literal, $ty:ty) => {{
                let p = gl_proc($name);
                if p.is_null() {
                    return None;
                }
                // SAFETY: the GL function of that name has this signature.
                unsafe { std::mem::transmute::<*mut c_void, $ty>(p) }
            }};
        }
        Some(Self {
            get_integerv: f!("glGetIntegerv", GetIntegerv),
            gen_textures: f!("glGenTextures", GenNames),
            delete_textures: f!("glDeleteTextures", DeleteNames),
            bind_texture: f!("glBindTexture", BindName),
            tex_image_2d: f!("glTexImage2D", TexImage2d),
            tex_parameteri: f!("glTexParameteri", TexParameteri),
            gen_framebuffers: f!("glGenFramebuffers", GenNames),
            delete_framebuffers: f!("glDeleteFramebuffers", DeleteNames),
            bind_framebuffer: f!("glBindFramebuffer", BindName),
            framebuffer_texture_2d: f!("glFramebufferTexture2D", FramebufferTexture2d),
            blit_framebuffer: f!("glBlitFramebuffer", BlitFramebuffer),
            finish: f!("glFinish", Finish),
        })
    }
}

/// The last frame drawn, copied on the GPU as each frame draws while a roll is coming, for the
/// player to hold over the next episode's start (U1). A copy of the area as a widget finds
/// nothing between mpv's frames, and mpv's own copy waits on this thread's drawing, so the
/// copy is taken where the frame is drawn. Off, it copies nothing.
#[derive(Default)]
pub struct FrameKeep {
    wanted: Cell<bool>,
    discard: Cell<bool>,
    gl: OnceCell<Option<Gl>>,
    area: RefCell<glib::WeakRef<gtk::GLArea>>,
    texture: Cell<u32>,
    framebuffer: Cell<u32>,
    size: Cell<(i32, i32)>,
    drawn: Cell<bool>,
}

impl FrameKeep {
    /// Copy each frame from now (a roll is near), or stop copying. The last copy stays for
    /// the roll: the file's end can come just before it.
    pub fn want(&self, on: bool) {
        // A paused picture draws no new frame: the area draws it again for the copy.
        if on
            && !self.wanted.replace(true)
            && let Some(area) = self.area.borrow().upgrade()
        {
            area.queue_render();
        }
        self.wanted.set(on);
    }

    /// The roll is over, or never came: the copy goes, at the next frame drawn.
    pub fn discard(&self) {
        self.wanted.set(false);
        self.drawn.set(false);
        self.discard.set(true);
    }

    /// After mpv drew into `fbo`, `width` by `height`, with the area's context current.
    fn drew(&self, fbo: i32, width: i32, height: i32) {
        let Some(Some(gl)) = self.gl.get().copied() else { return };
        if self.discard.replace(false) {
            self.free(gl);
        }
        if !self.wanted.get() {
            return;
        }
        // SAFETY: the area's context is current; every name used was made in it.
        unsafe {
            let mut bound_texture = 0;
            (gl.get_integerv)(GL_TEXTURE_BINDING_2D, &raw mut bound_texture);
            if self.texture.get() == 0 || self.size.get() != (width, height) {
                if self.texture.get() != 0 {
                    (gl.delete_textures)(1, &self.texture.get());
                }
                let mut texture = 0;
                (gl.gen_textures)(1, &raw mut texture);
                (gl.bind_texture)(GL_TEXTURE_2D, texture);
                (gl.tex_image_2d)(
                    GL_TEXTURE_2D,
                    0,
                    GL_RGBA8,
                    width,
                    height,
                    0,
                    GL_RGBA,
                    GL_UNSIGNED_BYTE,
                    std::ptr::null(),
                );
                (gl.tex_parameteri)(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
                (gl.tex_parameteri)(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
                if self.framebuffer.get() == 0 {
                    let mut framebuffer = 0;
                    (gl.gen_framebuffers)(1, &raw mut framebuffer);
                    self.framebuffer.set(framebuffer);
                }
                (gl.bind_framebuffer)(GL_DRAW_FRAMEBUFFER, self.framebuffer.get());
                (gl.framebuffer_texture_2d)(
                    GL_DRAW_FRAMEBUFFER,
                    GL_COLOR_ATTACHMENT0,
                    GL_TEXTURE_2D,
                    texture,
                    0,
                );
                self.texture.set(texture);
                self.size.set((width, height));
            }
            (gl.bind_framebuffer)(GL_READ_FRAMEBUFFER, fbo as u32);
            (gl.bind_framebuffer)(GL_DRAW_FRAMEBUFFER, self.framebuffer.get());
            // GL's rows run bottom up; a texture's for GDK top down: the copy turns them over.
            (gl.blit_framebuffer)(
                0,
                0,
                width,
                height,
                0,
                height,
                width,
                0,
                GL_COLOR_BUFFER_BIT,
                GL_NEAREST as u32,
            );
            (gl.bind_framebuffer)(GL_FRAMEBUFFER, fbo as u32);
            (gl.bind_texture)(GL_TEXTURE_2D, bound_texture as u32);
        }
        self.drawn.set(true);
    }

    /// The last frame copied, as a texture the player can show; the keeper stops copying and
    /// the texture is its holder's. `None` when no frame was copied.
    pub fn take(&self) -> Option<gdk::Texture> {
        let Some(Some(gl)) = self.gl.get().copied() else { return None };
        let area = self.area.borrow().upgrade()?;
        if !self.drawn.get() || self.texture.get() == 0 {
            return None;
        }
        let context = area.context()?;
        area.make_current();
        let (width, height) = self.size.get();
        let id = self.texture.replace(0);
        self.wanted.set(false);
        self.drawn.set(false);
        // SAFETY: the context is current: the copy has landed before another context reads it.
        unsafe { (gl.finish)() };
        let builder = gdk::GLTextureBuilder::new()
            .set_context(Some(&context))
            .set_id(id)
            .set_width(width)
            .set_height(height)
            .set_format(gdk::MemoryFormat::R8g8b8a8Premultiplied);
        // GDK lets a texture go on the thread that made it, this one.
        let weak = glib::thread_guard::ThreadGuard::new(area.downgrade());
        let delete = gl.delete_textures as usize;
        // SAFETY: the texture `id` lives until GDK lets it go, and is deleted then, in its
        // context.
        let texture = unsafe {
            builder.build_with_release_func(move || {
                if let Some(area) = weak.get_ref().upgrade() {
                    area.make_current();
                    let delete = std::mem::transmute::<usize, DeleteNames>(delete);
                    delete(1, &id);
                }
            })
        };
        Some(texture)
    }

    /// Lets the copy go, with the area's context current.
    fn free(&self, gl: Gl) {
        self.drawn.set(false);
        // SAFETY: the area's context is current and made both names.
        unsafe {
            let texture = self.texture.replace(0);
            if texture != 0 {
                (gl.delete_textures)(1, &texture);
            }
            let framebuffer = self.framebuffer.replace(0);
            if framebuffer != 0 {
                (gl.delete_framebuffers)(1, &framebuffer);
            }
        }
    }
}

/// GL functions by name: GTK's context is EGL on Wayland and, since GTK 4.16, on X11 too, and
/// Mesa's EGL answers for the core functions as well as the extensions.
fn gl_proc(name: &str) -> *mut c_void {
    let Ok(name) = CString::new(name) else { return std::ptr::null_mut() };
    // SAFETY: a valid C string; EGL is loaded with GTK.
    unsafe { eglGetProcAddress(name.as_ptr()) }
}

/// The native display GTK runs on, for VA-API's interop with mpv's GL.
fn native_display(area: &gtk::GLArea) -> NativeDisplay {
    use gtk::glib::translate::ToGlibPtr;
    let display = area.display();
    if let Some(wayland) = display.downcast_ref::<gdk_wayland::WaylandDisplay>() {
        // SAFETY: a live GdkWaylandDisplay; the wl_display lives as long as it.
        let ptr = unsafe {
            gdk_wayland_sys::gdk_wayland_display_get_wl_display(wayland.to_glib_none().0)
        };
        return NativeDisplay::Wayland(ptr.cast());
    }
    if let Some(x11) = display.downcast_ref::<gdk_x11::X11Display>() {
        // SAFETY: a live GdkX11Display; the Display lives as long as it.
        let ptr = unsafe { gdk_x11_sys::gdk_x11_display_get_xdisplay(x11.to_glib_none().0) };
        return NativeDisplay::X11(ptr.cast());
    }
    NativeDisplay::None
}

/// How often frames were drawn, for the frame pacing notes.
#[derive(Default)]
pub struct Pacing {
    pub frames: Cell<u64>,
    pub since: Cell<Option<Instant>>,
    /// The longest gap between two draws in the current window, in milliseconds.
    pub worst_gap_ms: Cell<f64>,
    last: Cell<Option<Instant>>,
}

impl Pacing {
    fn drew(&self) {
        let now = Instant::now();
        if self.since.get().is_none() {
            self.since.set(Some(now));
        }
        if let Some(last) = self.last.get() {
            let gap = now.duration_since(last).as_secs_f64() * 1000.0;
            if gap > self.worst_gap_ms.get() {
                self.worst_gap_ms.set(gap);
            }
        }
        self.last.set(Some(now));
        self.frames.set(self.frames.get() + 1);
    }

    /// Frames per second since the last take, the worst gap, and a fresh window.
    pub fn take(&self) -> (f64, f64) {
        let fps = self
            .since
            .get()
            .map(|since| self.frames.get() as f64 / since.elapsed().as_secs_f64().max(0.001))
            .unwrap_or(0.0);
        let worst = self.worst_gap_ms.get();
        self.frames.set(0);
        self.since.set(Some(Instant::now()));
        self.worst_gap_ms.set(0.0);
        (fps, worst)
    }
}

/// The GL area, wired to `mpv`, and the widget to put in the window.
pub struct VideoArea {
    pub widget: gtk::Widget,
    /// The last frame, copied while a roll is coming (U1).
    pub keep: Rc<FrameKeep>,
    pub pacing: Rc<Pacing>,
    /// The GL context's version and whether it is GLES, once realised.
    pub gl: Rc<Cell<Option<(i32, i32, bool)>>>,
}

/// The video area on `mpv`. `ready` runs once mpv can draw into it: a file loaded before that
/// would find no video output and play without a picture.
pub fn video_area(mpv: Mpv, ready: impl FnOnce() + 'static) -> VideoArea {
    let gl = Rc::new(Cell::new(None));
    let ready = RefCell::new(Some(ready));
    let area =
        gtk::GLArea::builder().hexpand(true).vexpand(true).has_depth_buffer(false).build();
    area.set_auto_render(false);
    // New buffers hold nothing until drawn: a paused picture is drawn again at the new size,
    // or a resize (the mini player, a window dragged smaller) shows garbage until it plays.
    area.connect_resize(|area, _, _| area.queue_render());
    let renderer: Rc<RefCell<Option<GlRenderer>>> = Rc::default();
    let pacing = Rc::new(Pacing::default());
    let keep = Rc::new(FrameKeep::default());
    keep.area.replace(area.downgrade());

    // mpv says a frame is due on one of its threads; the main loop answers it, coalesced.
    let (due_tx, due_rx) = async_channel::bounded::<()>(1);
    let pending = Arc::new(AtomicBool::new(false));

    let keep_realize = Rc::clone(&keep);
    area.connect_realize({
        let renderer = Rc::clone(&renderer);
        let gl = Rc::clone(&gl);
        let pending = Arc::clone(&pending);
        move |area| {
            area.make_current();
            if let Some(e) = area.error() {
                tracing::error!(error = %e, "no GL context for the video");
                return;
            }
            if let Some(ctx) = area.context() {
                let (major, minor) = ctx.version();
                tracing::info!(gles = ctx.uses_es(), major, minor, "the video's GL context");
                gl.set(Some((major, minor, ctx.uses_es())));
            }
            keep_gl(&keep_realize);
            let native = native_display(area);
            tracing::info!(display = ?native, "the video's native display");
            // SAFETY: the area's context is current on this, the main thread, which every later
            // call on the renderer is made on, after make_current.
            let made = unsafe { GlRenderer::new(&mpv, Box::new(gl_proc), native, false) };
            match made {
                Ok(mut r) => {
                    let tx = due_tx.clone();
                    let pending = Arc::clone(&pending);
                    r.set_update_callback(move || {
                        if !pending.swap(true, Ordering::AcqRel) {
                            let _ = tx.try_send(());
                        }
                    });
                    *renderer.borrow_mut() = Some(r);
                    if let Some(ready) = ready.borrow_mut().take() {
                        ready();
                    }
                }
                Err(e) => tracing::error!(error = %e, "mpv's render context"),
            }
        }
    });

    area.connect_unrealize({
        let renderer = Rc::clone(&renderer);
        let keep_unrealize = Rc::clone(&keep);
        move |area| {
            area.make_current();
            // Freed on the GL thread with the context current, before the core goes.
            renderer.borrow_mut().take();
            if let Some(Some(gl)) = keep_unrealize.gl.get().copied() {
                keep_unrealize.free(gl);
            }
        }
    });

    area.connect_render({
        let renderer = Rc::clone(&renderer);
        let keep_render = Rc::clone(&keep);
        let pacing = Rc::clone(&pacing);
        move |area, _ctx| {
            let guard = renderer.borrow();
            let Some(r) = guard.as_ref() else { return glib::Propagation::Proceed };
            let mut fbo = 0;
            let get: Option<GetIntegerv> = {
                let p = gl_proc("glGetIntegerv");
                // SAFETY: the GL function of that name has this signature.
                (!p.is_null())
                    .then(|| unsafe { std::mem::transmute::<*mut c_void, GetIntegerv>(p) })
            };
            if let Some(get) = get {
                // SAFETY: GTK has bound the area's framebuffer, with its context current.
                unsafe { get(GL_FRAMEBUFFER_BINDING, &mut fbo) };
            }
            let scale = area.scale_factor();
            let (w, h) = (area.width() * scale, area.height() * scale);
            if let Err(e) = r.render(fbo, w, h, true) {
                tracing::warn!(error = %e, "a frame did not draw");
            }
            keep_render.drew(fbo, w, h);
            r.report_swap();
            pacing.drew();
            glib::Propagation::Stop
        }
    });

    // Each "frame due" from mpv: ask it on the GL thread, and draw when it says so.
    glib::spawn_future_local({
        let renderer = Rc::clone(&renderer);
        let area = area.downgrade();
        async move {
            while due_rx.recv().await.is_ok() {
                pending.store(false, Ordering::Release);
                let Some(area) = area.upgrade() else { return };
                if !area.is_realized() {
                    continue;
                }
                area.make_current();
                let due = renderer.borrow().as_ref().is_some_and(GlRenderer::frame_due);
                if due {
                    area.queue_render();
                }
            }
        }
    });

    let offload = gtk::GraphicsOffload::new(Some(&area));
    offload.set_black_background(true);
    VideoArea { widget: offload.upcast(), keep, pacing, gl }
}

/// The frame keeper's GL calls, looked up with the area's context current.
fn keep_gl(keep: &FrameKeep) {
    let _ = keep.gl.set(Gl::load());
}
