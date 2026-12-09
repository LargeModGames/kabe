//! Wayland backend: one layer surface for each output, on the background layer.

#![allow(unsafe_code)]

use std::ffi::c_void;
use std::io::{BufRead, BufReader, Read, Write};
use std::num::NonZeroU32;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::ptr::NonNull;
use std::time::{Duration, Instant};

use kabe::command::{self, Command, ERROR, State};
use kabe::pacing::Pacer;
use kabe::pause::{OnBattery, Paused, Rules};
use kabe::power;
use kabe::render::Area;
use kabe::shader::{Uniforms, local_date, wrapped_time};
use kabe::surface::{FULL_SCALE, Target, scaled};
use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState, FrameCallbackData};
use smithay_client_toolkit::dispatch2::Dispatch2;
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::presentation_time::{
    PresentTime, PresentationTimeHandler, PresentationTimeState,
};
use smithay_client_toolkit::reexports::calloop::channel;
use smithay_client_toolkit::reexports::calloop::generic::Generic;
use smithay_client_toolkit::reexports::calloop::{
    EventLoop, Interest, LoopHandle, Mode, PostAction,
};
use smithay_client_toolkit::reexports::calloop_wayland_source::WaylandSource;
use smithay_client_toolkit::reexports::client::globals::registry_queue_init;
use smithay_client_toolkit::reexports::client::protocol::{
    wl_output, wl_pointer, wl_seat, wl_surface,
};
use smithay_client_toolkit::reexports::client::{Connection, Proxy, QueueHandle, WEnum};
use smithay_client_toolkit::reexports::protocols::wp::presentation_time::client::wp_presentation_feedback;
use smithay_client_toolkit::reexports::protocols::wp::viewporter::client::wp_viewport::WpViewport;
use smithay_client_toolkit::reexports::protocols::wp::viewporter::client::wp_viewporter::WpViewporter;
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::seat::pointer::{
    CursorIcon, PointerEvent, PointerEventKind, PointerHandler, ThemeSpec, ThemedPointer,
};
use smithay_client_toolkit::seat::{Capability, SeatHandler, SeatState};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::{
    Anchor, Layer, LayerShell, LayerShellHandler, LayerSurface, LayerSurfaceConfigure,
};
use smithay_client_toolkit::shm::{Shm, ShmHandler};
use smithay_client_toolkit::{delegate_dispatch2, delegate_registry, registry_handlers};
use wgpu::rwh::{RawDisplayHandle, RawWindowHandle, WaylandDisplayHandle, WaylandWindowHandle};

use crate::show::{NEW_SCALE, Show};

/// An output is covered after this many frames in a row that the compositor did not show.
const COVERED_AFTER: u32 = 3;

/// The time between two frames of a covered output. Each one asks if the output shows again.
const PROBE: Duration = Duration::from_millis(500);

/// The time between two reads of the power source.
const POWER_POLL: Duration = Duration::from_secs(2);

/// The time between two reads of the edges that the bars of the compositor keep.
const AREA_POLL: Duration = Duration::from_secs(2);

/// One output: its layer surface, the target on that surface and its frame limit.
struct Output {
    // The target is declared before the layer surface, so its surface drops first.
    target: Option<Target>,
    layer: LayerSurface,
    wl_output: wl_output::WlOutput,
    /// The size in surface units. The output has `scale` pixels for each unit.
    size: [u32; 2],
    scale: u32,
    /// The render scale in percent. Below 100 the viewport maps the picture to the surface.
    percent: NonZeroU32,
    viewport: Option<WpViewport>,
    pacer: Pacer,
    /// The compositor is ready for a new frame.
    ready: bool,
    /// No frame starts before this time.
    deadline: Instant,
    last: Instant,
    created: Instant,
    frames: u32,
    /// The name of the output, as in `eDP-1`. It is empty when the compositor gives none.
    name: String,
    /// The frame limit of this output.
    fps: NonZeroU32,
    /// The output has no frame of its present size.
    stale: bool,
    /// The last frames in a row that the compositor did not show.
    misses: u32,
    paused: Paused,
    /// The last pointer position on this output, in pixels.
    mouse: [f32; 2],
}

impl Output {
    /// The size of the picture in pixels.
    fn pixels(&self) -> [u32; 2] {
        scaled(self.size.map(|side| side * self.scale), self.percent)
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        if let Some(viewport) = &self.viewport {
            viewport.destroy();
        }
    }
}

