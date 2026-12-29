//! Window host: event loop, surface, clipboard, input method and the bridge
//! to screen readers. Draws only when something changes; an idle window uses
//! no CPU or GPU time.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::io::Write as _;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use winit::application::ApplicationHandler;
use winit::dpi::{LogicalPosition, LogicalSize, PhysicalSize};
use winit::event::{ElementState, Ime, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key as WKey, NamedKey, PhysicalKey};
use winit::platform::modifier_supplement::KeyEventExtModifierSupplement as _;
use winit::window::Theme as WinitTheme;
use winit::window::{CursorIcon, ResizeDirection, Window, WindowId};

use crate::color::Color;
use crate::context::{Context, Cursor, HostCommand, Waker};
use crate::geometry::{Rect, Vec2, vec2};
pub use crate::gpu::{FrameStats, Quality};
use crate::gpu::{Gpu, Renderer};
use crate::hands::Hands;
use crate::input::{Event, Key, Modifiers, Press};
use crate::start::{Graphics, Ready, ms};

/// Timings of recent frames, passed to [`App::update`].
///
/// `ui_ms`, `encode_ms`, `interval_ms` and `gpu.gpu_ms` are smoothed over
/// many frames, which suits a readout. To find a hitch, look at [`Self::last`]
/// and [`Self::peak`], or set the environment variable `RUST_GLASS_TRACE` to a
/// file name to have every frame written there.
#[derive(Clone, Copy, Debug, Default)]
pub struct FrameInfo {
    /// Time spent in UI code and building the draw list, in milliseconds.
    pub ui_ms: f32,
    /// Time spent sending the frame to the GPU, in milliseconds.
    pub encode_ms: f32,
    /// What the renderer did.
    pub gpu: FrameStats,
    /// Time between frames while animating, in milliseconds.
    pub interval_ms: f32,
    /// The last frame, not smoothed.
    pub last: FrameTimes,
    /// The slowest values of the frames in the last two seconds.
    pub peak: FrameTimes,
}

/// Timings of one frame, or the largest of several. See [`FrameInfo`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FrameTimes {
    /// Time in UI code and building the draw list, in milliseconds.
    pub ui_ms: f32,
    /// Time sending the frame to the GPU, in milliseconds.
    pub encode_ms: f32,
    /// GPU time in milliseconds, where the GPU can measure it. The GPU
    /// reports it a frame or two late.
    pub gpu_ms: Option<f32>,
    /// Time since the frame before, in milliseconds. 0 after an idle gap.
    pub interval_ms: f32,
}

impl FrameTimes {
    fn max(self, o: FrameTimes) -> FrameTimes {
        FrameTimes {
            ui_ms: self.ui_ms.max(o.ui_ms),
            encode_ms: self.encode_ms.max(o.encode_ms),
            gpu_ms: match (self.gpu_ms, o.gpu_ms) {
                (Some(a), Some(b)) => Some(a.max(b)),
                (a, b) => a.or(b),
            },
            interval_ms: self.interval_ms.max(o.interval_ms),
        }
    }
}

/// The largest timings of the last two seconds.
#[derive(Default)]
pub(crate) struct Peaks(VecDeque<(f64, FrameTimes)>);

impl Peaks {
    pub(crate) fn add(&mut self, time: f64, t: FrameTimes) -> FrameTimes {
        self.0.push_back((time, t));
        while self.0.front().is_some_and(|(at, _)| time - at > 2.0) {
            self.0.pop_front();
        }
        self.0.iter().fold(FrameTimes::default(), |m, (_, t)| m.max(*t))
    }
}

/// Your application. [`run`] calls it to draw each frame.
pub trait App {
    /// Called once, before the first frame. Load images here.
    fn setup(&mut self, _ctx: &mut Context) {}
    /// Called when the GPU was reset, for example by a driver update. The
    /// window goes on by itself, but images added with
    /// [`Context::add_image`] are gone: add them again and use the new ids.
    fn images_lost(&mut self, _ctx: &mut Context) {}
    /// Describes the whole interface for this frame. Runs only when something
    /// changed or an animation is running.
    fn update(&mut self, ctx: &mut Context, info: &FrameInfo);
    /// Called when a file is dropped on the window.
    fn file_dropped(&mut self, _ctx: &mut Context, _path: &std::path::Path) {}
    /// Called when the user closes the window. Return `false` to keep the
    /// app running, for example after hiding the window with
    /// [`Context::hide_window`] to keep it in the tray.
    fn close_requested(&mut self, _ctx: &mut Context) -> bool {
        true
    }
    /// Called once with the window, after it is created and before it is
    /// shown. It gives the platform handle for calls rust-glass does not make
    /// itself, through `winit::raw_window_handle::HasWindowHandle`.
    fn window_created(&mut self, _window: &winit::window::Window) {}
    /// Called after every [`Waker::wake`], also while the window is hidden or
    /// minimized and [`App::update`] does not run.
    fn woken(&mut self, _ctx: &mut Context) {}
    /// Whether a key that went down now is meant for this app. `false` for one
    /// the app itself presses for another program.
    fn takes_keys(&mut self) -> bool {
        true
    }
    /// Called when the window was minimized, whoever did it.
    fn minimized(&mut self, _ctx: &mut Context) {}
    /// Called when the window has another place or size, also while the user
    /// still drags it and there are no frames.
    fn moved(&mut self, _ctx: &mut Context) {}
}

/// An image for the window and the task bar, in RGBA order with 8 bits per
/// channel.
#[derive(Clone, Debug)]
pub struct WindowIcon {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// The pixels, row by row.
    pub rgba: Vec<u8>,
}

