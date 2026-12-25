//! Affiche un niveau immobile avec une caméra libre.
//! C : collisions. P : cadrer le joueur. Origine : tout le niveau.
#[path = "../gpu.rs"]
#[allow(dead_code)]
mod gpu;

use gpu::Gpu;
use sdl3::event::Event;
use sdl3::keyboard::Scancode;
use std::error::Error;
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;
use xnb2png::level::{self, Level};

const CAPTURE: (u32, u32) = (1600, 900);

/// Caméra de départ : tout le niveau, ou un gros plan sur le joueur.
fn start(level: &Level, screen: (f32, f32), at_player: bool) -> level::Camera {
    match level.player.filter(|_| at_player) {
        // Environ 27 unités de haut à l'écran.
        Some(center) => level::Camera { center, zoom: screen.1 / (27.0 * level::UNIT) },
        None => level.fit(screen),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Erreur : {e}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut take = |flag: &str| args.iter().position(|a| a == flag).map(|i| args.remove(i)).is_some();
    let mut collisions = take("--collisions");
    let at_player = take("--player");
    if args.len() != 2 && !(args.len() == 4 && args[2] == "--capture") {
        return Err("usage : level <Content> <niveau> [--capture <sortie.png>] [--collisions] [--player]".into());
    }
    let level = Level::load(&PathBuf::from(&args[0]), &args[1])?;
    let [r, g, b, _] = level.color.map(f64::from);
    let background = wgpu::Color { r, g, b, a: 1.0 };
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    println!("{} textures ; non affichés : {:?}", level.textures.len(), level.skipped);
    let prepare = |adapter: &wgpu::Adapter, format| -> Result<Gpu, Box<dyn Error>> {
        let mut gpu = Gpu::new(adapter, format, &level.textures, wgpu::AddressMode::Repeat)?;
        gpu.background = background;
        gpu.set_level_color(level.color);
        Ok(gpu)
    };

    if args.len() == 4 {
        let adapter = pollster::block_on(instance.request_adapter(&Default::default()))?;
        let gpu = prepare(&adapter, wgpu::TextureFormat::Rgba8Unorm)?;
        let screen = (CAPTURE.0 as f32, CAPTURE.1 as f32);
        let quads = level.build(&start(&level, screen, at_player), screen, collisions);
        println!("{} éléments dessinés", quads.len());
        let mut enc = png::Encoder::new(fs::File::create(&args[3])?, CAPTURE.0, CAPTURE.1);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header()?.write_image_data(&gpu.capture(CAPTURE, &quads))?;
        return Ok(());
    }

    let sdl = sdl3::init()?;
    let window = sdl.video()?.window("Apotheon - niveau", 1280, 720).position_centered().resizable().high_pixel_density().build()?;
    // Sûr : la surface est déclarée après la fenêtre, donc détruite avant elle.
    let surface = unsafe { instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::from_display_and_window(&window, &window)?)? };
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        compatible_surface: Some(&surface),
        ..Default::default()
    }))?;
    let formats = surface.get_capabilities(&adapter).formats;
    let format = formats.iter().copied().find(|f| !f.has_srgb_suffix()).ok_or("pas de format non sRGB")?;
    let gpu = prepare(&adapter, format)?;

    let mut events = sdl.event_pump()?;
    let mut config: Option<wgpu::SurfaceConfiguration> = None;
    let mut camera: Option<level::Camera> = None;
    let mut follow = at_player;
    let mut last = Instant::now();
    'main: loop {
        for event in events.poll_iter() {
            match event {
                Event::Quit { .. } | Event::KeyDown { scancode: Some(Scancode::Escape), .. } => break 'main,
                Event::KeyDown { scancode: Some(Scancode::Home), .. } => (camera, follow) = (None, false),
                Event::KeyDown { scancode: Some(Scancode::P), repeat: false, .. } => (camera, follow) = (None, true),
                Event::KeyDown { scancode: Some(Scancode::C), repeat: false, .. } => collisions = !collisions,
                _ => {}
            }
        }
        let now = Instant::now();
        let dt = now.duration_since(last).as_secs_f32();
        last = now;

        let (width, height) = window.size_in_pixels();
        if width == 0 || height == 0 {
            std::thread::sleep(std::time::Duration::from_millis(50));
            continue;
        }
        let screen = (width as f32, height as f32);
        let view = camera.get_or_insert_with(|| start(&level, screen, follow));
        let keys = events.keyboard_state();
        let axis = |negative, positive| f32::from(i8::from(keys.is_scancode_pressed(positive)) - i8::from(keys.is_scancode_pressed(negative)));
        // Vitesse constante à l'écran, quel que soit le zoom.
        let step = 600.0 * dt / view.zoom;
        view.center.0 += axis(Scancode::Left, Scancode::Right) * step;
        view.center.1 += axis(Scancode::Up, Scancode::Down) * step;
        view.zoom = (view.zoom * 2.0_f32.powf(axis(Scancode::PageDown, Scancode::PageUp) * dt)).clamp(0.02, 8.0);

        if config.as_ref().is_none_or(|c| (c.width, c.height) != (width, height)) {
            let mut c = surface.get_default_config(&adapter, width, height).ok_or("surface non gérée")?;
            c.format = format;
            c.present_mode = wgpu::PresentMode::Fifo;
            surface.configure(&gpu.device, &c);
            config = Some(c);
        }
        let frame = match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
            _ => {
                std::thread::sleep(std::time::Duration::from_millis(16));
                config = None;
                continue;
            }
        };
        let quads = level.build(view, screen, collisions);
        gpu.draw(&frame.texture.create_view(&Default::default()), &quads);
        gpu.queue.present(frame);
    }
    Ok(())
}