/// The user data of the viewport objects, which send no events.
struct Silent;

impl<I: Proxy> Dispatch2<I, App> for Silent {
    fn event(&self, _: &mut App, _: &I, _: I::Event, _: &Connection, _: &QueueHandle<App>) {}
}

struct App {
    registry: RegistryState,
    output_state: OutputState,
    seat_state: SeatState,
    presentation: PresentationTimeState,
    shm: Shm,
    pointer: Option<ThemedPointer>,
    compositor: CompositorState,
    layer_shell: LayerShell,
    viewporter: Option<WpViewporter>,
    /// The render scale of the run in percent.
    scale: NonZeroU32,
    display: NonNull<c_void>,
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    show: Show,
    rules: Rules,
    on_battery: bool,
    /// The event loop, for the source that reports the power source.
    events: LoopHandle<'static, App>,
    /// The thread that reads the power source runs.
    watches_power: bool,
    /// A `pause` command stops each output until a `resume` command.
    user_pause: bool,
    /// The next read of the edges that the bars keep.
    next_area: Instant,
    start: Instant,
    outputs: Vec<Output>,
    /// Set by `kabe restore`.
    stop: bool,
    /// The first error of an event handler. It ends the run.
    error: Option<String>,
}

impl App {
    fn target(&self, layer: &LayerSurface, pixels: [u32; 2], name: &str) -> Result<Target, String> {
        let wl_surface = NonNull::new(layer.wl_surface().id().as_ptr().cast::<c_void>())
            .ok_or("the layer surface has no handle")?;
        // SAFETY: the display lives until `run` returns, and the layer surface until after
        // the target drops in `Output`.
        let surface = unsafe {
            self.instance
                .create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
                    raw_display_handle: Some(RawDisplayHandle::Wayland(WaylandDisplayHandle::new(
                        self.display,
                    ))),
                    raw_window_handle: RawWindowHandle::Wayland(WaylandWindowHandle::new(
                        wl_surface,
                    )),
                })
        }
        .map_err(|e| format!("cannot create a surface on the layer surface: {e}"))?;
        Target::new(
            surface,
            &self.adapter,
            self.device.clone(),
            self.queue.clone(),
            pixels,
            self.show.wallpaper(name).source(),
            self.show.aa(name),
        )
        .map_err(|e| e.to_string())
    }

    /// The battery rule stops each output that has a frame of its present size.
    fn holds(&self) -> bool {
        self.user_pause || self.rules.limit(false, self.on_battery).is_none()
    }

    /// Starts the thread that reads the power source, when the rules need it and it does
    /// not run yet.
    fn watch_power(&mut self) {
        if self.watches_power || self.rules.on_battery == OnBattery::Draw {
            return;
        }
        self.watches_power = true;
        let (sender, receiver) = channel::channel();
        // The read of a battery can take 0.1 s, so it must not hold up a frame.
        std::thread::spawn(move || {
            let mut last = false;
            loop {
                let now = on_battery();
                if now != last && sender.send(now).is_err() {
                    return;
                }
                last = now;
                std::thread::sleep(POWER_POLL);
            }
        });
        let source = self.events.insert_source(receiver, |event, _, app| {
            if let channel::Event::Msg(on_battery) = event {
                app.on_battery = on_battery;
            }
        });
        if let Err(error) = source {
            self.error.get_or_insert(error.error.to_string());
        }
    }

    /// Does a command of a second kabe and gives the answer.
    fn command(&mut self, command: Command) -> String {
        match command {
            Command::Set { wallpaper, monitor } => {
                let outputs = screens(&mut self.outputs);
                if let Err(error) = self.show.change(wallpaper, monitor.as_deref(), outputs) {
                    return format!("{ERROR}{error}\n");
                }
                // A wallpaper can ask for a lower frame limit.
                for output in &mut self.outputs {
                    output.fps = self.show.fps(&output.name);
                }
            }
            Command::Reload { file } => {
                let outputs = screens(&mut self.outputs);
                match self.show.reload(file.as_deref(), outputs) {
                    Ok((rules, scale)) => {
                        self.rules = rules;
                        self.watch_power();
                        for output in &mut self.outputs {
                            output.fps = self.show.fps(&output.name);
                        }
                        if scale != self.scale {
                            return NEW_SCALE.to_string();
                        }
                    }
                    Err(error) => return format!("{ERROR}{error}\n"),
                }
            }
            Command::State => {
                let monitor = |output: &Output| {
                    let paused = self.user_pause || output.paused.is_paused();
                    let size = output.size.map(|side| side * output.scale);
                    let free = output.target.as_ref().map_or(Area::WHOLE, Target::area);
                    self.show.monitor(&output.name, size, paused, free)
                };
                let state = State {
                    scale: self.scale.get(),
                    paused: self.user_pause,
                    monitors: self.outputs.iter().map(monitor).collect(),
                };
                return state.text();
            }
            Command::Pause => self.user_pause = true,
            Command::Resume => self.user_pause = false,
            Command::Status => {
                let line = |output: &Output| {
                    let paused = self.user_pause || output.paused.is_paused();
                    self.show.status(&output.name, paused)
                };
                let lines: String = self.outputs.iter().map(line).collect();
                return if lines.is_empty() {
                    "the run has no monitor\n".to_string()
                } else {
                    lines
                };
            }
            Command::Stop => self.stop = true,
        }
        "ok\n".to_string()
    }

    /// Draws each output whose compositor is ready and whose deadline has passed.
    fn draw(&mut self, qh: &QueueHandle<Self>, now: Instant) -> Result<(), String> {
        if now >= self.next_area {
            self.next_area = now + AREA_POLL;
            let reserved = hyprland_reserved();
            for output in &mut self.outputs {
                let edges = reserved.iter().find(|(name, _)| *name == output.name);
                let inset = edges.map_or([0.0; 4], |(_, edges)| *edges);
                let free = Area::inside(output.size.map(|side| side as f32), inset);
                if let Some(target) = &mut output.target {
                    // A paused output draws once more with the new area.
                    output.stale |= target.set_area(free);
                }
            }
        }
        for output in &mut self.outputs {
            let rules = Rules {
                fps: output.fps,
                ..self.rules
            };
            let running = |limit: &NonZeroU32| !self.user_pause && limit.get() > 0;
            let uncovered = rules.limit(false, self.on_battery).filter(running);
            let covered = output.misses >= COVERED_AFTER;
            let limit = rules.limit(covered, self.on_battery).filter(running);
            output.paused.set(limit.is_none(), now);
            if (uncovered.is_none() && !output.stale) || !output.ready || now < output.deadline {
                continue;
            }
            let uniforms = Uniforms {
                resolution: output.pixels().map(|side| side as f32),
                mouse: output.mouse,
                time: wrapped_time(now - self.start),
                delta: (now - output.last).as_secs_f32(),
                frame: output.frames,
                date: local_date(),
            };
            let Some(target) = &mut output.target else {
                continue;
            };
            // The frame request must be in the same commit as the buffer. The present of
            // the target makes that commit.
            let surface = output.layer.wl_surface();
            surface.frame(qh, FrameCallbackData(surface.clone()));
            // The answer says if the compositor showed this frame. Not each compositor gives one.
            let _ = self.presentation.feedback(surface, qh);
            if target.draw(&uniforms).map_err(|e| e.to_string())? {
                output.frames = output.frames.wrapping_add(1);
                output.ready = false;
                output.stale = false;
            }
            output.deadline = match limit {
                Some(limit) => {
                    if output.pacer.fps() != limit {
                        output.pacer = Pacer::new(limit);
                    }
                    output.pacer.next_deadline(now)
                }
                None => {
                    let fps = uncovered.unwrap_or(output.fps).get();
                    now + PROBE.max(Duration::from_secs(1) / fps)
                }
            };
            output.last = now;
        }
        Ok(())
    }

    fn output_of(&mut self, surface: &wl_surface::WlSurface) -> Option<&mut Output> {
        self.outputs
            .iter_mut()
            .find(|output| output.layer.wl_surface() == surface)
    }
}

