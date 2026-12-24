//! Affiche un niveau immobile avec une caméra libre.
#[path = "../gpu.rs"]
#[allow(dead_code)]
mod gpu;

use gpu::Gpu;
use sdl3::event::Event;
use sdl3::keyboard::Scancode;
use std::collections::HashMap;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;
use xnb2png::character::find;
use xnb2png::{level, tdict, xnb};

const CAPTURE: (u32, u32) = (1600, 900);

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Erreur : {e}");
            ExitCode::FAILURE
        }
    }
}

fn read(content: &Path, relative: &str) -> Result<Vec<u8>, Box<dyn Error>> {
    let path = find(content, relative).ok_or_else(|| format!("introuvable dans {} : {relative}", content.display()))?;
    Ok(fs::read(path)?)
}

fn run() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() != 2 && !(args.len() == 4 && args[2] == "--capture") {
        return Err("usage : level <Content> <niveau> [--capture <sortie.png>]".into());
    }
    let content = PathBuf::from(&args[0]);
    let colors = level::brush_colors(std::str::from_utf8(&read(&content, "Settings/Colors.xml")?)?)?;
    let xml = String::from_utf8(read(&content, &format!("Levels/{}.xml", args[1]))?)?;
    let level = level::parse(&xml, &colors)?;
    let dict = tdict::read(&read(&content, "packed_brushes_dict.xnb")?)?;
    let atlas = xnb::read_texture(&read(&content, &format!("{}.xnb", dict.atlas))?)?;
    // Content/Brushes s'il est là ; sinon la texture est reconstruite depuis l'atlas.
    let mut images = Vec::new();
    let mut textures = HashMap::new();
    let mut from_atlas = 0;
    for brush in &level.brushes {
        let name = &brush.texture;
        if textures.contains_key(name) {
            continue;
        }
        let file = find(&content, &format!("Brushes/{name}.xnb")).and_then(|p| fs::read(p).ok());
        let image = match file.map(|data| xnb::read_texture(&data)) {
            Some(Ok(image)) => image,
            other => {
                if let Some(Err(e)) = other {
                    eprintln!("Brushes/{name}.xnb illisible : {e}");
                }
                let Some(image) = dict.entries.get(name).and_then(|b| level::untrim(&atlas, b)) else {
                    continue;
                };
                from_atlas += 1;
                image
            }
        };
        textures.insert(name.clone(), images.len());
        images.push(image);
    }
    println!("{} textures, dont {from_atlas} reconstruites depuis l'atlas", images.len());
    let [r, g, b, _] = level.color.map(f64::from);
    let background = wgpu::Color { r, g, b, a: 1.0 };
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    println!("{} brosses ; non affichés : {:?}", level.brushes.len(), level.skipped);

    if args.len() == 4 {
        let adapter = pollster::block_on(instance.request_adapter(&Default::default()))?;
        let mut gpu = Gpu::new(&adapter, wgpu::TextureFormat::Rgba8Unorm, &images, wgpu::AddressMode::Repeat)?;
        gpu.background = background;
        let screen = (CAPTURE.0 as f32, CAPTURE.1 as f32);
        let (quads, missing) = level.build(&textures, &images, &level.fit(&textures, screen), screen);
        println!("{} dessinées, {missing} brosses sans texture", quads.len());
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
    let mut gpu = Gpu::new(&adapter, format, &images, wgpu::AddressMode::Repeat)?;
    gpu.background = background;

    let mut events = sdl.event_pump()?;
    let mut config: Option<wgpu::SurfaceConfiguration> = None;
    let mut camera: Option<level::Camera> = None;
    let mut last = Instant::now();
    'main: loop {
        for event in events.poll_iter() {
            match event {
                Event::Quit { .. } | Event::KeyDown { scancode: Some(Scancode::Escape), .. } => break 'main,
                Event::KeyDown { scancode: Some(Scancode::Home), .. } => camera = None,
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
        let view = camera.get_or_insert_with(|| level.fit(&textures, screen));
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
        let (quads, _) = level.build(&textures, &images, view, screen);
        gpu.draw(&frame.texture.create_view(&Default::default()), &quads);
        gpu.queue.present(frame);
    }
    Ok(())
}
