use x11rb::connection::Connection;
use x11rb::protocol::shape;
use x11rb::protocol::xfixes::{self, ConnectionExt as XFixesExt};
use x11rb::protocol::xproto::{
    ColormapAlloc, ConfigureWindowAux, ConnectionExt, CreateGCAux, CreateWindowAux, EventMask,
    ImageFormat, Rectangle, VisualClass, WindowClass,
};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;

use super::{PlatformEvent, PlatformSurface};

pub struct X11OverlaySurface {
    conn: RustConnection,
    win: u32,
    gc: u32,
    colormap: u32,
    depth: u8,
    screen_width: u16,
    screen_height: u16,
    has_xfixes: bool,
}

impl X11OverlaySurface {
    pub fn new(width: u16, height: u16) -> Result<Self, String> {
        let (conn, screen_num) = RustConnection::connect(None)
            .map_err(|e| format!("X11 connect failed (is DISPLAY set?): {e}"))?;
        let screen = &conn.setup().roots[screen_num];
        let screen_width = screen.width_in_pixels;
        let screen_height = screen.height_in_pixels;

        // Locate a 32-bit TrueColor ARGB visual for per-pixel alpha transparency.
        let visual = screen
            .allowed_depths
            .iter()
            .filter(|d| d.depth == 32)
            .flat_map(|d| d.visuals.iter())
            .find(|v| v.class == VisualClass::TRUE_COLOR)
            .map(|v| v.visual_id)
            .ok_or_else(|| "no 32-bit ARGB TrueColor visual available on X11 screen".to_string())?;
        let depth = 32u8;

        let colormap = conn
            .generate_id()
            .map_err(|e| format!("generate colormap id failed: {e}"))?;
        conn.create_colormap(ColormapAlloc::NONE, colormap, screen.root, visual)
            .map_err(|e| format!("create_colormap failed: {e}"))?;

        let win = conn
            .generate_id()
            .map_err(|e| format!("generate window id failed: {e}"))?;
        let attrs = CreateWindowAux::new()
            .background_pixel(0x0000_0000)
            .border_pixel(0x0000_0000)
            .colormap(colormap)
            .override_redirect(1)
            .event_mask(
                EventMask::BUTTON_PRESS
                    | EventMask::BUTTON_RELEASE
                    | EventMask::BUTTON1_MOTION
                    | EventMask::POINTER_MOTION
                    | EventMask::EXPOSURE,
            );
        conn.create_window(
            depth,
            win,
            screen.root,
            120,
            120,
            width,
            height,
            0,
            WindowClass::INPUT_OUTPUT,
            visual,
            &attrs,
        )
        .map_err(|e| format!("create_window failed: {e}"))?;

        let gc = conn
            .generate_id()
            .map_err(|e| format!("generate gc id failed: {e}"))?;
        conn.create_gc(gc, win, &CreateGCAux::new())
            .map_err(|e| format!("create_gc failed: {e}"))?;

        // Initialize XFixes for click-through input region masking.
        let has_xfixes = xfixes::query_version(&conn, 5, 0)
            .ok()
            .and_then(|c| c.reply().ok())
            .is_some();

        conn.map_window(win)
            .map_err(|e| format!("map_window failed: {e}"))?;
        conn.flush().map_err(|e| format!("X11 flush failed: {e}"))?;

        Ok(Self {
            conn,
            win,
            gc,
            colormap,
            depth,
            screen_width,
            screen_height,
            has_xfixes,
        })
    }
}

impl PlatformSurface for X11OverlaySurface {
    fn backend_name(&self) -> &'static str {
        if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            "xwayland-overlay"
        } else {
            "x11-overlay"
        }
    }

    fn screen_size(&self) -> (u16, u16) {
        (self.screen_width, self.screen_height)
    }

    fn set_position(&mut self, x: i16, y: i16) -> Result<(), String> {
        let aux = ConfigureWindowAux::new().x(x as i32).y(y as i32);
        self.conn
            .configure_window(self.win, &aux)
            .map_err(|e| format!("configure_window failed: {e}"))?;
        self.conn
            .flush()
            .map_err(|e| format!("X11 flush failed: {e}"))
    }

    fn present_argb(&mut self, width: u16, height: u16, argb_premul: &[u32]) -> Result<(), String> {
        let expected = (width as usize) * (height as usize);
        if argb_premul.len() != expected {
            return Err("pixel buffer size mismatch".to_string());
        }
        let mut bytes = Vec::with_capacity(expected * 4);
        for &px in argb_premul {
            bytes.extend_from_slice(&px.to_ne_bytes());
        }
        self.conn
            .put_image(
                ImageFormat::Z_PIXMAP,
                self.win,
                self.gc,
                width,
                height,
                0,
                0,
                0,
                self.depth,
                &bytes,
            )
            .map_err(|e| format!("put_image failed: {e}"))?;
        self.conn
            .flush()
            .map_err(|e| format!("X11 flush failed: {e}"))
    }

    fn set_input_rect(&mut self, x: i16, y: i16, width: u16, height: u16) -> Result<(), String> {
        if !self.has_xfixes {
            return Ok(());
        }
        let region = self
            .conn
            .generate_id()
            .map_err(|e| format!("generate xfixes region id failed: {e}"))?;
        let rect = Rectangle {
            x,
            y,
            width,
            height,
        };
        self.conn
            .xfixes_create_region(region, &[rect])
            .map_err(|e| format!("xfixes_create_region failed: {e}"))?;
        self.conn
            .xfixes_set_window_shape_region(self.win, shape::SK::INPUT, 0, 0, region)
            .map_err(|e| format!("xfixes_set_window_shape_region failed: {e}"))?;
        self.conn
            .xfixes_destroy_region(region)
            .map_err(|e| format!("xfixes_destroy_region failed: {e}"))?;
        self.conn
            .flush()
            .map_err(|e| format!("X11 flush failed: {e}"))
    }

    fn poll_events(&mut self) -> Vec<PlatformEvent> {
        let mut out = Vec::new();
        while let Ok(Some(ev)) = self.conn.poll_for_event() {
            match ev {
                Event::ButtonPress(bp) => out.push(PlatformEvent::ButtonDown {
                    button: bp.detail,
                    root_x: bp.root_x,
                    root_y: bp.root_y,
                }),
                Event::ButtonRelease(br) => out.push(PlatformEvent::ButtonUp {
                    button: br.detail,
                    root_x: br.root_x,
                    root_y: br.root_y,
                }),
                Event::MotionNotify(mn) => out.push(PlatformEvent::PointerMove {
                    root_x: mn.root_x,
                    root_y: mn.root_y,
                }),
                _ => {}
            }
        }
        out
    }
}

impl Drop for X11OverlaySurface {
    fn drop(&mut self) {
        let _ = self.conn.free_gc(self.gc);
        let _ = self.conn.destroy_window(self.win);
        let _ = self.conn.free_colormap(self.colormap);
        let _ = self.conn.flush();
    }
}