/// Settings of the window opened by [`run`].
#[derive(Clone, Debug)]
pub struct Options {
    /// Window title.
    pub title: String,
    /// Initial size in points. The window is made smaller if the screen is.
    pub size: (f32, f32),
    /// Smallest size in points. `None`, the default, takes it from the
    /// content: the smallest window that keeps every panel and region at
    /// the size its content needs, see [`Context::min_window_size`].
    pub min_size: Option<(f32, f32)>,
    /// Wait for the display refresh before showing a frame.
    pub vsync: bool,
    /// Prefer the integrated GPU on machines with two.
    pub low_power: bool,
    /// Show the window once the first frame is ready. With `false` the app
    /// starts hidden and shows it with [`Context::show_window`].
    pub visible: bool,
    /// Icon of the window and the task bar. Windows and X11 only.
    pub icon: Option<WindowIcon>,
    /// The title bar follows [`Theme::dark`](crate::Theme::dark): a dark
    /// title bar on a dark theme.
    pub title_bar_follows_theme: bool,
    /// Let the system draw a title bar and a frame. Without them the app draws
    /// its own title bar and moves the window with [`HostCommand::Drag`]; the
    /// edges of the window still resize it.
    pub decorations: bool,
    /// Show what is behind the window where nothing is painted, and through
    /// the glass on top of that. [`Context::window`] tells whether the system
    /// can do it. Blurring what is behind the window is up to the system.
    pub see_through: bool,
    /// Title bar background for the light and the dark theme. Windows 11
    /// only; elsewhere the system draws the title bar.
    pub title_bar_colors: Option<[Color; 2]>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            title: "rust-glass".into(),
            size: (1180.0, 780.0),
            min_size: None,
            vsync: true,
            low_power: true,
            visible: true,
            icon: None,
            title_bar_follows_theme: true,
            decorations: true,
            see_through: false,
            title_bar_colors: None,
        }
    }
}

fn system_cursor(c: Cursor) -> CursorIcon {
    match c {
        Cursor::Default | Cursor::Grab => CursorIcon::Default,
        Cursor::Pointer => CursorIcon::Pointer,
        Cursor::Text => CursorIcon::Text,
        Cursor::ResizeHorizontal => CursorIcon::EwResize,
        Cursor::NotAllowed => CursorIcon::NotAllowed,
    }
}

/// Events sent to the event loop from other threads.
#[derive(Debug)]
pub(crate) enum HostEvent {
    Access(accesskit_winit::Event),
    Wake,
}

impl From<accesskit_winit::Event> for HostEvent {
    fn from(e: accesskit_winit::Event) -> Self {
        HostEvent::Access(e)
    }
}

/// Writes frames to the file named by `RUST_GLASS_TRACE`.
struct Trace {
    out: std::io::BufWriter<std::fs::File>,
    /// First input since the last frame, and what it was.
    input: Option<(Instant, &'static str)>,
}

impl Trace {
    fn open() -> Option<Self> {
        let path = std::env::var_os("RUST_GLASS_TRACE")?;
        match std::fs::File::create(&path) {
            Ok(f) => Some(Trace { out: std::io::BufWriter::new(f), input: None }),
            Err(e) => {
                log::warn!("cannot write the trace to {}: {e}", path.to_string_lossy());
                None
            }
        }
    }
}

/// Runs one frame of UI code, again when sizes were guessed.
pub(crate) fn run_ui(
    ctx: &mut Context,
    app: &mut dyn App,
    info: &FrameInfo,
    size: crate::geometry::Vec2,
    ppp: f32,
    time: f64,
    events: &[Event],
) {
    ctx.begin_frame(size, ppp, time, events);
    app.update(ctx, info);
    ctx.end_frame();
    let mut tries = 0;
    while ctx.wants_relayout() && tries < 3 {
        tries += 1;
        ctx.begin_frame(size, ppp, time, &[]);
        app.update(ctx, info);
        ctx.end_frame();
    }
    if ctx.wants_relayout() {
        ctx.request_repaint();
    }
}

struct Live {
    window: Arc<Window>,
    /// `None` only while a lost device is replaced.
    canvas: Option<Canvas>,
    /// How often in a row a new device could not be made.
    failed: u32,
    cursor: Cursor,
    /// Made when the theme wants them, for this scale.
    hands: Option<Hands>,
    /// The closed one is shown.
    holds: bool,
    access: accesskit_winit::Adapter,
    /// The pointer is over this edge of a window without a frame.
    edge: Option<ResizeDirection>,
    /// Caret rectangle given to the input method, `None` while no field has focus.
    ime: Option<Rect>,
    /// The touch that moves the pointer. Other fingers do nothing.
    finger: Option<u64>,
}

/// What is drawn with: gone as a whole when the graphics device is lost.
struct Canvas {
    gpu: Gpu,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    renderer: Renderer,
}

impl Canvas {
    /// What it takes to draw into `window`, with the prepared GPU if that fits.
    fn new(
        ready: Result<Ready, String>,
        window: &Arc<Window>,
        o: &Options,
        times: &mut String,
    ) -> Result<Self, String> {
        let (gpu, renderer, surface, alpha_mode) = Self::setup(ready, window, o, times)?;
        let see_through = alpha_mode != wgpu::CompositeAlphaMode::Opaque;
        let caps = surface.get_capabilities(&gpu.adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| matches!(f, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm))
            .or(caps.formats.first().copied())
            .ok_or("the surface is not supported by the adapter")?;
        let size = window.inner_size();
        let mut config = surface
            .get_default_config(&gpu.adapter, size.width.max(1), size.height.max(1))
            .ok_or("the surface is not supported by the adapter")?;
        config.format = format;
        config.alpha_mode = if see_through { alpha_mode } else { wgpu::CompositeAlphaMode::Auto };
        config.present_mode =
            if o.vsync { wgpu::PresentMode::AutoVsync } else { wgpu::PresentMode::AutoNoVsync };
        config.desired_maximum_frame_latency = 1;
        surface.configure(&gpu.device, &config);
        let renderer = renderer
            .filter(|_| format == wgpu::TextureFormat::Bgra8Unorm)
            .unwrap_or_else(|| Renderer::new(&gpu, format, see_through));
        log::info!("rendering on {}, see-through: {see_through}", gpu.describe());
        Ok(Self { gpu, surface, config, renderer })
    }

    /// The window shows what is behind it.
    fn see_through(&self) -> bool {
        self.config.alpha_mode != wgpu::CompositeAlphaMode::Auto
    }

    /// The prepared GPU with a surface for `window`, and how the system blends
    /// it. Another GPU if that one cannot, and an opaque window if none can.
    fn setup(
        ready: Result<Ready, String>,
        window: &Arc<Window>,
        o: &Options,
        times: &mut String,
    ) -> Result<(Gpu, Option<Renderer>, wgpu::Surface<'static>, wgpu::CompositeAlphaMode), String> {
        let prepared = ready.and_then(|r| {
            let _ = write!(times, ", {}", r.times);
            let surface = Self::surface_on(&r.gpu, window)?;
            let mode = Self::alpha_mode(&r.gpu, &surface, o.see_through)?;
            Ok((r.gpu, Some(r.renderer), surface, mode))
        });
        prepared.or_else(|e| {
            log::warn!("the prepared graphics do not fit the window: {e}");
            let fresh = |see_through| {
                let instance = Gpu::instance(see_through);
                let surface = instance.create_surface(window.clone()).map_err(|e| e.to_string())?;
                let gpu = Gpu::new(instance, Some(&surface), o.low_power)?;
                let mode = Self::alpha_mode(&gpu, &surface, see_through)?;
                Ok((gpu, None, surface, mode))
            };
            if !o.see_through {
                return fresh(false);
            }
            fresh(true).or_else(|e: String| {
                log::warn!("the window cannot show what is behind it: {e}");
                fresh(false)
            })
        })
    }

