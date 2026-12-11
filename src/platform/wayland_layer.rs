use std::fs::{File, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::os::fd::AsFd;
use std::time::{SystemTime, UNIX_EPOCH};

use wayland_client::protocol::{
    wl_buffer, wl_compositor, wl_output, wl_pointer, wl_region, wl_registry, wl_seat, wl_shm,
    wl_shm_pool, wl_surface,
};
use wayland_client::{Connection, Dispatch, EventQueue, QueueHandle, WEnum};
use wayland_protocols_wlr::layer_shell::v1::client::{zwlr_layer_shell_v1, zwlr_layer_surface_v1};

use super::{PlatformEvent, PlatformSurface};

#[derive(Default)]
struct ProbeState {
    has_layer_shell: bool,
}

impl Dispatch<wl_registry::WlRegistry, ()> for ProbeState {
    fn event(
        state: &mut Self,
        _proxy: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global { interface, .. } = event {
            if interface == "zwlr_layer_shell_v1" {
                state.has_layer_shell = true;
            }
        }
    }
}

/// Checks whether the active Wayland compositor exposes `zwlr_layer_shell_v1`.
pub fn probe_layer_shell() -> bool {
    let Ok(conn) = Connection::connect_to_env() else {
        return false;
    };
    let display = conn.display();
    let mut queue = conn.new_event_queue();
    let qh = queue.handle();
    let _registry = display.get_registry(&qh, ());
    let mut state = ProbeState::default();
    if queue.roundtrip(&mut state).is_err() {
        return false;
    }
    state.has_layer_shell
}

struct WaylandState {
    compositor: Option<wl_compositor::WlCompositor>,
    shm: Option<wl_shm::WlShm>,
    layer_shell: Option<zwlr_layer_shell_v1::ZwlrLayerShellV1>,
    seat: Option<wl_seat::WlSeat>,
    pointer: Option<wl_pointer::WlPointer>,
    output_width: u16,
    output_height: u16,
    configured: bool,
    pos_x: i16,
    pos_y: i16,
    pointer_x: i16,
    pointer_y: i16,
    events: Vec<PlatformEvent>,
}

impl WaylandState {
    fn new() -> Self {
        Self {
            compositor: None,
            shm: None,
            layer_shell: None,
            seat: None,
            pointer: None,
            output_width: 1920,
            output_height: 1080,
            configured: false,
            pos_x: 0,
            pos_y: 0,
            pointer_x: 0,
            pointer_y: 0,
            events: Vec::new(),
        }
    }
}

impl Dispatch<wl_registry::WlRegistry, ()> for WaylandState {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _data: &(),
        _conn: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        {
            match interface.as_str() {
                "wl_compositor" => {
                    state.compositor = Some(registry.bind(name, version.min(4), qh, ()));
                }
                "wl_shm" => {
                    state.shm = Some(registry.bind(name, version.min(1), qh, ()));
                }
                "zwlr_layer_shell_v1" => {
                    state.layer_shell = Some(registry.bind(name, version.min(4), qh, ()));
                }
                "wl_seat" => {
                    state.seat = Some(registry.bind(name, version.min(5), qh, ()));
                }
                "wl_output" => {
                    let _output: wl_output::WlOutput = registry.bind(name, version.min(2), qh, ());
                }
                _ => {}
            }
        }
    }
}

