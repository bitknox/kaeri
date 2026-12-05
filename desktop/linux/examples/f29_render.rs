//! F29's render test: mpv drawn through the render API the way the app's `video.rs` draws it
//! (a `GtkGLArea`, the update callback on mpv's thread answered on the main loop, `render`
//! then `report_swap`), with nothing else of the app. mpv takes commands on an IPC socket, so
//! the same steps as plain mpv's can be replayed against it.
//!
//! `cargo run --example f29_render -- <media> <socket> [key=value...]`; `F29_NO_SWAP` leaves out
//! `report_swap`, `F29_RENDER_ALWAYS` draws on every update, not only when a frame is due.

use std::{
    cell::RefCell,
    ffi::{CString, c_char, c_void},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use gtk::{glib, prelude::*};
use kaeri_mpv_host::{GlRenderer, Mpv, NativeDisplay};

#[link(name = "EGL")]
unsafe extern "C" {
    fn eglGetProcAddress(name: *const c_char) -> *mut c_void;
}

const GL_FRAMEBUFFER_BINDING: u32 = 0x8CA6;
type GetIntegerv = unsafe extern "C" fn(u32, *mut i32);

fn gl_proc(name: &str) -> *mut c_void {
    let Ok(name) = CString::new(name) else { return std::ptr::null_mut() };
    // SAFETY: a valid C string; EGL is loaded with GTK.
    unsafe { eglGetProcAddress(name.as_ptr()) }
}

fn native_display(area: &gtk::GLArea) -> NativeDisplay {
    use gtk::glib::translate::ToGlibPtr;
    let display = area.display();
    if let Some(x11) = display.downcast_ref::<gdk_x11::X11Display>() {
        // SAFETY: a live GdkX11Display.
        let ptr = unsafe { gdk_x11_sys::gdk_x11_display_get_xdisplay(x11.to_glib_none().0) };
        return NativeDisplay::X11(ptr.cast());
    }
    NativeDisplay::None
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (media, socket) = (args[0].clone(), args[1].clone());
    let extra: Vec<(String, String)> = args[2..]
        .iter()
        .filter_map(|o| o.split_once('=').map(|(k, v)| (k.to_owned(), v.to_owned())))
        .collect();
    gtk::init().expect("GTK");
    // The app's own options (PlayerOptions::resolved with the session's --muted), then ours.
    let mut options: Vec<(String, String)> = [
        ("vo", "libmpv"),
        ("clipboard-backends", "vo"),
        ("idle", "yes"),
        ("keep-open", "no"),
        ("input-default-bindings", "no"),
        ("input-vo-keyboard", "no"),
        ("osc", "no"),
        ("osd-level", "0"),
        ("ytdl", "no"),
        ("audio-client-name", "kaeri"),
        ("hwdec", "auto-safe"),
        ("config", "no"),
        ("mute", "yes"),
        ("pause", "yes"),
    ]
    .iter()
    .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
    .collect();
    options.push(("input-ipc-server".into(), socket));
    options.extend(extra);
    let mpv =
        Mpv::new(options.iter().map(|(k, v)| (k.as_str(), v.as_str())), "warn").expect("mpv");

    let window = gtk::Window::new();
    window.set_default_size(960, 540);
    let area =
        gtk::GLArea::builder().hexpand(true).vexpand(true).has_depth_buffer(false).build();
    area.set_auto_render(false);
    let renderer: Rc<RefCell<Option<GlRenderer>>> = Rc::default();
    let (due_tx, due_rx) = async_channel::bounded::<()>(1);
    let pending = Arc::new(AtomicBool::new(false));
    area.connect_realize({
        let renderer = Rc::clone(&renderer);
        let pending = Arc::clone(&pending);
        let mpv = mpv.clone();
        let media = media.clone();
        move |area| {
            area.make_current();
            // SAFETY: the area's context is current on the main thread, as in the app.
            let made = unsafe {
                GlRenderer::new(&mpv, Box::new(gl_proc), native_display(area), false)
            };
            let mut r = made.expect("render context");
            let tx = due_tx.clone();
            let pending = Arc::clone(&pending);
            r.set_update_callback(move || {
                if !pending.swap(true, Ordering::AcqRel) {
                    let _ = tx.try_send(());
                }
            });
            *renderer.borrow_mut() = Some(r);
            let _ = mpv.command(&["loadfile", &media, "replace"]);
        }
    });
    area.connect_render({
        let renderer = Rc::clone(&renderer);
        move |area, _| {
            let guard = renderer.borrow();
            let Some(r) = guard.as_ref() else { return glib::Propagation::Proceed };
            let mut fbo = 0;
            let p = gl_proc("glGetIntegerv");
            if !p.is_null() {
                // SAFETY: the GL function of that name has this signature; GTK bound the FBO.
                let get = unsafe { std::mem::transmute::<*mut c_void, GetIntegerv>(p) };
                unsafe { get(GL_FRAMEBUFFER_BINDING, &mut fbo) };
            }
            let scale = area.scale_factor();
            let _ = r.render(fbo, area.width() * scale, area.height() * scale, true);
            if std::env::var_os("F29_NO_SWAP").is_none() {
                r.report_swap();
            }
            glib::Propagation::Stop
        }
    });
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
                if due || std::env::var_os("F29_RENDER_ALWAYS").is_some() {
                    area.queue_render();
                }
            }
        }
    });
    window.set_child(Some(&area));
    window.present();
    let main = glib::MainLoop::new(None, false);
    main.run();
}