    fn surface_on(gpu: &Gpu, window: &Arc<Window>) -> Result<wgpu::Surface<'static>, String> {
        let surface = gpu.instance.create_surface(window.clone()).map_err(|e| e.to_string())?;
        if !gpu.adapter.is_surface_supported(&surface) {
            return Err(format!("{} cannot draw into the window", gpu.describe()));
        }
        Ok(surface)
    }

    /// How the system blends the window with what is behind it.
    fn alpha_mode(
        gpu: &Gpu,
        surface: &wgpu::Surface<'_>,
        see_through: bool,
    ) -> Result<wgpu::CompositeAlphaMode, String> {
        use wgpu::CompositeAlphaMode as A;
        if !see_through {
            return Ok(A::Opaque);
        }
        if !gpu.can_see_through() {
            return Err(format!("{} cannot blend glass with alpha", gpu.describe()));
        }
        let modes = surface.get_capabilities(&gpu.adapter).alpha_modes;
        // X11 compositors read an inherited alpha as premultiplied.
        let mode = [A::PreMultiplied, A::Inherit].into_iter().find(|m| modes.contains(m));
        mode.ok_or_else(|| format!("{} offers no transparent surface", gpu.describe()))
    }
}

struct Host<A: App> {
    app: A,
    ctx: Context,
    /// Until the window is made.
    gpu: Option<JoinHandle<Result<Ready, String>>>,
    /// Where the time until the first frame goes, for the log.
    times: String,
    options: Options,
    live: Option<Live>,
    proxy: EventLoopProxy<HostEvent>,
    events: Vec<Event>,
    start: Instant,
    last: Instant,
    info: FrameInfo,
    clipboard: Option<arboard::Clipboard>,
    redraw: bool,
    was_animating: bool,
    error: Option<String>,
    /// When the app asked for a frame with `request_repaint_after`.
    wake_at: Option<Instant>,
    peaks: Peaks,
    trace: Option<Trace>,
    window_dark: Option<bool>,
    /// The system did not take our mouse pointers.
    no_hands: bool,
    /// The window moved since its place was noted, to here.
    moved: Option<(i32, i32)>,
    /// The minimum size last given to the window, from the content.
    min_applied: Option<Vec2>,
}

/// Opens a window and runs `app` until the window closes.
///
/// # Errors
///
/// Returns an error when the window or the GPU cannot be set up.
pub fn run(options: Options, app: impl App + 'static) -> Result<(), String> {
    run_with(Graphics::prepare(&options, None), options, app)
}

/// Like [`run`], with graphics that are being prepared since before `app` was
/// made. They are for the same options.
///
/// # Errors
///
/// Returns an error when the window or the GPU cannot be set up.
pub fn run_with(graphics: Graphics, options: Options, app: impl App + 'static) -> Result<(), String> {
    let (el, mut host) = first_window(graphics, options, app)?;
    el.run_app(&mut host).map_err(|e| e.to_string())?;
    host.error.map_or(Ok(()), Err)
}

