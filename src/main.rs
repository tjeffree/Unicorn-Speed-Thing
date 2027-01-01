//! The window, the threads and the command line.
//!
//! The main thread does nothing but wait for the window's events and stamp them with the time. The
//! game thread waits for somewhere to draw, reads whatever has happened, plays the ticks that have
//! passed, draws, and shows the result. So input is never held up by drawing, and what is drawn is
//! never older than it has to be.

// A windowed release build should not open a console.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use unicorn::engine::art::Art;
use unicorn::engine::audio::Audio;
use unicorn::engine::clipboard::Clipboard;
use unicorn::engine::gfx::{Renderer, VSync, save_png};
use unicorn::engine::input::{Happened, What, drop_file, letters, watch_pads};
use unicorn::engine::late::Late;
use unicorn::engine::still::Still;
use unicorn::engine::web;
use unicorn::game::app::{App, Page};
use unicorn::game::{HAS_SKY, HAS_WATER};
use unicorn::game::pages::splash;
use unicorn::game::save::{Settings, Shelf};
use unicorn::game::update::{PAGE, Updates};
use unicorn::sim::PLAY_RATE;
use unicorn::sim::bot::Style;
use unicorn::sim::level::two_digits;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{ModifiersState, PhysicalKey};
use winit::window::{Fullscreen, Window, WindowAttributes, WindowId};

const HELP: &str = "\
UNICORN SPEED THING

  --level ID         go straight to a time trial of a level, such as 7 or 08b
  --try FILE         play a .lvl file, without keeping any time of it
  --windowed         start in a window, whatever the settings say
  --autoplay         let the built-in bot play the fast line
  --autoplay-safe    let it play the safe line
  --autoplay-runner  let the level builder's unicorn play, which has to find its own way

Checking:
  --bench SECONDS    play and draw as fast as possible, then print the frame rate
  --shot FILE        draw one picture without a window, and save it as a PNG
  --page NAME        what to draw: main, more, difficulty, levels, carnival, settings, controls, pause, story, outro,
                     complete, show-outro, show-complete. story6 is the sixth gift, and story6b once the
                     second of the two is taken. Also workshop, workshop-card, -groups, -many, -group, -name, -fill, -new,
                     -level, -put, -pass, -one, -apart, -play, -go-on, -over, -again,
                     -tile, -stack and -tool, remix and builder, or builder09-race for a level and
                     what to show of it: menu, about, share, shared, help, race, jumps, jumps-left, thing, ramps, whole,
                     tab0 to tab5. And splash, which is there while the game gets ready. main-full, carnival-full and so on
                     show it to somebody who has finished everything, and main-update, main-updating, main-updated and
                     main-not-updated with news of a new version
  --ticks N          how far into the level, the gift's clip, the outro or the builder to draw it, in 240ths of a second
  --size WxH         how big the picture or window is

UNICORN_ASSETS=folder uses that folder's levels, pictures and sounds instead of the built-in ones.
UNICORN_SAVES=folder keeps settings and records there.
";
const SKY_HELP: &str = if HAS_SKY { "\nOf the night sky, --page also draws sky, sky-outro, sky-complete and sky-full.\n" } else { "" };
const WATER_HELP: &str = if HAS_WATER { "\nOf the chapter on water, it draws water, water-outro, water-complete and water-full.\n" } else { "" };

#[derive(Debug, Default, Clone, PartialEq)]
struct Cli {
    level: Option<String>,
    file: Option<PathBuf>,
    windowed: bool,
    autoplay: Option<Style>,
    bench: Option<f64>,
    shot: Option<PathBuf>,
    page: Option<String>,
    ticks: u32,
    size: Option<(u32, u32)>,
}

