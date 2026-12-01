//! F38's stress check: mpv drawn through the render API the way the app's `video.rs` draws it,
//! the file loaded again and again from another thread (each load starts the video output
//! anew), and the main thread, the one that draws, touching mpv every 3 ms. `F38_MODE` says how:
//! `get` (`mpv_get_property`, as the speed button did), `set` (`mpv_set_property`, as the
//! subtitles' lift did), `command` (a `seek`, as the M key's mute did) or `preview` (a second
//! mpv drawn in a second area, sought on the main thread while it loads, as the seek preview
//! did), all before F38. After F38, through the fixed code itself: `after-set`, `after-get` and
//! `after-observed` make a real [`kaeri_mpv_host::Player`] and call its `set_later("sub-pos")`,
//! `get_answered("speed")` or `observed("speed")` on the main thread; `after-preview` sends the
//! second mpv's seeks through a worker as the app's seek preview does; `kept` only reads a value
//! another thread keeps. A watchdog says whether the main loop froze.
//!
//! `cargo run --example f38_stress -- <media> [loads]`; `F38_HWDEC=no` decodes on the CPU.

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
use kaeri_mpv_host::{GlRenderer, Mpv, NativeDisplay, Player, PlayerOptions};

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

/// An area mpv draws into, wired as the app's `video.rs` wires it.
fn attach(mpv: &Mpv) -> gtk::GLArea {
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
            r.report_swap();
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
                if renderer.borrow().as_ref().is_some_and(GlRenderer::frame_due) {
                    area.queue_render();
                }
            }
        }
    });
    area
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let media = args[0].clone();
    let loads: u32 = args.get(1).and_then(|n| n.parse().ok()).unwrap_or(40);
    let mode = std::env::var("F38_MODE").unwrap_or_default();
    // `F38_HWDEC=no` decodes on the CPU: WSL's GPU driver out of the way.
    let hwdec = std::env::var("F38_HWDEC").unwrap_or_else(|_| "auto-safe".into());
    // `F38_AO=pulse` as the session app gets it: mpv's PipeWire output on WSLg can hang closing
    // the audio at a stop (`pw_thread_loop_stop`), which stalls every load after it.
    let ao = std::env::var("F38_AO").unwrap_or_else(|_| "auto".into());
    gtk::init().expect("GTK");
    let options = [
        ("vo", "libmpv"),
        ("clipboard-backends", "vo"),
        ("idle", "yes"),
        ("keep-open", "no"),
        ("osc", "no"),
        ("ytdl", "no"),
        ("hwdec", hwdec.as_str()),
        ("config", "no"),
        ("mute", "yes"),
        ("ao", ao.as_str()),
    ];
    // After F38 the player is the host's own, as the app makes it.
    let player = mode.starts_with("after-").then(|| {
        let sink: kaeri_mpv_host::Sink = Arc::new(|_| {});
        let options = PlayerOptions {
            hwdec: hwdec.clone(),
            audio_output: Some(ao.clone()),
            extra: vec![("mute".into(), "yes".into())],
            ..PlayerOptions::default()
        };
        Rc::new(Player::new(&options, sink).expect("the host's player"))
    });
    let main = match &player {
        Some(player) => player.mpv().clone(),
        None => Mpv::new(options, "warn").expect("mpv"),
    };
    let page = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    page.append(&attach(&main));
    // The one the main thread touches, and the one the loads go to.
    let previewing = mode == "preview" || mode == "after-preview";
    let target = if previewing {
        let preview = Mpv::new(options, "warn").expect("a second mpv");
        let area = attach(&preview);
        area.set_size_request(320, 180);
        page.append(&area);
        let _ = main.command(&["loadfile", &media, "replace"]);
        preview
    } else {
        main.clone()
    };
    let window = gtk::Window::new();
    window.set_default_size(1280, 540);
    window.set_child(Some(&page));
    window.present();

    // The seek preview's worker, as the app's: its mpv's commands off the main thread.
    let worker = (mode == "after-preview").then(|| {
        let (tx, rx) = std::sync::mpsc::channel::<Vec<String>>();
        let mpv = target.clone();
        std::thread::spawn(move || {
            for args in rx {
                let _ = mpv.command(&args.iter().map(String::as_str).collect::<Vec<_>>());
            }
        });
        tx
    });
    // The value the main thread reads after F38: kept by another thread.
    let kept = Arc::new(std::sync::Mutex::new(1.0_f64));
    // The main loop's heartbeat, which the watchdog reads.
    let beat = Arc::new(std::sync::atomic::AtomicU64::new(0));
    glib::timeout_add_local(std::time::Duration::from_millis(3), {
        let target = target.clone();
        let kept = Arc::clone(&kept);
        let beat = Arc::clone(&beat);
        let mode = mode.clone();
        let player = player.clone();
        move || {
            match mode.as_str() {
                "get" => {
                    std::hint::black_box(target.get("speed"));
                }
                "set" => {
                    let _ = target.set("sub-pos", &serde_json::json!(100));
                }
                "command" => {
                    let _ = target.command(&["cycle", "mute"]);
                }
                "preview" => {
                    let _ = target.command(&["seek", "5", "absolute+keyframes"]);
                }
                "after-set" => {
                    if let Some(player) = &player {
                        player.set_later("sub-pos", serde_json::json!(100));
                    }
                }
                "after-get" => {
                    if let Some(player) = &player {
                        player.get_answered("speed", |v| {
                            std::hint::black_box(v);
                        });
                    }
                }
                "after-observed" => {
                    std::hint::black_box(player.as_ref().and_then(|p| p.observed("speed")));
                }
                "after-preview" => {
                    if let Some(worker) = &worker {
                        let seek = ["seek", "5", "absolute+keyframes"];
                        let _ = worker.send(seek.iter().map(|a| (*a).to_owned()).collect());
                    }
                }
                _ => {
                    std::hint::black_box(
                        *kept.lock().unwrap_or_else(std::sync::PoisonError::into_inner),
                    );
                }
            }
            beat.fetch_add(1, Ordering::Relaxed);
            glib::ControlFlow::Continue
        }
    });
    // The loads, and after F38 the reader off the main thread.
    let done = Arc::new(std::sync::atomic::AtomicU32::new(0));
    let safe = mode == "kept";
    std::thread::spawn({
        let target = target.clone();
        let kept = Arc::clone(&kept);
        let done = Arc::clone(&done);
        move || {
            std::thread::sleep(std::time::Duration::from_secs(1));
            let started = std::time::Instant::now();
            for _ in 1..=loads {
                // Stopped first, so each load starts the video output from nothing: a file
                // replacing one of the same size keeps the output, and nothing waits to draw.
                let _ = target.command(&["stop"]);
                std::thread::sleep(std::time::Duration::from_millis(100));
                let _ = target.command(&["loadfile", &media, "replace"]);
                let _ = target.command(&["set", "pause", "no"]);
                for _ in 0..80 {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                    if safe && let Some(v) = target.get("speed").and_then(|v| v.as_f64()) {
                        *kept.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = v;
                    }
                }
                let n = done.fetch_add(1, Ordering::Relaxed) + 1;
                if n.is_multiple_of(10) {
                    println!("{n} loads at {:?}", started.elapsed()); // i18n-skip
                }
            }
            println!("no freeze in {loads} loads"); // i18n-skip
            std::process::exit(0);
        }
    });
    // The watchdog: a main loop that hasn't beaten in 3 s is frozen (a blocked loader with it).
    std::thread::spawn(move || {
        let mut last = beat.load(Ordering::Relaxed);
        loop {
            std::thread::sleep(std::time::Duration::from_secs(3));
            let now = beat.load(Ordering::Relaxed);
            if now == last {
                let at = done.load(Ordering::Relaxed) + 1;
                println!("FROZE: the main loop stopped during load {at} of {loads}"); // i18n-skip
                std::process::exit(1);
            }
            last = now;
        }
    });
    glib::MainLoop::new(None, false).run();
}