/// Like [`run_with`], with a second window that has an app and options of its
/// own and is drawn with the same graphics device. It is made once the first
/// one is there, starts hidden, and showing it is up to its app: neither of
/// the two knows of the other. [`Waker::wake`] of one wakes both. All ends
/// when the first one closes; without a second window it goes on.
///
/// # Errors
///
/// Returns an error when the first window or the GPU cannot be set up.
pub fn run_beside(
    graphics: Graphics,
    first: (Options, impl App + 'static),
    second: (Options, impl App + 'static),
) -> Result<(), String> {
    let (el, first) = first_window(graphics, first.0, first.1)?;
    let ctx = Context::with_text(crate::text::TextEngine::new());
    let options = Options { visible: false, ..second.0 };
    let second = Host::new(second.1, ctx, options, el.create_proxy(), first.start);
    let mut pair = Pair { first, second };
    el.run_app(&mut pair).map_err(|e| e.to_string())?;
    pair.first.error.map_or(Ok(()), Err)
}

fn first_window<A: App>(
    graphics: Graphics,
    options: Options,
    app: A,
) -> Result<(EventLoop<HostEvent>, Host<A>), String> {
    let start = graphics.start;
    let app_ms = ms(start);
    let el = EventLoop::<HostEvent>::with_user_event().build().map_err(|e| e.to_string())?;
    let (gpu, fonts) = graphics.split();
    let (text, fonts_ms) = fonts();
    let mut host = Host::new(app, Context::with_text(text), options, el.create_proxy(), start);
    host.gpu = Some(gpu);
    host.times = format!("app {app_ms:.0}, fonts {fonts_ms:.0}");
    host.trace = Trace::open();
    Ok((el, host))
}

/// Two windows of one event loop.
struct Pair<A: App, B: App> {
    first: Host<A>,
    second: Host<B>,
}

impl<A: App, B: App> Pair<A, B> {
    /// Makes the second window when its pipelines are ready, which takes a
    /// moment on a thread of its own.
    fn make_second(&mut self, el: &ActiveEventLoop) {
        if self.second.live.is_some() || self.second.error.is_some() {
            return;
        }
        if self.second.gpu.is_none() {
            let Some(g) = self.first.live.as_ref().and_then(|l| l.canvas.as_ref()) else { return };
            let (gpu, see_through) = (g.gpu.clone(), g.see_through());
            let proxy = self.first.proxy.clone();
            self.second.gpu = Some(std::thread::spawn(move || {
                let renderer = Renderer::new(&gpu, wgpu::TextureFormat::Bgra8Unorm, see_through);
                let _ = proxy.send_event(HostEvent::Wake);
                Ok(Ready { gpu, renderer, times: "shared".into() })
            }));
        } else if self.second.gpu.as_ref().is_some_and(JoinHandle::is_finished) {
            self.second.begin(el);
            if let Some(e) = &self.second.error {
                log::error!("no second window: {e}");
            }
        }
    }
}

impl<A: App, B: App> ApplicationHandler<HostEvent> for Pair<A, B> {
    fn user_event(&mut self, el: &ActiveEventLoop, ev: HostEvent) {
        match &ev {
            HostEvent::Wake => {
                self.make_second(el);
                self.first.take(HostEvent::Wake);
                self.second.take(HostEvent::Wake);
            }
            HostEvent::Access(e) if self.second.owns(e.window_id) => self.second.take(ev),
            HostEvent::Access(_) => self.first.take(ev),
        }
        // Before the frames that wait: it may be to hide the window.
        self.first.run_commands(el);
        self.second.run_commands(el);
    }

    fn resumed(&mut self, el: &ActiveEventLoop) {
        self.first.resumed(el);
        self.make_second(el);
    }

    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, ev: WindowEvent) {
        if self.second.owns(id) {
            self.second.window_event(el, id, ev);
        } else {
            self.first.window_event(el, id, ev);
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        self.first.run_commands(el);
        self.second.run_commands(el);
        if self.first.error.is_some() {
            el.exit();
            return;
        }
        // Whoever wants to be woken first.
        let until = [self.first.idle(), self.second.idle()].into_iter().flatten().min();
        el.set_control_flow(until.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }
}

impl<A: App> Host<A> {
    fn new(app: A, ctx: Context, options: Options, proxy: EventLoopProxy<HostEvent>, start: Instant) -> Self {
        Self {
            app,
            ctx,
            gpu: None,
            times: String::new(),
            options,
            live: None,
            proxy,
            events: Vec::new(),
            start,
            last: Instant::now(),
            info: FrameInfo::default(),
            clipboard: None,
            redraw: true,
            was_animating: false,
            error: None,
            wake_at: None,
            peaks: Peaks::default(),
            trace: None,
            window_dark: None, no_hands: false,
            moved: None,
            min_applied: None,
        }
    }

    fn owns(&self, id: WindowId) -> bool {
        self.live.as_ref().is_some_and(|l| l.window.id() == id)
    }

    fn create(&mut self, el: &ActiveEventLoop) -> Result<Live, String> {
        let o = &self.options;
        let attrs = Window::default_attributes()
            .with_title(&o.title)
            .with_inner_size(LogicalSize::new(o.size.0, o.size.1))
            .with_decorations(o.decorations)
            .with_transparent(o.see_through)
            .with_blur(o.see_through)
            // Shown after the first frame, so there is no flash.
            .with_visible(false);
        #[cfg(target_os = "windows")]
        let attrs = {
            use winit::platform::windows::{CornerPreference, WindowAttributesExtWindows};
            let attrs = attrs.with_no_redirection_bitmap(o.see_through).with_undecorated_shadow(false);
            if o.decorations { attrs } else { attrs.with_corner_preference(CornerPreference::Round) }
        };
        let attrs = match o.min_size {
            Some((w, h)) => attrs.with_min_inner_size(LogicalSize::new(w, h)),
            None => attrs,
        };
        let attrs = match &o.icon {
            Some(i) => match winit::window::Icon::from_rgba(i.rgba.clone(), i.width, i.height) {
                Ok(icon) => attrs.with_window_icon(Some(icon)),
                Err(e) => {
                    log::warn!("window icon: {e}");
                    attrs
                }
            },
            None => attrs,
        };
        let t = Instant::now();
        let window = Arc::new(el.create_window(attrs).map_err(|e| e.to_string())?);
        let proxy = self.proxy.clone();
        self.ctx.set_waker(Waker(Arc::new(move || {
            let _ = proxy.send_event(HostEvent::Wake);
        })));
        // Must exist before the window is shown.
        let access = accesskit_winit::Adapter::with_event_loop_proxy(el, &window, self.proxy.clone());
        fit_on_screen(&window);
        let _ = write!(self.times, ", window {:.0}", ms(t));
        let t = Instant::now();
        let ready = self.gpu.take().map_or_else(|| Err("no graphics".into()), Graphics::ready);
        let _ = write!(self.times, ", waited for the GPU {:.0}", ms(t));
        let t = Instant::now();
        let canvas = Canvas::new(ready, &window, o, &mut self.times)?;
        let _ = write!(self.times, ", surface {:.0}", ms(t));
        self.ctx.window.see_through = canvas.see_through();
        self.ctx.window.system_dark = window.theme() != Some(WinitTheme::Light);
        self.ctx.window.place.at = window.outer_position().ok().map(|p| (p.x, p.y));
        // The first frame sets it.
        let (canvas, cursor) = (Some(canvas), Cursor::NotAllowed);
        Ok(Live { window, canvas, failed: 0, cursor, hands: None, holds: false, edge: None, access, ime: None, finger: None })
    }

    /// Replaces a lost graphics device and everything made with it. A driver
    /// that restarts may take a while, so it tries again for some seconds
    /// before it gives up. Returns `false` while there is nothing to draw
    /// with.
    fn restore_graphics(&mut self) -> bool {
        let Some(live) = &mut self.live else { return false };
        if live.canvas.as_ref().is_some_and(|g| !g.gpu.lost()) {
            return true;
        }
        // The old surface has to go before the window can have a new one.
        live.canvas = None;
        match Canvas::new(Err("it was lost".into()), &live.window, &self.options, &mut self.times) {
            Ok(c) => {
                self.ctx.window.see_through = c.see_through();
                live.canvas = Some(c);
                live.failed = 0;
                self.ctx.graphics_lost();
                self.app.images_lost(&mut self.ctx);
                true
            }
            Err(e) if live.failed < 20 => {
                log::warn!("no new graphics device yet: {e}");
                live.failed += 1;
                self.wake_at = Some(Instant::now() + Duration::from_millis(500));
                false
            }
            Err(e) => {
                self.error = Some(e);
                false
            }
        }
    }

    /// The edge of a window without a frame at `p`, in pixels.
    fn edge_at(&self, p: winit::dpi::PhysicalPosition<f64>) -> Option<ResizeDirection> {
        use ResizeDirection as D;
        let w = &self.live.as_ref()?.window;
        if self.options.decorations || w.is_maximized() || w.fullscreen().is_some() || !w.is_resizable() {
            return None;
        }
        let (size, s) = (w.inner_size(), w.scale_factor());
        let near = |v: f64, end: u32, d: f64| {
            if v < d * s { -1 } else if v >= f64::from(end) - d * s { 1 } else { 0 }
        };
        const EDGE: f64 = 5.0;
        const CORNER: f64 = 12.0;
        if near(p.x, size.width, EDGE) == 0 && near(p.y, size.height, EDGE) == 0 {
            return None;
        }
        Some(match (near(p.x, size.width, CORNER), near(p.y, size.height, CORNER)) {
            (-1, -1) => D::NorthWest,
            (1, -1) => D::NorthEast,
            (-1, 1) => D::SouthWest,
            (1, 1) => D::SouthEast,
            (-1, _) => D::West,
            (1, _) => D::East,
            (_, -1) => D::North,
            _ => D::South,
        })
    }

    /// Only an icon in the task bar. On Windows it keeps a small size then,
    /// and a place outside of every screen.
    fn is_minimized(&self) -> bool {
        self.live.as_ref().is_some_and(|l| l.window.is_minimized() == Some(true))
    }

    /// The user closes the window; the app may want to go on without it.
    fn asks_to_close(&mut self) -> bool {
        if let Some(l) = self.live.as_ref().filter(|_| !self.is_minimized()) {
            self.ctx.window.place.note(self.moved.take(), l.window.inner_size(), l.window.is_maximized());
        }
        self.app.close_requested(&mut self.ctx)
    }

    fn frame(&mut self) {
        let Some(live) = &self.live else { return };
        let PhysicalSize { width, height } = live.window.inner_size();
        if width == 0 || height == 0 || self.is_minimized() || !self.restore_graphics() {
            return;
        }
        let Some(live) = &mut self.live else { return };
        let Some(g) = &mut live.canvas else { return };
        if (width, height) != (g.config.width, g.config.height) {
            g.config.width = width;
            g.config.height = height;
            g.surface.configure(&g.gpu.device, &g.config);
        }
        let now = Instant::now();
        let mut interval = 0.0;
        if self.was_animating {
            interval = (now - self.last).as_secs_f32() * 1000.0;
            self.info.interval_ms = if self.info.interval_ms == 0.0 {
                interval
            } else {
                self.info.interval_ms * 0.9 + interval * 0.1
            };
        }
        self.last = now;
        self.wake_at = None;

        let stats = g.renderer.poll_stats();
        self.ctx.apply_stats(stats);
        if g.gpu.lost() {
            self.redraw = true;
            return;
        }
        let ppp = live.window.scale_factor() as f32;
        let size = vec2(width as f32, height as f32) / ppp;
        self.ctx.window.maximized = live.window.is_maximized();
        self.ctx.window.focused = live.window.has_focus();
        let maximized = self.ctx.window.maximized;
        self.ctx.window.place.note(self.moved.take(), PhysicalSize { width, height }, maximized);
        let events = std::mem::take(&mut self.events);
        let time = (now - self.start).as_secs_f64();
        run_ui(&mut self.ctx, &mut self.app, &self.info, size, ppp, time, &events);
        if self.options.min_size.is_none()
            && let Some(min) = self.ctx.min_window_size()
            && self.min_applied.is_none_or(|old| (old - min).length() > 0.5)
        {
            // Never larger than the screen, so the window still fits.
            let screen = live.window.current_monitor().map(|m| m.size().to_logical::<f32>(m.scale_factor()));
            let min = match screen {
                Some(s) => vec2(min.x.min(s.width * 0.9), min.y.min(s.height * 0.9)),
                None => min,
            };
            live.window.set_min_inner_size(Some(LogicalSize::new(min.x, min.y)));
            if size.x < min.x - 0.5 || size.y < min.y - 0.5 {
                let _ =
                    live.window.request_inner_size(LogicalSize::new(size.x.max(min.x), size.y.max(min.y)));
            }
            self.min_applied = Some(min);
        }
        if self.ctx.accessibility() {
            let (ctx, title) = (&self.ctx, &self.options.title);
            live.access.update_if_active(|| ctx.access_update(title));
        }
        if live.ime != self.ctx.ime_area {
            match self.ctx.ime_area {
                Some(r) => {
                    if live.ime.is_none() {
                        live.window.set_ime_allowed(true);
                    }
                    live.window.set_ime_cursor_area(
                        LogicalPosition::new(r.min.x, r.min.y),
                        LogicalSize::new(r.width().max(1.0), r.height().max(1.0)),
                    );
                }
                None => live.window.set_ime_allowed(false),
            }
            live.ime = self.ctx.ime_area;
        }
        let ui_done = Instant::now();
        let smooth = |old: f32, new: f32| if old == 0.0 { new } else { old * 0.9 + new * 0.1 };
        let ui_ms = (ui_done - now).as_secs_f32() * 1000.0;
        self.info.ui_ms = smooth(self.info.ui_ms, ui_ms);

        for u in self.ctx.uploads.drain(..) {
            g.renderer.add_image(u.id, &u.image);
        }
        for id in self.ctx.removed_images.drain(..) {
            g.renderer.remove_image(id);
        }
        g.renderer.upload_atlas(&mut self.ctx.text);

        use wgpu::CurrentSurfaceTexture as C;
        let frame = match g.surface.get_current_texture() {
            C::Success(t) => t,
            C::Suboptimal(t) => {
                // Use it now, reconfigure on the next frame.
                g.config.width = 0;
                t
            }
            lost @ (C::Outdated | C::Lost) => {
                if matches!(lost, C::Lost) && !g.gpu.lost() {
                    match g.gpu.instance.create_surface(live.window.clone()) {
                        Ok(surface) => g.surface = surface,
                        Err(e) => self.error = Some(e.to_string()),
                    }
                }
                g.surface.configure(&g.gpu.device, &g.config);
                self.redraw = true;
                return;
            }
            // The window is covered, or the display takes no frames right
            // now. Look again soon instead of spinning.
            _ => {
                self.wake_at = Some(now + Duration::from_millis(100));
                return;
            }
        };
        let enc = Instant::now();
        let view = frame.texture.create_view(&Default::default());
        g.renderer.render(&self.ctx.paint.data, &view, width, height);
        live.window.pre_present_notify();
        g.gpu.queue.present(frame);
        let encode_ms = enc.elapsed().as_secs_f32() * 1000.0;
        self.info.encode_ms = smooth(self.info.encode_ms, encode_ms);
        self.info.gpu = g.renderer.frame_stats;
        let last = FrameTimes { ui_ms, encode_ms, gpu_ms: self.info.gpu.gpu_ms_last, interval_ms: interval };
        self.info.last = last;
        self.info.peak = self.peaks.add(time, last);
        if let Some(t) = &mut self.trace {
            let g = &self.info.gpu;
            let gpu = g.gpu_ms_last.map_or("-".into(), |ms| format!("{ms:.2}"));
            let _ = write!(
                t.out,
                "t={time:.3} frame ui {ui_ms:.2} encode {encode_ms:.2} gpu {gpu} interval {interval:.1} ms, \
                 {} passes, {} kpx redrawn, {} kpx captured, quality {:?}",
                g.passes,
                g.redrawn_px / 1000,
                g.captured_px / 1000,
                g.quality,
            );
            if let Some((at, what)) = t.input.take() {
                let _ = write!(t.out, ", {what} to present {:.1} ms", at.elapsed().as_secs_f32() * 1000.0);
            }
            let _ = writeln!(t.out);
            let _ = t.out.flush();
        }

        let holds = self.ctx.cursor == Cursor::Grab && self.ctx.input.down;
        if (live.cursor, live.holds) != (self.ctx.cursor, holds) && live.edge.is_none() {
            (live.cursor, live.holds) = (self.ctx.cursor, holds);
            let hand = live.hands.as_ref().and_then(|h| match live.cursor {
                Cursor::Default => Some(&h.arrow),
                Cursor::Pointer => Some(&h.point),
                Cursor::Grab => Some(if holds { &h.closed } else { &h.open }),
                _ => None,
            });
            match hand {
                Some(h) => live.window.set_cursor(h.clone()),
                None => live.window.set_cursor(system_cursor(live.cursor)),
            }
        }
        self.was_animating = self.ctx.wants_repaint();
        self.redraw |= self.was_animating;
        self.wake_at =
            self.ctx.repaint_deadline().map(|at| self.start + Duration::from_secs_f64(at.max(0.0)));
        self.sync_window_theme();
    }

    /// A dark title bar on a dark theme, and the title bar colors of the
    /// options.
    fn sync_window_theme(&mut self) {
        let Some(live) = &self.live else { return };
        let dark = self.ctx.theme.dark;
        if !self.options.title_bar_follows_theme || self.window_dark == Some(dark) {
            return;
        }
        self.window_dark = Some(dark);
        live.window.set_theme(Some(if dark { WinitTheme::Dark } else { WinitTheme::Light }));
        #[cfg(target_os = "windows")]
        if let Some(colors) = self.options.title_bar_colors {
            use winit::platform::windows::{Color as WinColor, WindowExtWindows};
            let c = colors[dark as usize].to_array();
            let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            let background = WinColor::from_rgb(byte(c[0]), byte(c[1]), byte(c[2]));
            live.window.set_title_background_color(Some(background));
            let text = if dark { WinColor::from_rgb(255, 255, 255) } else { WinColor::from_rgb(0, 0, 0) };
            live.window.set_title_text_color(text);
        }
    }

    /// Hands for the scale of the window, or none any more.
    fn update_hands(&mut self, el: &ActiveEventLoop) {
        let Some(live) = &mut self.live else { return };
        let wanted = self.ctx.theme.hands.then(|| live.window.scale_factor());
        if live.hands.as_ref().map(|h| h.scale) == wanted || wanted.is_some() && self.no_hands {
            return;
        }
        live.hands = wanted.and_then(|scale| Hands::new(el, scale));
        self.no_hands = wanted.is_some() && live.hands.is_none();
        // The next frame shows the right one.
        live.cursor = Cursor::NotAllowed;
        self.redraw = true;
    }

    fn run_commands(&mut self, el: &ActiveEventLoop) {
        self.update_hands(el);
        for c in std::mem::take(&mut self.ctx.host_commands) {
            match c {
                HostCommand::Copy(s) => {
                    if self.clipboard.is_none() {
                        self.clipboard = arboard::Clipboard::new().ok();
                    }
                    if let Some(cb) = &mut self.clipboard {
                        let _ = cb.set_text(s);
                    }
                }
                HostCommand::OpenUrl(u) => open_url(&u),
                HostCommand::Close => el.exit(),
                HostCommand::RequestClose => {
                    if self.asks_to_close() {
                        el.exit();
                    }
                }
                HostCommand::Drag => {
                    if let Some(l) = &self.live
                        && l.window.drag_window().is_ok()
                    {
                        // The system has the pointer now, and not every
                        // system tells when the button is released.
                        self.events.push(Event::PointerUp);
                    }
                }
                HostCommand::Minimize => {
                    if let Some(l) = &self.live {
                        l.window.set_minimized(true);
                    }
                }
                HostCommand::ToggleMaximize => {
                    if let Some(l) = &self.live {
                        l.window.set_maximized(!l.window.is_maximized());
                        self.redraw = true;
                    }
                }
                HostCommand::WindowMenu(p) => {
                    if let Some(l) = &self.live {
                        l.window.show_window_menu(LogicalPosition::new(p.x, p.y));
                    }
                }
                HostCommand::Hide => {
                    if let Some(l) = &self.live {
                        l.window.set_visible(false);
                    }
                }
                HostCommand::Show => {
                    if let Some(l) = &self.live {
                        appear(&l.window);
                        l.window.set_minimized(false);
                        l.window.focus_window();
                        self.redraw = true;
                    }
                }
            }
        }
    }

    fn key(&mut self, k: &WKey) -> Option<Key> {
        Some(match k {
            WKey::Named(n) => match n {
                NamedKey::Enter => Key::Enter,
                NamedKey::Escape => Key::Escape,
                NamedKey::Tab => Key::Tab,
                NamedKey::Space => Key::Space,
                NamedKey::Backspace => Key::Backspace,
                NamedKey::Delete => Key::Delete,
                NamedKey::ArrowLeft => Key::Left,
                NamedKey::ArrowRight => Key::Right,
                NamedKey::ArrowUp => Key::Up,
                NamedKey::ArrowDown => Key::Down,
                NamedKey::Home => Key::Home,
                NamedKey::End => Key::End,
                NamedKey::PageUp => Key::PageUp,
                NamedKey::PageDown => Key::PageDown,
                n => {
                    const F: [NamedKey; 12] = [
                        NamedKey::F1, NamedKey::F2, NamedKey::F3, NamedKey::F4, NamedKey::F5, NamedKey::F6,
                        NamedKey::F7, NamedKey::F8, NamedKey::F9, NamedKey::F10, NamedKey::F11, NamedKey::F12,
                    ];
                    Key::Function(F.iter().position(|f| f == n)? as u8 + 1)
                }
            },
            WKey::Character(s) => Key::Char(s.chars().next()?.to_ascii_lowercase()),
            _ => return None,
        })
    }
}

impl<A: App> Host<A> {
    fn take(&mut self, ev: HostEvent) {
        use accesskit_winit::WindowEvent as W;
        let ev = match ev {
            HostEvent::Access(ev) => ev,
            HostEvent::Wake => {
                self.app.woken(&mut self.ctx);
                self.redraw = true;
                return;
            }
        };
        match ev.window_event {
            W::InitialTreeRequested => self.ctx.set_accessibility(true),
            W::ActionRequested(req) => {
                if let Some((id, a)) = crate::accessibility::from_accesskit(&req) {
                    self.events.push(Event::Access(id, a));
                }
            }
            W::AccessibilityDeactivated => self.ctx.set_accessibility(false),
        }
        self.redraw = true;
    }

    /// Makes the window and draws its first frame.
    fn begin(&mut self, el: &ActiveEventLoop) {
        match self.create(el) {
            Ok(l) => {
                let t = Instant::now();
                self.app.window_created(&l.window);
                self.live = Some(l);
                self.app.setup(&mut self.ctx);
                let setup = ms(t);
                self.frame();
                if let Some(l) = &self.live
                    && self.options.visible
                {
                    appear(&l.window);
                }
                let FrameTimes { ui_ms, encode_ms, .. } = self.info.last;
                let (all, times) = (ms(self.start), std::mem::take(&mut self.times));
                log::info!(
                    "first frame after {all:.0} ms: {times}, setup {setup:.0}, ui {ui_ms:.0}, draw {encode_ms:.0}"
                );
                self.redraw = true;
                self.run_commands(el);
            }
            Err(e) => self.error = Some(e),
        }
    }

    /// Asks for the next frame, if there is something to draw, and says when
    /// to look again.
    fn idle(&mut self) -> Option<Instant> {
        let live = self.live.as_mut()?;
        let now = Instant::now();
        if self.wake_at.is_some_and(|at| at <= now) {
            self.wake_at = None;
            self.redraw = true;
        }
        if self.redraw {
            live.window.request_redraw();
            return None;
        }
        // Nothing to draw, but measurements may still be on their way.
        let mut until = self.wake_at;
        if let Some(g) = &mut live.canvas
            && g.renderer.stats_pending()
        {
            let stats = g.renderer.poll_stats();
            if self.ctx.apply_stats(stats) {
                live.window.request_redraw();
            }
            let soon = now + Duration::from_millis(8);
            until = Some(until.map_or(soon, |at| at.min(soon)));
        }
        until
    }
}

impl<A: App> ApplicationHandler<HostEvent> for Host<A> {
    fn user_event(&mut self, el: &ActiveEventLoop, ev: HostEvent) {
        self.take(ev);
        self.run_commands(el);
    }

    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.live.is_none() {
            self.begin(el);
        }
        if self.error.is_some() {
            el.exit();
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, ev: WindowEvent) {
        if let Some(l) = &mut self.live {
            l.access.process_event(&l.window, &ev);
        }
        let ppp = self.live.as_ref().map_or(1.0, |l| l.window.scale_factor());
        let mut dirty = true;
        let label = match &ev {
            WindowEvent::MouseInput { state: ElementState::Pressed, .. } => "press",
            WindowEvent::MouseInput { .. } => "release",
            WindowEvent::KeyboardInput { .. } => "key",
            WindowEvent::MouseWheel { .. } => "scroll",
            WindowEvent::CursorMoved { .. } => "move",
            _ => "input",
        };
        match ev {
            WindowEvent::CloseRequested => {
                if self.asks_to_close() {
                    el.exit();
                    return;
                }
            }
            // The display takes no frames of a hidden window, and to wait for
            // it would hold up the other one.
            WindowEvent::RedrawRequested
                if cfg!(windows)
                    && self.live.as_ref().is_some_and(|l| l.window.is_visible() == Some(false)) =>
            {
                self.redraw = false;
                dirty = false;
            }
            WindowEvent::RedrawRequested => {
                self.redraw = false;
                self.frame();
                if self.error.is_some() {
                    el.exit();
                    return;
                }
                dirty = false;
            }
            WindowEvent::CursorMoved { position, .. } => {
                let edge = if self.ctx.any_active() { None } else { self.edge_at(position) };
                if let Some(l) = &mut self.live
                    && l.edge != edge
                {
                    l.edge = edge;
                    // Set again by the next frame when the pointer is back.
                    l.cursor = Cursor::NotAllowed;
                    l.window.set_cursor(edge.map_or(CursorIcon::Default, CursorIcon::from));
                }
                if edge.is_some() {
                    self.events.push(Event::PointerLeft);
                    self.redraw = true;
                    return;
                }
                let p = position.to_logical::<f32>(ppp);
                self.events.push(Event::PointerMoved(vec2(p.x, p.y)));
            }
            WindowEvent::CursorLeft { .. } => self.events.push(Event::PointerLeft),
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. }
                if self.live.as_ref().is_some_and(|l| l.edge.is_some()) =>
            {
                if let Some(l) = &self.live
                    && let Some(edge) = l.edge
                    && let Err(e) = l.window.drag_resize_window(edge)
                {
                    log::warn!("cannot resize the window: {e}");
                }
                dirty = false;
            }
            WindowEvent::MouseInput { state, button, .. } => match (state, button) {
                (ElementState::Pressed, MouseButton::Left) => self.events.push(Event::PointerDown),
                (ElementState::Released, MouseButton::Left) => self.events.push(Event::PointerUp),
                (ElementState::Pressed, MouseButton::Right) => self.events.push(Event::SecondaryDown),
                (ElementState::Pressed, MouseButton::Back) => self.events.push(Event::BackDown),
                (ElementState::Pressed, MouseButton::Middle) => self.events.push(Event::MiddleDown),
                (ElementState::Released, MouseButton::Middle) => self.events.push(Event::MiddleUp),
                _ => dirty = false,
            },
            WindowEvent::Touch(t) => {
                use winit::event::TouchPhase as P;
                let Some(live) = &mut self.live else { return };
                if t.phase == P::Started && live.finger.is_none() {
                    live.finger = Some(t.id);
                }
                if live.finger == Some(t.id) {
                    let p = t.location.to_logical::<f32>(ppp);
                    self.events.push(Event::PointerMoved(vec2(p.x, p.y)));
                    match t.phase {
                        P::Started => self.events.push(Event::TouchDown),
                        P::Moved => {}
                        P::Ended => self.events.push(Event::PointerUp),
                        P::Cancelled => self.events.push(Event::PointerCancel),
                    }
                    if matches!(t.phase, P::Ended | P::Cancelled) {
                        live.finger = None;
                        self.events.push(Event::PointerLeft);
                    }
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let d = match delta {
                    MouseScrollDelta::LineDelta(x, y) => vec2(x, y) * 56.0,
                    MouseScrollDelta::PixelDelta(p) => {
                        let p = p.to_logical::<f32>(ppp);
                        vec2(p.x, p.y)
                    }
                };
                self.events.push(Event::Scroll(d));
            }
            WindowEvent::ModifiersChanged(m) => {
                let s = m.state();
                self.events.push(Event::Modifiers(Modifiers {
                    shift: s.shift_key(),
                    ctrl: s.control_key(),
                    alt: s.alt_key(),
                    command: if cfg!(target_os = "macos") { s.super_key() } else { s.control_key() },
                }));
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed && self.app.takes_keys() => {
                let m = self.ctx.input.modifiers;
                if let PhysicalKey::Code(code) = event.physical_key {
                    let plain = match event.key_without_modifiers() {
                        WKey::Character(s) => s.chars().next(),
                        _ => None,
                    };
                    self.events.push(Event::Press(Press { code, plain, repeat: event.repeat }));
                }
                if let Some(k) = self.key(&event.logical_key) {
                    if k == Key::Char('v') && m.command {
                        if self.clipboard.is_none() {
                            self.clipboard = arboard::Clipboard::new().ok();
                        }
                        if let Some(t) = self.clipboard.as_mut().and_then(|c| c.get_text().ok()) {
                            self.events.push(Event::Paste(t));
                        }
                    } else if event.repeat {
                        self.events.push(Event::KeyRepeat(k));
                    } else {
                        self.events.push(Event::Key(k));
                    }
                }
                if !m.command
                    && let Some(t) = &event.text
                    && !t.chars().all(char::is_control)
                {
                    self.events.push(Event::Text(t.to_string()));
                }
            }
            WindowEvent::Ime(Ime::Commit(t)) => {
                self.events.push(Event::Preedit(String::new(), None));
                self.events.push(Event::Text(t));
            }
            WindowEvent::Ime(Ime::Preedit(t, c)) => self.events.push(Event::Preedit(t, c)),
            WindowEvent::Ime(Ime::Disabled) => self.events.push(Event::Preedit(String::new(), None)),
            WindowEvent::Focused(f) => self.events.push(Event::Focus(f)),
            WindowEvent::DroppedFile(p) => self.app.file_dropped(&mut self.ctx, &p),
            WindowEvent::Resized(size) if size.width == 0 || size.height == 0 || self.is_minimized() => {
                self.app.minimized(&mut self.ctx);
                dirty = false;
            }
            WindowEvent::Moved(p) => {
                if !self.is_minimized() {
                    self.moved = Some((p.x, p.y));
                    self.app.moved(&mut self.ctx);
                }
                dirty = false;
            }
            WindowEvent::ThemeChanged(t) => self.ctx.window.system_dark = t == WinitTheme::Dark,
            WindowEvent::Resized(_) => self.app.moved(&mut self.ctx),
            WindowEvent::ScaleFactorChanged { .. } | WindowEvent::Occluded(false) => {}
            _ => dirty = false,
        }
        self.redraw |= dirty;
        if dirty
            && let Some(t) = &mut self.trace
            && t.input.is_none()
        {
            t.input = Some((Instant::now(), label));
        }
        self.run_commands(el);
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        self.run_commands(el);
        if self.error.is_some() {
            el.exit();
            return;
        }
        let until = self.idle();
        el.set_control_flow(until.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }
}

/// Center the window on its monitor, smaller if it would not fit.
fn fit_on_screen(window: &Window) {
    let Some(m) = window.current_monitor().or_else(|| window.primary_monitor()) else { return };
    let (area, at) = (m.size(), m.position());
    // Room for a taskbar or dock and the title bar.
    let reserve = (96.0 * m.scale_factor()) as u32;
    let size = window.inner_size();
    let w = size.width.min(area.width.saturating_sub(reserve / 4));
    let h = size.height.min(area.height.saturating_sub(reserve));
    if (w, h) != (size.width, size.height) {
        let _ = window.request_inner_size(PhysicalSize::new(w, h));
    }
    let x = at.x + (area.width.saturating_sub(w) / 2) as i32;
    let y = at.y + (area.height.saturating_sub(h + reserve / 2) / 3) as i32;
    window.set_outer_position(winit::dpi::PhysicalPosition::new(x, y));
}

/// Shows the window where it is. X11 window managers choose a place of their
/// own for a new window and only listen once it is there.
fn appear(window: &Window) {
    let at = window.outer_position().ok().filter(|_| cfg!(target_os = "linux") && !window.is_maximized());
    window.set_visible(true);
    if let Some(at) = at {
        window.set_outer_position(at);
    }
}

/// The web address `url` as it is handed to the system: `None` for anything
/// that is not `http` or `https`, such as a path or a program, and with every
/// character that an address cannot hold percent encoded.
fn web_address(url: &str) -> Option<String> {
    let scheme = ["https://", "http://"].into_iter().find(|s| {
        url.get(..s.len()).is_some_and(|start| start.eq_ignore_ascii_case(s)) && url.len() > s.len()
    })?;
    let mut out = String::from(scheme);
    for b in url[scheme.len()..].bytes() {
        if b.is_ascii_alphanumeric() || b"-._~:/?#[]@!$&'()*+,;=%".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    Some(out)
}

fn open_url(url: &str) {
    let Some(u) = web_address(url) else {
        log::warn!("not a web address: {url}");
        return;
    };
    // Explorer would read a comma as the end of the address.
    #[cfg(target_os = "windows")]
    let r = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", &u]).spawn();
    #[cfg(target_os = "macos")]
    let r = std::process::Command::new("open").arg(&u).spawn();
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let r = std::process::Command::new("xdg-open").arg(&u).spawn();
    match r {
        // Waiting for it keeps no finished process around on Linux.
        Ok(mut child) => {
            std::thread::spawn(move || child.wait());
        }
        Err(e) => log::warn!("could not open {u}: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::web_address;

    #[test]
    fn only_web_addresses_are_opened() {
        for bad in
            ["", "https://", "file:///c:/x.exe", "calc.exe", "javascript:alert(1)", " https://a.b", "é"]
        {
            assert_eq!(web_address(bad), None, "{bad}");
        }
        for (url, opened) in [
            ("https://a.b/c?d=e,f&g=%20#h", "https://a.b/c?d=e,f&g=%20#h"),
            ("HTTPS://a.b", "https://a.b"),
            ("http://a.b/\" & calc |^<x>", "http://a.b/%22%20&%20calc%20%7C%5E%3Cx%3E"),
            ("https://a.b/é\n", "https://a.b/%C3%A9%0A"),
        ] {
            assert_eq!(web_address(url).as_deref(), Some(opened));
        }
    }
}