/// The outputs as the show changes them: the name, the target and the stale mark of each.
fn screens(outputs: &mut [Output]) -> impl Iterator<Item = (&str, Option<&mut Target>, &mut bool)> {
    outputs.iter_mut().map(|output| {
        let Output {
            name,
            target,
            stale,
            ..
        } = output;
        (name.as_str(), target.as_mut(), stale)
    })
}

impl CompositorHandler for App {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        factor: i32,
    ) {
        let Some(output) = self.output_of(surface) else {
            return;
        };
        let factor = factor.max(1);
        output.scale = factor as u32;
        output.stale = true;
        // With a viewport the buffer scale stays 1: the viewport gives the size.
        if output.viewport.is_none() {
            surface.set_buffer_scale(factor);
        }
        let pixels = output.pixels();
        if let Some(target) = &mut output.target {
            target.resize(pixels);
        }
    }

    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }

    fn frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        _: u32,
    ) {
        if let Some(output) = self.output_of(surface) {
            output.ready = true;
        }
    }

    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }

    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }

    fn new_output(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        wl_output: wl_output::WlOutput,
    ) {
        let surface = self.compositor.create_surface(qh);
        let layer = self.layer_shell.create_layer_surface(
            qh,
            surface,
            Layer::Background,
            Some("kabe"),
            Some(&wl_output),
        );
        layer.set_anchor(Anchor::all());
        // -1: cover the full output, and do not move for the bars of other clients.
        layer.set_exclusive_zone(-1);
        layer.commit();
        let viewport = self
            .viewporter
            .as_ref()
            .filter(|_| self.scale < FULL_SCALE)
            .map(|viewporter| viewporter.get_viewport(layer.wl_surface(), qh, Silent));
        let info = self.output_state.info(&wl_output);
        let name = info.and_then(|info| info.name).unwrap_or_default();
        let fps = self.show.fps(&name);
        let now = Instant::now();
        self.outputs.push(Output {
            target: None,
            layer,
            wl_output,
            size: [1; 2],
            scale: 1,
            percent: viewport.as_ref().map_or(FULL_SCALE, |_| self.scale),
            viewport,
            pacer: Pacer::new(fps),
            ready: false,
            deadline: now,
            last: now,
            created: now,
            frames: 0,
            name,
            fps,
            stale: true,
            misses: 0,
            paused: Paused::default(),
            mouse: [0.0; 2],
        });
    }

    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}

    fn output_destroyed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        wl_output: wl_output::WlOutput,
    ) {
        self.outputs.retain(|output| output.wl_output != wl_output);
    }
}