impl Cli {
    fn parse(mut args: impl Iterator<Item = String>) -> Result<Self, String> {
        let mut cli = Cli::default();
        while let Some(a) = args.next() {
            let mut value = || args.next().ok_or(format!("{a} needs a value"));
            let number = |v: String| v.parse::<f64>().map_err(|_| format!("'{v}' is not a number"));
            match a.as_str() {
                "--level" => cli.level = Some(two_digits(&value()?)),
                "--try" => cli.file = Some(value()?.into()),
                "--windowed" => cli.windowed = true,
                "--autoplay" => cli.autoplay = Some(Style::Fast),
                "--autoplay-safe" => cli.autoplay = Some(Style::Safe(32.0)),
                "--autoplay-runner" => cli.autoplay = Some(Style::Runner),
                "--bench" => cli.bench = Some(number(value()?)?),
                "--shot" => cli.shot = Some(value()?.into()),
                "--page" => cli.page = Some(value()?),
                "--ticks" => cli.ticks = number(value()?)? as u32,
                "--size" => {
                    let v = value()?;
                    let size = v.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)));
                    cli.size = Some(size.filter(|s| (64..=8192).contains(&s.0) && (64..=8192).contains(&s.1)).ok_or("--size must look like 1280x720")?);
                }
                _ => return Err(format!("unknown option {a}\n\n{HELP}{SKY_HELP}{WATER_HELP}")),
            }
        }
        Ok(cli)
    }

    fn open(&self, app: &mut App, now: Instant) {
        app.autoplay = self.autoplay;
        if self.shot.is_none()
            && let Some(Err(e)) = self.page.as_ref().map(|p| app.show(p, now))
        {
            log::warn!("{e}");
        }
        if let Some(Err(e)) = self.file.as_ref().map(|f| app.start_file(f, now)) {
            log::warn!("{e}");
        }
        if let Some(id) = &self.level {
            match app.levels().iter().position(|l| l.id == *id) {
                Some(i) => app.start_trial(i, now),
                None => log::warn!("there is no level {id}"),
            }
        }
    }
}

// ---------------------------------------------------------------- the game thread

/// Counts frames, for the corner of the screen and for `--bench`.
struct Pace {
    frames: Vec<f32>,
    last: Instant,
    shown: Instant,
}

impl Pace {
    fn new() -> Self {
        Self { frames: Vec::with_capacity(4096), last: Instant::now(), shown: Instant::now() }
    }

    /// Average frames a second, and the average over the slowest hundredth of frames.
    fn sum_up(frames: &mut [f32]) -> (f32, f32) {
        if frames.is_empty() {
            return (0.0, 0.0);
        }
        frames.sort_by(f32::total_cmp);
        let rate = |f: &[f32]| f.len() as f32 / f.iter().sum::<f32>();
        (rate(frames), rate(&frames[frames.len() - frames.len().div_ceil(100)..]))
    }

    fn frame(&mut self) -> Option<String> {
        let now = Instant::now();
        self.frames.push((now - self.last).as_secs_f32());
        self.last = now;
        if now - self.shown < Duration::from_millis(500) {
            return None;
        }
        self.shown = now;
        let (average, slowest) = Self::sum_up(&mut self.frames);
        self.frames.clear();
        Some(format!("{average:.0} fps   slowest 1% {slowest:.0}   game {} Hz", PLAY_RATE.hz()))
    }
}

/// Sleeps until close to `due`, then waits out the rest awake, because sleep is not exact. Where a fraction of a
/// millisecond either way is no matter, it sleeps all the way.
fn wait_until(due: Instant, exactly: bool) {
    let now = Instant::now();
    if !exactly {
        return std::thread::sleep(due.saturating_duration_since(now));
    }
    if due > now + Duration::from_millis(2) {
        std::thread::sleep(due - now - Duration::from_millis(1));
    }
    while Instant::now() < due {
        std::hint::spin_loop();
    }
}

/// How long to sleep before asking for somewhere to draw, going by how long that took after the last nap.
fn next_nap(nap: Duration, waited: Duration) -> Duration {
    if waited < TO_SPARE / 4 {
        // Overslept, perhaps by whole frames.
        return nap / 2;
    }
    (nap + waited).saturating_sub(TO_SPARE).min(LONGEST_NAP)
}

const MENU_CAP: u32 = 240;
/// How long before the screen is ready to be awake again, outside play.
const TO_SPARE: Duration = Duration::from_millis(1);
/// The most to sleep, for screens slower than any there is.
const LONGEST_NAP: Duration = Duration::from_millis(30);

struct Game {
    app: App,
    renderer: Renderer,
    window: Arc<Window>,
    events: Receiver<Happened>,
    /// How often the screen the window is on refreshes, in thousandths of a time a second, or 0 if it does not say.
    screen: Arc<AtomicU32>,
    bench: Option<f64>,
}

