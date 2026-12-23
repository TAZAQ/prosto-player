use crate::tr;
use eframe::{
    egui, egui_glow,
    glow::{self, HasContext},
};
use mpv_engine::{Engine, GlRenderOptions};
use std::ffi::{CString, c_void};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;

fn gl_symbol(name: &str) -> *mut c_void {
    let name = CString::new(name).unwrap();
    #[cfg(target_os = "linux")]
    {
        #[link(name = "EGL")]
        unsafe extern "C" {
            fn eglGetProcAddress(name: *const std::ffi::c_char) -> *mut c_void;
        }
        unsafe { eglGetProcAddress(name.as_ptr()) }
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::{Graphics::OpenGL::wglGetProcAddress, System::LibraryLoader::*};
        // WGL leaves the OpenGL 1.1 entry points to opengl32.dll.
        unsafe {
            let name = name.as_ptr().cast();
            wglGetProcAddress(name)
                .or_else(|| GetProcAddress(GetModuleHandleA(c"opengl32.dll".as_ptr().cast()), name))
                .map_or(std::ptr::null_mut(), |f| f as *mut c_void)
        }
    }
}

pub fn attach(
    engine: &Engine,
    ctx: &egui::Context,
    paced: Arc<AtomicBool>,
) -> mpv_engine::Result<()> {
    // In egui 0.33 a zero delay requests two passes. One is enough for an mpv event.
    const REPAINT: Duration = Duration::from_millis(1);
    const PACED: Duration = Duration::from_millis(50);
    let redraw = ctx.clone();
    let wake = ctx.clone();
    engine.set_wakeup_callback(move || {
        // A paced screen has its next frame scheduled. The late request only matters if the
        // system drops that frame, as it may for a hidden window.
        let paced = paced.load(Ordering::Relaxed);
        wake.request_repaint_after(if paced { PACED } else { REPAINT });
    });
    // eframe keeps the single Glow context current at startup, paint and on_exit.
    unsafe {
        engine.attach_gl_render(
            Box::new(gl_symbol),
            GlRenderOptions::default().block_for_target_time(false),
            move || redraw.request_repaint_after(REPAINT),
        )
    }
}

pub fn paint(ui: &egui::Ui, engine: Arc<Engine>) {
    ui.painter().add(egui::PaintCallback {
        rect: ui.max_rect(),
        callback: Arc::new(egui_glow::CallbackFn::new(move |info, painter| {
            let gl = painter.gl();
            // libmpv expects default GL state. egui restores its own after the callback.
            unsafe {
                gl.disable(glow::SCISSOR_TEST);
                gl.disable(glow::BLEND);
                gl.use_program(None);
                gl.bind_vertex_array(None);
                gl.bind_buffer(glow::ARRAY_BUFFER, None);
                gl.bind_texture(glow::TEXTURE_2D, None);
            }
            let [w, h] = info.screen_size_px;
            engine.render_update();
            if let Err(e) = engine.render_gl(0, w as i32, h as i32, true) {
                eprintln!("OpenGL: {e}");
            }
        })),
    });
}

#[derive(Default, Debug, Clone, Copy, PartialEq)]
pub enum Aspect {
    #[default]
    Original,
    Crop,
    Stretch,
}

impl Aspect {
    pub fn label(self) -> &'static str {
        match self {
            Self::Original => tr("Fit to window", "Весь кадр"),
            Self::Crop => tr("21:9  ·  Crop", "21:9  ·  Обрезать края"),
            Self::Stretch => tr("21:9  ·  Stretch", "21:9  ·  Растянуть"),
        }
    }
}

pub fn crop(window: egui::Rect, source: f32) -> (egui::Rect, f64) {
    let fit = |aspect: f32| {
        let w = window.width().min(window.height() * aspect);
        egui::vec2(w, w / aspect)
    };
    // Both 2560×1080 and 3440×1440 panels are sold as 21:9.
    let frame = if (2.3..=2.4).contains(&window.aspect_ratio()) {
        window.size()
    } else {
        fit(21.0 / 9.0)
    };
    let scale = (frame / fit(source)).max_elem();
    (
        egui::Rect::from_center_size(window.center(), frame),
        scale.log2() as f64,
    )
}

#[test]
fn crop_preserves_proportions() {
    for (width, height, aspect, scale) in [
        (2100., 900., 16. / 9., 21. / 16.),
        (1600., 900., 16. / 9., 1.),
        (2100., 900., 3., 27. / 21.),
    ] {
        let (target, zoom) = crop(
            egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, height)),
            aspect,
        );
        assert!((target.aspect_ratio() - 21. / 9.).abs() < 0.001);
        assert!((zoom.exp2() - scale).abs() < 0.001);
    }
}

#[test]
fn fills_ultrawide_monitors() {
    for size in [egui::vec2(3440., 1440.), egui::vec2(2560., 1080.)] {
        let window = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        let (target, zoom) = crop(window, 16. / 9.);
        assert_eq!(window, target);
        assert!(zoom > 0.);
    }
}