impl LayerShellHandler for App {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        self.outputs.retain(|output| &output.layer != layer);
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _: u32,
    ) {
        let Some(index) = self.outputs.iter().position(|o| &o.layer == layer) else {
            return;
        };
        let (width, height) = configure.new_size;
        self.outputs[index].size = [width.max(1), height.max(1)];
        // The area of the new size is read before the next frame.
        self.next_area = Instant::now();
        self.outputs[index].stale = true;
        if let Some(viewport) = &self.outputs[index].viewport {
            viewport.set_destination(width.max(1) as i32, height.max(1) as i32);
        }
        let pixels = self.outputs[index].pixels();
        if let Some(target) = &mut self.outputs[index].target {
            target.resize(pixels);
            return;
        }
        match self.target(layer, pixels, &self.outputs[index].name) {
            Ok(target) => {
                self.outputs[index].target = Some(target);
                self.outputs[index].ready = true;
            }
            Err(error) => {
                self.error.get_or_insert(error);
            }
        }
    }
}

impl SeatHandler for App {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat_state
    }

    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}

    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Pointer && self.pointer.is_none() {
            let cursor = self.compositor.create_surface(qh);
            self.pointer = self
                .seat_state
                .get_pointer_with_theme::<_, ()>(
                    qh,
                    &seat,
                    self.shm.wl_shm(),
                    cursor,
                    ThemeSpec::default(),
                )
                .ok();
        }
    }

    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Pointer {
            self.pointer = None;
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl PointerHandler for App {
    fn pointer_frame(
        &mut self,
        conn: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        for event in events {
            match event.kind {
                PointerEventKind::Leave { .. } => continue,
                // Without this the cursor keeps the picture of the window that it left.
                PointerEventKind::Enter { .. } => {
                    if let Some(pointer) = &self.pointer {
                        let _ = pointer.set_cursor(conn, CursorIcon::Default);
                    }
                }
                _ => {}
            }
            if let Some(output) = self.output_of(&event.surface) {
                let [size, pixels] = [output.size, output.pixels()].map(|s| s.map(f64::from));
                output.mouse = [
                    (event.position.0 * pixels[0] / size[0]) as f32,
                    (event.position.1 * pixels[1] / size[1]) as f32,
                ];
            }
        }
    }
}

impl PresentationTimeHandler for App {
    fn presentation_time_state(&mut self) -> &mut PresentationTimeState {
        &mut self.presentation
    }

    fn presented(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wp_presentation_feedback::WpPresentationFeedback,
        surface: &wl_surface::WlSurface,
        _: Vec<wl_output::WlOutput>,
        _: PresentTime,
        _: u32,
        _: u64,
        _: WEnum<wp_presentation_feedback::Kind>,
    ) {
        if let Some(output) = self.output_of(surface) {
            // A covered output shows again, so its next frame does not wait.
            if output.misses >= COVERED_AFTER {
                output.deadline = Instant::now();
            }
            output.misses = 0;
        }
    }

    fn discarded(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wp_presentation_feedback::WpPresentationFeedback,
        surface: &wl_surface::WlSurface,
    ) {
        if let Some(output) = self.output_of(surface) {
            output.misses = output.misses.saturating_add(1);
        }
    }
}

impl ShmHandler for App {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for App {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState, SeatState];
}

delegate_registry!(App);
delegate_dispatch2!(App);

/// The edges that the bars of Hyprland keep on each output, by the name of the output: left,
/// top, right and bottom in surface units. It is empty on another compositor.
fn hyprland_reserved() -> Vec<(String, [f32; 4])> {
    let (Some(runtime), Some(instance)) = (
        std::env::var_os("XDG_RUNTIME_DIR"),
        std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE"),
    ) else {
        return Vec::new();
    };
    let path = Path::new(&runtime)
        .join("hypr")
        .join(instance)
        .join(".socket.sock");
    let Ok(mut socket) = UnixStream::connect(path) else {
        return Vec::new();
    };
    let _ = socket.set_read_timeout(Some(Duration::from_millis(200)));
    let mut answer = String::new();
    if socket.write_all(b"monitors").is_err() || socket.read_to_string(&mut answer).is_err() {
        return Vec::new();
    }
    reserved(&answer)
}

/// The reserved edges in the answer of Hyprland to `monitors`.
fn reserved(answer: &str) -> Vec<(String, [f32; 4])> {
    let mut found = Vec::new();
    let mut name = None;
    for line in answer.lines() {
        if let Some(rest) = line.strip_prefix("Monitor ") {
            name = rest.split_whitespace().next();
        } else if let (Some(name), Some(numbers)) = (name, line.trim().strip_prefix("reserved:")) {
            let numbers = numbers.split_whitespace().map(str::parse);
            if let Ok(Ok(edges)) = numbers
                .collect::<Result<Vec<f32>, _>>()
                .map(<[f32; 4]>::try_from)
            {
                found.push((name.to_string(), edges));
            }
        }
    }
    found
}

/// Draws `source` on each output until `kabe restore` or `end`.
pub fn run(
    show: Show,
    rules: Rules,
    scale: NonZeroU32,
    end: Option<Instant>,
) -> Result<(), String> {
    let path = command::socket_path()?;
    if UnixStream::connect(&path).is_ok() {
        return Err("a run is active already: `kabe restore` ends it".to_string());
    }
    // A run that was stopped from outside leaves its socket file.
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(&path)
        .map_err(|e| format!("cannot listen on {}: {e}", path.display()))?;

    let conn = Connection::connect_to_env()
        .map_err(|e| format!("cannot connect to the Wayland compositor: {e}"))?;
    let (globals, events) = registry_queue_init(&conn).map_err(|e| e.to_string())?;
    let qh = events.handle();
    let compositor = CompositorState::bind(&globals, &qh).map_err(|e| e.to_string())?;
    let layer_shell = LayerShell::bind(&globals, &qh)
        .map_err(|_| "the compositor has no wlr-layer-shell protocol")?;
    let shm = Shm::bind(&globals, &qh).map_err(|e| e.to_string())?;
    let viewporter: Option<WpViewporter> = globals.bind(&qh, 1..=1, Silent).ok();
    if scale < FULL_SCALE && viewporter.is_none() {
        eprintln!("kabe: the compositor has no wp_viewporter, so the render scale is not used");
    }
    let display = NonNull::new(conn.backend().display_ptr().cast::<c_void>())
        .ok_or("the Wayland connection has no display handle")?;

    let (instance, adapter, device, queue) = kabe::render::open(wgpu::Backends::VULKAN)?;

    let mut event_loop: EventLoop<App> = EventLoop::try_new().map_err(|e| e.to_string())?;
    let mut app = App {
        registry: RegistryState::new(&globals),
        output_state: OutputState::new(&globals, &qh),
        seat_state: SeatState::new(&globals, &qh),
        presentation: PresentationTimeState::bind(&globals, &qh),
        shm,
        pointer: None,
        compositor,
        layer_shell,
        viewporter,
        scale,
        display,
        instance,
        adapter,
        device,
        queue,
        show,
        rules,
        on_battery: false,
        events: event_loop.handle(),
        watches_power: false,
        user_pause: false,
        next_area: Instant::now(),
        start: Instant::now(),
        outputs: Vec::new(),
        stop: false,
        error: None,
    };
    WaylandSource::new(conn.clone(), events)
        .insert(event_loop.handle())
        .map_err(|e| e.error.to_string())?;
    event_loop
        .handle()
        .insert_source(
            Generic::new(listener, Interest::READ, Mode::Level),
            |_, listener, app| {
                if let Ok((mut stream, _)) = listener.accept() {
                    let _ = stream.set_read_timeout(Some(Duration::from_millis(100)));
                    let mut line = String::new();
                    // A command is one short line. A run that only asks "is a run active"
                    // sends nothing.
                    let read = BufReader::new(&stream).take(4096).read_line(&mut line);
                    if read.is_ok() && !line.is_empty() {
                        let answer = match Command::parse(&line) {
                            Some(command) => app.command(command),
                            None => format!("{ERROR}unknown command\n"),
                        };
                        let _ = stream.write_all(answer.as_bytes());
                    }
                }
                Ok(PostAction::Continue)
            },
        )
        .map_err(|e| e.error.to_string())?;

    app.watch_power();

    loop {
        let now = Instant::now();
        if app.stop || end.is_some_and(|end| now >= end) {
            break;
        }
        app.draw(&qh, now)?;
        let holds = app.holds();
        let wake = app
            .outputs
            .iter()
            .filter(|output| output.ready && !(holds && !output.stale))
            .map(|output| output.deadline)
            .chain(end)
            .min();
        let wait = wake.map(|wake| wake.saturating_duration_since(Instant::now()));
        event_loop
            .dispatch(wait, &mut app)
            .map_err(|e| format!("lost the Wayland compositor: {e}"))?;
        if let Some(error) = app.error.take() {
            return Err(error);
        }
    }

    let now = Instant::now();
    for output in &app.outputs {
        let [width, height] = output.pixels();
        let seconds = (now - output.created).as_secs_f64();
        println!(
            "monitor {}: {width}x{height}, {} frames in {seconds:.1} s ({:.1} per second), \
             paused {:.1} s",
            output.name,
            output.frames,
            f64::from(output.frames) / seconds,
            output.paused.total(now).as_secs_f64()
        );
    }
    let _ = std::fs::remove_file(&path);
    Ok(())
}

/// Ends the run through its socket. It does not wait for the answer.
pub fn restore() -> Result<(), String> {
    let stop = Command::Stop.line().unwrap_or_default();
    let asked = UnixStream::connect(command::socket_path()?)
        .and_then(|mut stream| stream.write_all(stop.as_bytes()))
        .is_ok();
    println!("runs asked to end: {}", u8::from(asked));
    Ok(())
}

/// Says if the machine runs on battery power.
fn on_battery() -> bool {
    #[cfg(debug_assertions)]
    if let Some(supplies) = std::env::var_os("KABE_TEST_SUPPLIES") {
        return power::on_battery(Path::new(&supplies));
    }
    power::on_battery(Path::new(power::SUPPLIES))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reserved_edges_of_each_monitor_are_read() {
        let answer = "Monitor eDP-1 (ID 0):
	1920x1080@59.99700 at 0x0
	reserved: 0 35 0 0
            	scale: 1

Monitor DP-1 (ID 1):
	reserved: 0 0 0 48

            Monitor HEADLESS-2 (ID 2):
	reserved: 1 2
";
        let found = reserved(answer);
        assert_eq!(
            found,
            [
                ("eDP-1".to_string(), [0.0, 35.0, 0.0, 0.0]),
                ("DP-1".to_string(), [0.0, 0.0, 0.0, 48.0]),
            ]
        );
        assert!(reserved("").is_empty());
    }
}