/// What the main thread has ready once the window is open.
struct Ready {
    renderer: Renderer,
    window: Arc<Window>,
    art: Arc<Art>,
    shelf: Shelf,
    screen: Arc<AtomicU32>,
    fullscreen: bool,
}

/// The game thread, from start to finish. It begins with the sound, which takes about as long as opening the window
/// does, and has to stay with the thread that opened it. Returns whether the game is to be started again.
fn play(cli: &Cli, ready: &Receiver<Ready>, events: Receiver<Happened>, launched: Instant) -> Result<bool, String> {
    let audio = if cli.bench.is_some() { Audio::silent() } else { Audio::open() };
    // If the window could not be opened nothing comes, and the main thread knows why.
    let Ok(Ready { renderer, window, art, shelf, screen, fullscreen }) = ready.recv() else { return Ok(false) };
    let mut app = App::new(art, shelf, audio, Instant::now())?;
    app.settings.fullscreen = fullscreen;
    app.clipboard = Clipboard::System;
    if cli.bench.is_none() {
        app.updates = Updates::of_this_game();
        if app.settings.updates {
            app.updates.look();
        }
    }
    cli.open(&mut app, Instant::now());
    log::info!("ready after {:?}", launched.elapsed());
    Ok(Game { app, renderer, window, events, screen, bench: cli.bench }.run())
}

impl Game {
    /// Until the player has had enough. Returns whether they want to start again.
    fn run(mut self) -> bool {
        let mut restart = false;
        let began = Instant::now();
        let mut pace = Pace::new();
        let mut all = Vec::new();
        let mut due = Instant::now();
        let mut focused = true;
        let mut pointer = true;
        let mut waiting: Vec<Happened> = Vec::new();
        // Changes to what is drawn on have to wait for a moment when nothing is being drawn.
        let mut resized = None;
        let mut display_changed = false;
        let mut nap = Duration::ZERO;
        let (mut late, mut last_ready) = (Late::default(), Instant::now());
        loop {
            if let Some((w, h)) = resized.take() {
                self.renderer.resize(w, h);
            }
            if std::mem::take(&mut display_changed) {
                self.renderer.set_vsync(self.app.settings.vsync);
            }
            // Menus gain nothing from more frames than this.
            let cap = match self.app.settings.frame_cap {
                0 if self.app.is_playing() => 0,
                0 => MENU_CAP,
                n if self.app.is_playing() => n,
                n => n.min(MENU_CAP),
            };
            if cap > 0 && self.bench.is_none() {
                wait_until(due, self.app.is_playing());
                due = (due + Duration::from_secs_f64(1.0 / cap as f64)).max(Instant::now());
            }
            // Everything that can block comes before reading input, so input is as fresh as can be.
            // Some drivers wait for the screen wide awake, a whole core for most of every frame. Outside play, sleep through
            // as much of that as the last frame had to spare.
            if self.app.is_playing() {
                nap = Duration::ZERO;
            } else {
                std::thread::sleep(nap);
            }
            let asked = Instant::now();
            let target = self.renderer.begin();
            let ready = Instant::now();
            nap = next_nap(nap, ready - asked);
            // And no sooner than need be. Only this setting is for that: the others are to be steady, or not to wait.
            let refresh = 1000.0 / self.screen.load(Ordering::Relaxed) as f64;
            let fast = self.app.settings.vsync == VSync::Fast && self.app.is_playing() && self.bench.is_none();
            let hurry = fast && target.is_some() && refresh.is_finite();
            if hurry {
                let by = late.hold_back(refresh, (ready - last_ready).as_secs_f64(), (ready - asked).as_secs_f64());
                wait_until(ready + Duration::from_secs_f64(by), true);
            } else {
                late.rest();
            }
            last_ready = ready;
            let now = Instant::now();
            waiting.extend(self.events.try_iter());
            for h in &waiting {
                match h.what {
                    What::Close => self.app.orders.quit = true,
                    What::Resize(w, h) => resized = Some((w, h)),
                    What::Focus(f) => focused = f,
                    _ => {}
                }
            }
            self.app.update(now, waiting.drain(..), self.renderer.area());
            let orders = std::mem::take(&mut self.app.orders);
            restart |= orders.restart;
            if orders.open_page {
                web::browse(PAGE);
            }
            if orders.quit || self.bench.is_some_and(|s| began.elapsed().as_secs_f64() > s) {
                break;
            }
            if orders.display_changed {
                self.window.set_fullscreen(self.app.settings.fullscreen.then_some(Fullscreen::Borderless(None)));
                display_changed = true;
            }
            if let Some(quads) = &orders.scenery {
                self.renderer.set_fixed(quads);
            }
            if self.app.wants_pointer() != pointer {
                pointer = !pointer;
                self.window.set_cursor_visible(pointer);
            }
            let Some(target) = target else {
                std::thread::sleep(Duration::from_millis(5));
                continue;
            };
            self.app.text.set_scale(self.renderer.scale());
            self.app.draw(Instant::now());
            self.renderer.finish(target, &self.app.canvas.quads, &self.app.canvas.steps, self.app.camera, &self.app.art, &mut self.app.text);
            if hurry {
                self.renderer.wait_until_drawn();
                late.drawn(now.elapsed().as_secs_f64(), refresh);
            }
            if let Some(words) = pace.frame() {
                self.app.fps = words;
            }
            if self.bench.is_some() {
                all.extend(pace.frames.last());
            } else if !focused {
                // Nobody is looking, and the game is paused.
                std::thread::sleep(Duration::from_millis(30));
            }
        }
        if self.bench.is_some() {
            // The first moments are spent opening the window.
            let skip = all.len() / 5;
            let (average, slowest) = Pace::sum_up(&mut all[skip..]);
            println!(
                "{} frames, average {average:.0} a second ({:.3} ms), slowest 1% {slowest:.0} ({:.3} ms), {}, {:?}, {}",
                all.len(),
                1000.0 / average,
                1000.0 / slowest,
                self.renderer.adapter,
                self.renderer.size(),
                self.renderer.present_mode()
            );
        }
        restart
    }
}