impl Dispatch<wl_output::WlOutput, ()> for WaylandState {
    fn event(
        state: &mut Self,
        _proxy: &wl_output::WlOutput,
        event: wl_output::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        if let wl_output::Event::Mode {
            flags,
            width,
            height,
            ..
        } = event
        {
            if let WEnum::Value(mode_flags) = flags {
                if mode_flags.contains(wl_output::Mode::Current) && width > 0 && height > 0 {
                    state.output_width = width as u16;
                    state.output_height = height as u16;
                }
            }
        }
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for WaylandState {
    fn event(
        state: &mut Self,
        seat: &wl_seat::WlSeat,
        event: wl_seat::Event,
        _data: &(),
        _conn: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(caps),
        } = event
        {
            if caps.contains(wl_seat::Capability::Pointer) && state.pointer.is_none() {
                state.pointer = Some(seat.get_pointer(qh, ()));
            }
        }
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for WaylandState {
    fn event(
        state: &mut Self,
        _proxy: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        match event {
            wl_pointer::Event::Motion {
                surface_x,
                surface_y,
                ..
            } => {
                state.pointer_x = state.pos_x.saturating_add(surface_x as i16);
                state.pointer_y = state.pos_y.saturating_add(surface_y as i16);
                state.events.push(PlatformEvent::PointerMove {
                    root_x: state.pointer_x,
                    root_y: state.pointer_y,
                });
            }
            wl_pointer::Event::Button {
                button,
                state: WEnum::Value(btn_state),
                ..
            } => {
                // Linux input codes: BTN_LEFT=272 -> 1, BTN_RIGHT=273 -> 3
                let mapped = match button {
                    272 => 1,
                    273 => 3,
                    274 => 2,
                    _ => 0,
                };
                if mapped != 0 {
                    match btn_state {
                        wl_pointer::ButtonState::Pressed => {
                            state.events.push(PlatformEvent::ButtonDown {
                                button: mapped,
                                root_x: state.pointer_x,
                                root_y: state.pointer_y,
                            });
                        }
                        wl_pointer::ButtonState::Released => {
                            state.events.push(PlatformEvent::ButtonUp {
                                button: mapped,
                                root_x: state.pointer_x,
                                root_y: state.pointer_y,
                            });
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<zwlr_layer_surface_v1::ZwlrLayerSurfaceV1, ()> for WaylandState {
    fn event(
        state: &mut Self,
        layer_surface: &zwlr_layer_surface_v1::ZwlrLayerSurfaceV1,
        event: zwlr_layer_surface_v1::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_layer_surface_v1::Event::Configure { serial, .. } => {
                layer_surface.ack_configure(serial);
                state.configured = true;
            }
            zwlr_layer_surface_v1::Event::Closed => {
                state.events.push(PlatformEvent::Quit);
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_compositor::WlCompositor, ()> for WaylandState {
    fn event(
        _: &mut Self,
        _: &wl_compositor::WlCompositor,
        _: wl_compositor::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_surface::WlSurface, ()> for WaylandState {
    fn event(
        _: &mut Self,
        _: &wl_surface::WlSurface,
        _: wl_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_region::WlRegion, ()> for WaylandState {
    fn event(
        _: &mut Self,
        _: &wl_region::WlRegion,
        _: wl_region::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_shm::WlShm, ()> for WaylandState {
    fn event(
        _: &mut Self,
        _: &wl_shm::WlShm,
        _: wl_shm::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_shm_pool::WlShmPool, ()> for WaylandState {
    fn event(
        _: &mut Self,
        _: &wl_shm_pool::WlShmPool,
        _: wl_shm_pool::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_buffer::WlBuffer, ()> for WaylandState {
    fn event(
        _: &mut Self,
        _: &wl_buffer::WlBuffer,
        _: wl_buffer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<zwlr_layer_shell_v1::ZwlrLayerShellV1, ()> for WaylandState {
    fn event(
        _: &mut Self,
        _: &zwlr_layer_shell_v1::ZwlrLayerShellV1,
        _: zwlr_layer_shell_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

pub struct WaylandLayerSurface {
    conn: Connection,
    queue: EventQueue<WaylandState>,
    state: WaylandState,
    surface: wl_surface::WlSurface,
    layer_surface: zwlr_layer_surface_v1::ZwlrLayerSurfaceV1,
    shm_file: File,
    _pool: wl_shm_pool::WlShmPool,
    buffer: wl_buffer::WlBuffer,
    width: u16,
    height: u16,
}

fn create_shm_file(size: usize) -> Result<File, String> {
    let dir = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".to_string());
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let path = format!("{dir}/stella-shm-{}-{nonce}", std::process::id());
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|e| format!("failed to create shm backing file: {e}"))?;
    let _ = std::fs::remove_file(&path);
    file.set_len(size as u64)
        .map_err(|e| format!("failed to size shm file: {e}"))?;
    Ok(file)
}

impl WaylandLayerSurface {
    pub fn new(width: u16, height: u16) -> Result<Self, String> {
        let conn = Connection::connect_to_env()
            .map_err(|e| format!("wayland connect_to_env failed: {e}"))?;
        let display = conn.display();
        let mut queue = conn.new_event_queue();
        let qh = queue.handle();
        let _registry = display.get_registry(&qh, ());

        let mut state = WaylandState::new();
        queue
            .roundtrip(&mut state)
            .map_err(|e| format!("wayland initial roundtrip failed: {e}"))?;
        queue
            .roundtrip(&mut state)
            .map_err(|e| format!("wayland output roundtrip failed: {e}"))?;

        let compositor = state
            .compositor
            .clone()
            .ok_or_else(|| "missing wl_compositor".to_string())?;
        let shm = state
            .shm
            .clone()
            .ok_or_else(|| "missing wl_shm".to_string())?;
        let layer_shell = state
            .layer_shell
            .clone()
            .ok_or_else(|| "compositor does not expose zwlr_layer_shell_v1".to_string())?;

        let surface = compositor.create_surface(&qh, ());
        let layer_surface = layer_shell.get_layer_surface(
            &surface,
            None,
            zwlr_layer_shell_v1::Layer::Overlay,
            "stella".to_string(),
            &qh,
            (),
        );
        layer_surface.set_size(width as u32, height as u32);
        layer_surface.set_anchor(
            zwlr_layer_surface_v1::Anchor::Top | zwlr_layer_surface_v1::Anchor::Left,
        );
        layer_surface.set_exclusive_zone(-1);
        layer_surface.set_keyboard_interactivity(
            zwlr_layer_surface_v1::KeyboardInteractivity::None,
        );
        surface.commit();

        queue
            .roundtrip(&mut state)
            .map_err(|e| format!("wayland configure roundtrip failed: {e}"))?;

        let stride = (width as usize) * 4;
        let size = stride * (height as usize);
        let shm_file = create_shm_file(size)?;
        let pool = shm.create_pool(shm_file.as_fd(), size as i32, &qh, ());
        let buffer = pool.create_buffer(
            0,
            width as i32,
            height as i32,
            stride as i32,
            wl_shm::Format::Argb8888,
            &qh,
            (),
        );

        Ok(Self {
            conn,
            queue,
            state,
            surface,
            layer_surface,
            shm_file,
            _pool: pool,
            buffer,
            width,
            height,
        })
    }
}

impl PlatformSurface for WaylandLayerSurface {
    fn backend_name(&self) -> &'static str {
        "wayland-layer-shell"
    }

    fn screen_size(&self) -> (u16, u16) {
        (self.state.output_width, self.state.output_height)
    }

    fn set_position(&mut self, x: i16, y: i16) -> Result<(), String> {
        self.state.pos_x = x;
        self.state.pos_y = y;
        self.layer_surface.set_margin(y as i32, 0, 0, x as i32);
        self.surface.commit();
        self.conn
            .flush()
            .map_err(|e| format!("wayland flush failed: {e}"))
    }

    fn present_argb(&mut self, width: u16, height: u16, argb_premul: &[u32]) -> Result<(), String> {
        if width != self.width || height != self.height {
            return Err("dynamic surface resize not yet implemented in Phase 0".to_string());
        }
        let expected = (width as usize) * (height as usize);
        if argb_premul.len() != expected {
            return Err("pixel buffer size mismatch".to_string());
        }
        let mut bytes = Vec::with_capacity(expected * 4);
        for &px in argb_premul {
            bytes.extend_from_slice(&px.to_ne_bytes());
        }
        self.shm_file
            .seek(SeekFrom::Start(0))
            .and_then(|_| self.shm_file.write_all(&bytes))
            .map_err(|e| format!("failed to write shm pixels: {e}"))?;

        self.surface.attach(Some(&self.buffer), 0, 0);
        self.surface
            .damage_buffer(0, 0, width as i32, height as i32);
        self.surface.commit();
        self.conn
            .flush()
            .map_err(|e| format!("wayland flush failed: {e}"))
    }

    fn set_input_rect(&mut self, x: i16, y: i16, width: u16, height: u16) -> Result<(), String> {
        if let Some(compositor) = &self.state.compositor {
            let qh = self.queue.handle();
            let region = compositor.create_region(&qh, ());
            region.add(x as i32, y as i32, width as i32, height as i32);
            self.surface.set_input_region(Some(&region));
            self.surface.commit();
            region.destroy();
            self.conn
                .flush()
                .map_err(|e| format!("wayland flush failed: {e}"))?;
        }
        Ok(())
    }

    fn poll_events(&mut self) -> Vec<PlatformEvent> {
        let _ = self.queue.dispatch_pending(&mut self.state);
        if let Some(guard) = self.conn.prepare_read() {
            let _ = guard.read();
        }
        let _ = self.queue.dispatch_pending(&mut self.state);
        std::mem::take(&mut self.state.events)
    }
}
