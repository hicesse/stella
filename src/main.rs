mod platform;

use std::fs;
use std::thread;
use std::time::{Duration, Instant};

use platform::{PlatformEvent, create_surface};

const CANVAS_SIZE: u16 = 128;

fn read_vm_rss_kb() -> Option<u64> {
    let content = fs::read_to_string("/proc/self/status").ok()?;
    for line in content.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:") {
            let num = rest.split_whitespace().next()?;
            return num.parse::<u64>().ok();
        }
    }
    None
}

/// Renders a procedural glowing star sprite (premultiplied ARGB) for Phase 0 verification.
fn render_stella_orb(buf: &mut [u32], size: u16, phase: f32) {
    let s = size as usize;
    let cx = (size as f32) * 0.5;
    let cy = (size as f32) * 0.5;
    let pulse = 1.0 + 0.08 * phase.sin();

    for y in 0..s {
        for x in 0..s {
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            let dist = (dx * dx + dy * dy).sqrt();
            let angle = dy.atan2(dx);

            // Soft 4-point star glow radius
            let star_boost = 1.0 + 0.28 * (4.0 * angle + phase * 0.6).cos().abs().powf(3.0);
            let norm = dist / (34.0 * pulse * star_boost);

            let (a, r, g, b) = if norm < 0.42 {
                // Bright warm-white core
                (245u32, 240u32, 250u32, 255u32)
            } else if norm < 1.0 {
                // Smooth cyan-indigo aura falloff
                let t = 1.0 - ((norm - 0.42) / 0.58);
                let alpha = (t * t * 210.0) as u32;
                let r = (120.0 + 115.0 * t) as u32;
                let g = (210.0 + 40.0 * t) as u32;
                let b = 255u32;
                (alpha, r, g, b)
            } else {
                (0, 0, 0, 0)
            };

            // Premultiply RGB by alpha for ARGB32 compositing
            let pr = (r * a) / 255;
            let pg = (g * a) / 255;
            let pb = (b * a) / 255;
            buf[y * s + x] = (a << 24) | (pr << 16) | (pg << 8) | pb;
        }
    }
}

fn parse_args() -> (Option<f32>, Option<String>) {
    let mut demo_secs = None;
    let mut force_backend = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--demo-seconds" => {
                if let Some(v) = args.next() {
                    demo_secs = v.parse::<f32>().ok();
                }
            }
            "--backend" => {
                force_backend = args.next();
            }
            "--help" | "-h" => {
                println!(
                    "stella (Phase 0 display spike)\n\
                     Usage: stella [--demo-seconds N] [--backend wayland|x11]\n\
                     Controls: Left-drag to move, Right-click to quit."
                );
                std::process::exit(0);
            }
            _ => {}
        }
    }
    (demo_secs, force_backend)
}

fn main() {
    let (demo_secs, force_backend) = parse_args();

    let mut surface = match create_surface(CANVAS_SIZE, CANVAS_SIZE, force_backend.as_deref()) {
        Ok(s) => s,
        Err(err) => {
            eprintln!("[stella] fatal: {err}");
            std::process::exit(1);
        }
    };

    let (sw, sh) = surface.screen_size();
    println!(
        "[stella] Phase 0 started | backend={} | screen={}x{}",
        surface.backend_name(),
        sw,
        sh
    );

    // Clickable hitbox covers only the central 68x68 star core; surrounding aura is click-through.
    if let Err(err) = surface.set_input_rect(30, 30, 68, 68) {
        eprintln!("[stella] warning: set_input_rect failed: {err}");
    }

    let mut pixels = vec![0u32; (CANVAS_SIZE as usize) * (CANVAS_SIZE as usize)];
    let start = Instant::now();
    let frame_budget = Duration::from_millis(33); // ~30 FPS

    let mut pos_x = (sw as f32 * 0.25).min((sw.saturating_sub(CANVAS_SIZE)) as f32);
    let mut pos_y = (sh as f32 * 0.25).min((sh.saturating_sub(CANVAS_SIZE)) as f32);
    let mut dragging = false;
    let mut drag_offset_x: f32 = 0.0;
    let mut drag_offset_y: f32 = 0.0;
    let mut frames: u64 = 0;

    loop {
        let tick_start = Instant::now();
        let elapsed = start.elapsed().as_secs_f32();

        if let Some(limit) = demo_secs {
            if elapsed >= limit {
                break;
            }
        }

        for ev in surface.poll_events() {
            match ev {
                PlatformEvent::Quit => return,
                PlatformEvent::ButtonDown {
                    button: 3,
                    ..
                } => {
                    println!("[stella] right-click received, exiting cleanly");
                    return;
                }
                PlatformEvent::ButtonDown {
                    button: 1,
                    root_x,
                    root_y,
                } => {
                    dragging = true;
                    drag_offset_x = root_x as f32 - pos_x;
                    drag_offset_y = root_y as f32 - pos_y;
                }
                PlatformEvent::ButtonUp { button: 1, .. } => {
                    dragging = false;
                }
                PlatformEvent::PointerMove { root_x, root_y } if dragging => {
                    pos_x = root_x as f32 - drag_offset_x;
                    pos_y = root_y as f32 - drag_offset_y;
                }
                _ => {}
            }
        }

        if !dragging {
            // Smooth gentle figure-8 flight path inside screen bounds
            let margin = 48.0;
            let cx = (sw as f32 - CANVAS_SIZE as f32) * 0.5;
            let cy = (sh as f32 - CANVAS_SIZE as f32) * 0.42;
            let rx = ((sw as f32) * 0.26).max(60.0);
            let ry = ((sh as f32) * 0.16).max(40.0);
            pos_x = (cx + rx * (elapsed * 1.1).sin()).clamp(margin, sw as f32 - CANVAS_SIZE as f32 - margin);
            pos_y = (cy + ry * (elapsed * 2.2).sin()).clamp(margin, sh as f32 - CANVAS_SIZE as f32 - margin);
        }

        render_stella_orb(&mut pixels, CANVAS_SIZE, elapsed * 3.0);
        if let Err(err) = surface.present_argb(CANVAS_SIZE, CANVAS_SIZE, &pixels) {
            eprintln!("[stella] present_argb error: {err}");
            break;
        }
        if let Err(err) = surface.set_position(pos_x.round() as i16, pos_y.round() as i16) {
            eprintln!("[stella] set_position error: {err}");
            break;
        }

        frames += 1;
        let used = tick_start.elapsed();
        if used < frame_budget {
            thread::sleep(frame_budget - used);
        }
    }

    let rss_str = read_vm_rss_kb()
        .map(|kb| format!("{:.2} MB ({kb} kB)", kb as f64 / 1024.0))
        .unwrap_or_else(|| "unknown".to_string());
    println!(
        "[stella] Phase 0 complete | frames={frames} | elapsed={:.2}s | VmRSS={rss_str}",
        start.elapsed().as_secs_f32()
    );
}