// ---------------------------------------------------------------- the main thread

struct Host {
    cli: Cli,
    /// The pictures, while they are being got ready.
    art: Option<JoinHandle<Art>>,
    to_game: Sender<Happened>,
    ready: Sender<Ready>,
    window: Option<Arc<Window>>,
    screen: Arc<AtomicU32>,
    /// Shift, Ctrl and the like, and the mouse buttons that are down.
    mods: ModifiersState,
    buttons: Vec<MouseButton>,
    error: Option<String>,
}

/// Pixels to a notch of the wheel, for touchpads that count in those. Browsers go as far for one.
const NOTCH: f64 = 100.0;

/// How far the wheel was turned, with right and down positive. Here it is the page that moves, which goes the other way.
fn turned(delta: MouseScrollDelta) -> What {
    let (x, y) = match delta {
        MouseScrollDelta::LineDelta(x, y) => (x, y),
        MouseScrollDelta::PixelDelta(p) => ((p.x / NOTCH) as f32, (p.y / NOTCH) as f32),
    };
    // Adding nought makes nought of minus nought.
    What::Wheel(0.0 - x, 0.0 - y)
}

/// What a mouse button does, if anybody has a use for it.
fn button(b: MouseButton, down: bool) -> Option<What> {
    match b {
        MouseButton::Left => Some(What::Click(down)),
        MouseButton::Right => Some(What::Right(down)),
        MouseButton::Middle => Some(What::Middle(down)),
        _ => None,
    }
}

/// Shows the exe's own icon on the title bar and the taskbar.
#[cfg(windows)]
fn with_icon(attrs: WindowAttributes, scale: f64) -> WindowAttributes {
    use winit::platform::windows::{IconExtWindows, WindowAttributesExtWindows};
    let icon = |side: f64| {
        let side = (side * scale).round() as u32;
        // 1 is the number `build.rs` gives it.
        winit::window::Icon::from_resource(1, Some((side, side).into())).ok()
    };
    attrs.with_window_icon(icon(16.0)).with_taskbar_icon(icon(32.0))
}

#[cfg(not(windows))]
fn with_icon(attrs: WindowAttributes, _: f64) -> WindowAttributes {
    attrs
}

