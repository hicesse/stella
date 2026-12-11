pub mod wayland_layer;
pub mod x11_overlay;

#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
pub enum PlatformEvent {
    ButtonDown { button: u8, root_x: i16, root_y: i16 },
    ButtonUp { button: u8, root_x: i16, root_y: i16 },
    PointerMove { root_x: i16, root_y: i16 },
    Quit,
}

pub trait PlatformSurface {
    fn backend_name(&self) -> &'static str;
    fn screen_size(&self) -> (u16, u16);
    fn set_position(&mut self, x: i16, y: i16) -> Result<(), String>;
    /// Pixels are premultiplied ARGB (`0xAARRGGBB`, little-endian BGRA bytes).
    fn present_argb(&mut self, width: u16, height: u16, argb_premul: &[u32]) -> Result<(), String>;
    fn set_input_rect(&mut self, x: i16, y: i16, width: u16, height: u16) -> Result<(), String>;
    fn poll_events(&mut self) -> Vec<PlatformEvent>;
}

/// Auto-detects the best display backend at runtime:
/// 1. Native Wayland `zwlr_layer_shell_v1` (Hyprland, Sway, River, KDE Plasma 6)
/// 2. X11 / XWayland `override-redirect` + 32-bit ARGB + `XFixes ShapeInput` (Xorg & GNOME Wayland)
pub fn create_surface(
    width: u16,
    height: u16,
    force_backend: Option<&str>,
) -> Result<Box<dyn PlatformSurface>, String> {
    if let Some(forced) = force_backend {
        return match forced {
            "wayland" => Ok(Box::new(wayland_layer::WaylandLayerSurface::new(width, height)?)),
            "x11" => Ok(Box::new(x11_overlay::X11OverlaySurface::new(width, height)?)),
            other => Err(format!("unknown backend '{other}' (expected 'wayland' or 'x11')")),
        };
    }

    if wayland_layer::probe_layer_shell() {
        match wayland_layer::WaylandLayerSurface::new(width, height) {
            Ok(surface) => return Ok(Box::new(surface)),
            Err(err) => eprintln!("[stella] wayland layer-shell init failed ({err}), falling back to X11/XWayland"),
        }
    }

    Ok(Box::new(x11_overlay::X11OverlaySurface::new(width, height)?))
}