impl Host {
    fn start(&mut self, el: &ActiveEventLoop) -> Result<(), String> {
        let shelf = if self.cli.bench.is_some() { Shelf::nowhere() } else { Shelf::open() };
        let mut settings: Settings = shelf.settings();
        settings.fullscreen &= !self.cli.windowed;
        let monitor = el.primary_monitor();
        let screen = monitor.as_ref().map_or((1920, 1080), |m| (m.size().width, m.size().height));
        // Three quarters of the screen, in the game's own shape.
        let size = self.cli.size.unwrap_or_else(|| {
            let h = (screen.1 * 3 / 4).min(screen.0 * 3 / 4 * 9 / 16);
            (h * 16 / 9, h)
        });
        let attrs = Window::default_attributes()
            .with_title("Unicorn Speed Thing")
            .with_inner_size(winit::dpi::PhysicalSize::new(size.0, size.1))
            .with_min_inner_size(winit::dpi::PhysicalSize::new(640, 360))
            // It would be seen white, and before it is as big as the screen.
            .with_visible(false)
            .with_fullscreen(settings.fullscreen.then_some(Fullscreen::Borderless(None)));
        let attrs = with_icon(attrs, monitor.map_or(1.0, |m| m.scale_factor()));
        let window = Arc::new(el.create_window(attrs).map_err(|e| format!("could not open a window: {e}"))?);
        Still::new(window.inner_size().into(), splash).show(&window);
        if settings.fullscreen {
            // It was brought to the front as it was made, but it was hidden then.
            window.focus_window();
        }
        let art = self.art.take().ok_or("started twice")?;
        let pictures = || art.join().map_err(|_| "the pictures could not be read".to_string());
        let (renderer, mut art) = Renderer::for_window(window.clone(), settings.vsync, pictures)?;
        log::info!("drawing with {}, {}", renderer.adapter, renderer.present_mode());
        // The silhouettes are on the graphics card now, and nothing else looks at them. They are 80 MB.
        art.masks = Vec::new();
        watch_pads(self.to_game.clone());
        self.window = Some(window.clone());
        self.look_at_screen();
        // If nobody is there to take it, the game thread has given up, and says why itself.
        let _ = self.ready.send(Ready { renderer, window, art: Arc::new(art), shelf, screen: self.screen.clone(), fullscreen: settings.fullscreen });
        Ok(())
    }

    /// Finds out how fast the screen is that the window is on now.
    fn look_at_screen(&self) {
        let screen = self.window.as_ref().and_then(|w| w.current_monitor());
        self.screen.store(screen.and_then(|s| s.refresh_rate_millihertz()).unwrap_or(0), Ordering::Relaxed);
    }

    fn tell(&self, what: What) {
        let _ = self.to_game.send(Happened { at: Instant::now(), what });
    }

    /// `made_up` is for keys that were already down when the window got the keyboard back, which nobody typed here.
    fn key(&self, event: &KeyEvent, made_up: bool) {
        let down = event.state == ElementState::Pressed;
        if let PhysicalKey::Code(k) = event.physical_key {
            self.tell(if event.repeat { What::Again(k) } else { What::Key(k, down) });
        }
        // With Ctrl or the Windows key it is a command. AltGr, which looks like Ctrl and Alt, does not count as either.
        let command = self.mods.control_key() || self.mods.super_key();
        if let Some(text) = event.text.as_ref().filter(|_| down && !made_up && !command) {
            letters(text).for_each(|c| self.tell(What::Char(c)));
        }
    }

    /// Windows tells us of a button let go outside the window as long as it was pressed inside. But not if another window
    /// has come to the front meanwhile, so then it is let go of here.
    fn let_go(&mut self) {
        for b in std::mem::take(&mut self.buttons) {
            if let Some(what) = button(b, false) {
                self.tell(what);
            }
        }
    }
}

impl ApplicationHandler for Host {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_none()
            && let Err(e) = self.start(el)
        {
            self.error = Some(e);
            el.exit();
        }
    }

    fn user_event(&mut self, el: &ActiveEventLoop, (): ()) {
        el.exit();
    }

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        if matches!(event, WindowEvent::Moved(_) | WindowEvent::Resized(_) | WindowEvent::Focused(true)) {
            self.look_at_screen();
        }
        match event {
            WindowEvent::KeyboardInput { event, is_synthetic, .. } => self.key(&event, is_synthetic),
            WindowEvent::ModifiersChanged(m) => self.mods = m.state(),
            WindowEvent::CursorMoved { position, .. } => self.tell(What::Mouse(position.x as f32, position.y as f32)),
            WindowEvent::MouseInput { state, button: b, .. } => {
                let down = state == ElementState::Pressed;
                self.buttons.retain(|held| *held != b);
                if down {
                    self.buttons.push(b);
                }
                if let Some(what) = button(b, down) {
                    self.tell(what);
                }
            }
            WindowEvent::MouseWheel { delta, .. } => self.tell(turned(delta)),
            WindowEvent::DroppedFile(path) => {
                drop_file(path);
                self.tell(What::Dropped);
            }
            WindowEvent::Focused(f) => {
                if !f {
                    self.let_go();
                }
                self.tell(What::Focus(f));
            }
            WindowEvent::Resized(s) => self.tell(What::Resize(s.width, s.height)),
            WindowEvent::CloseRequested => self.tell(What::Close),
            _ => {}
        }
    }
}

// ---------------------------------------------------------------- pictures

/// Draws one frame without a window. Time is made up, so the same picture comes out every time.
fn take_picture(cli: &Cli, path: &std::path::Path) -> Result<(), String> {
    let size = cli.size.unwrap_or((1920, 1080));
    if cli.page.as_deref() == Some("splash") {
        return save_png(path, size, &Still::new(size, splash).rgba());
    }
    let art = Arc::new(Art::load());
    let mut renderer = Renderer::offscreen(size, &art)?;
    let start = Instant::now();
    let mut app = App::new(art, Shelf::nowhere(), Audio::silent(), start)?;
    cli.open(&mut app, start);
    let mut now = start;
    while app.play().is_some_and(|p| p.sim.ticks < cli.ticks && p.sim.outcome == unicorn::sim::Outcome::Playing) {
        now += Duration::from_micros(4167);
        app.update(now, std::iter::empty(), renderer.area());
        renderer_scenery(&mut app, &mut renderer);
    }
    app.show(cli.page.as_deref().unwrap_or(""), now)?;
    let moves = matches!(app.page, Page::Outro | Page::Story | Page::Builder);
    for _ in 0..if moves { cli.ticks.max(1) } else { 1 } {
        now += Duration::from_micros(if moves { 4167 } else { 0 });
        app.update(now, std::iter::empty(), renderer.area());
    }
    renderer_scenery(&mut app, &mut renderer);
    app.text.set_scale(renderer.scale());
    app.draw(now);
    let target = renderer.begin().ok_or("nowhere to draw")?;
    renderer.finish(target, &app.canvas.quads, &app.canvas.steps, app.camera, &app.art, &mut app.text);
    save_png(path, size, &renderer.read_picture()?)?;
    println!("{} drawn with {}: {} quads in {} calls", path.display(), renderer.adapter, app.canvas.quads.len(), app.canvas.steps.len());
    Ok(())
}

fn renderer_scenery(app: &mut App, renderer: &mut Renderer) {
    if let Some(quads) = app.orders.scenery.take() {
        renderer.set_fixed(&quads);
    }
}

// ---------------------------------------------------------------- starting up

fn run() -> Result<(), String> {
    if std::env::args().any(|a| a == "--help" || a == "-h") {
        println!("{HELP}{SKY_HELP}{WATER_HELP}");
        return Ok(());
    }
    let cli = Cli::parse(std::env::args().skip(1))?;
    if let Some(path) = &cli.shot {
        return take_picture(&cli, path);
    }
    let launched = Instant::now();
    // By the time it is needed there may be a newer game of this name.
    let exe = std::env::current_exe();
    // The pictures, the sound and the window each take a while to get ready, so none of them waits for another.
    let art = std::thread::spawn(Art::load);
    let el = EventLoop::new().map_err(|e| e.to_string())?;
    el.set_control_flow(ControlFlow::Wait);
    let (to_game, events) = channel();
    let (ready, opened) = channel();
    let (proxy, told) = (el.create_proxy(), cli.clone());
    let thread = std::thread::Builder::new().name("game".into());
    let game = thread
        .spawn(move || {
            let end = play(&told, &opened, events, launched);
            let _ = proxy.send_event(());
            end
        })
        .map_err(|e| e.to_string())?;
    let mut host = Host { cli, art: Some(art), to_game, ready, window: None, screen: Arc::default(), mods: ModifiersState::empty(), buttons: Vec::new(), error: None };
    el.run_app(&mut host).map_err(|e| e.to_string())?;
    if let Some(e) = host.error {
        return Err(e);
    }
    if game.join().map_err(|_| "the game stopped unexpectedly")?? {
        // The window goes first, or there would be two of them for a moment.
        drop(host.window.take());
        let started = exe.and_then(|exe| std::process::Command::new(exe).args(std::env::args_os().skip(1)).spawn());
        started.map_err(|e| format!("The new version did not start: {e}. Please start the game again."))?;
    }
    Ok(())
}

/// Release builds on Windows have no console of their own. Borrow the one we were launched from,
/// and fall back to a message box for fatal errors.
#[cfg(all(windows, not(debug_assertions)))]
mod desktop {
    use core::ffi::c_void;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn AttachConsole(process: u32) -> i32;
        fn GetConsoleWindow() -> *mut c_void;
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(owner: *mut c_void, text: *const u16, title: *const u16, kind: u32) -> i32;
    }

    pub fn attach_console() {
        // SAFETY: takes no pointers. Failing means there is no parent console, as after a
        // double-click, and that is fine.
        unsafe { AttachConsole(u32::MAX) };
    }

    pub fn alert(message: &str) {
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (text, title) = (wide(message), wide("Unicorn Speed Thing"));
        // SAFETY: both strings end in a zero and outlive the call.
        unsafe {
            if GetConsoleWindow().is_null() {
                MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), 0x10);
            }
        }
    }
}

#[cfg(not(all(windows, not(debug_assertions))))]
mod desktop {
    pub fn attach_console() {}
    pub fn alert(_: &str) {}
}

fn main() {
    desktop::attach_console();
    let filter = "warn,unicorn=info,wgpu_hal::vulkan::instance=off";
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or(filter)).init();
    if let Err(e) = run() {
        eprintln!("error: {e}");
        // Nobody is there to close a box after asking for a picture.
        if !std::env::args().any(|a| a == "--shot") {
            desktop::alert(&e);
        }
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(s: &str) -> Result<Cli, String> {
        Cli::parse(s.split_whitespace().map(String::from))
    }

    #[test]
    fn command_line() {
        let c = parse("--level 7 --autoplay --size 1280x720 --ticks 480").unwrap();
        assert_eq!((c.level.as_deref(), c.size, c.ticks), (Some("07"), Some((1280, 720)), 480));
        assert_eq!(parse("--level 8b").unwrap().level.as_deref(), Some("08b"));
        assert_eq!(parse("--level 31").unwrap().level.as_deref(), Some("31"));
        assert_eq!(c.autoplay, Some(Style::Fast));
        for bad in ["--level", "--size 9", "--size 0x0", "--nope", "--bench soon"] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    /// A notch towards you is one down, however the wheel counts.
    #[test]
    fn wheels_and_touchpads_count_alike() {
        let pixels = |x: f64, y: f64| MouseScrollDelta::PixelDelta((x, y).into());
        assert_eq!(turned(MouseScrollDelta::LineDelta(0.0, -1.0)), What::Wheel(0.0, 1.0));
        assert_eq!(turned(MouseScrollDelta::LineDelta(-2.0, 0.5)), What::Wheel(2.0, -0.5));
        assert_eq!(turned(pixels(NOTCH, -NOTCH / 4.0)), What::Wheel(-1.0, 0.25));
    }

    /// It settles just short of the wait, and is soon back there after a hitch, whatever the screen.
    #[test]
    fn naps_fit_the_screen() {
        for hz in [30.0, 60.0, 143.0, 240.0, 500.0] {
            let period = 1.0 / hz;
            // The screen is ready once a refresh; anybody who sleeps past that waits for the next one.
            let mut nap = Duration::ZERO;
            for frame in 0..200 {
                let slept = nap.as_secs_f64();
                let waited = if frame == 100 { 0.05 } else if slept < period { period - slept } else { 0.0 };
                nap = next_nap(nap, Duration::from_secs_f64(waited));
                if (10..100).contains(&frame) || frame > 115 {
                    let awake = period - nap.as_secs_f64();
                    assert!(awake > 0.0 && awake < 0.0045, "{hz} Hz, frame {frame}: awake for {awake} s");
                }
            }
        }
    }

    #[test]
    fn frame_rates_are_summed_up() {
        let mut frames = vec![0.001f32; 99];
        frames.push(0.01);
        let (average, slowest) = Pace::sum_up(&mut frames);
        assert!((average - 100.0 / 0.109).abs() < 1.0);
        assert!((slowest - 100.0).abs() < 0.1);
    }
}
