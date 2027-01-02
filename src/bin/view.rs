//! Fenêtre interactive : flèches pour marcher, Maj pour courir, Tab pour changer
//! d'apparence, Espace pour lever le bouclier, Échap pour quitter.
#[path = "../gpu.rs"]
#[allow(dead_code)]
mod gpu;

use gpu::Gpu;
use sdl3::event::Event;
use sdl3::keyboard::Scancode;
use std::error::Error;
use std::fs;
use std::path::PathBuf;
use std::time::Instant;
use xnb2png::player::{Overlay, Player};
use xnb2png::{anim, character, skin, tdict};
use xnb2png::scene::{self, Assets, Frame, View};

const ZOOM: f32 = 2.5;
/// Durée des transitions marche, course et arrêt dans Human.cs.
const TRANSITION: f32 = 0.1;
/// Retour du haut du corps, HumanAnimationRemoveBlended.
const BLEND_RELEASE: f32 = 0.5;
const NAMES: [&str; 4] = ["base-stand", "walk", "run", "torso-shield-block"];
const SHIELD: usize = 3;

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Erreur : {e}");
            std::process::ExitCode::FAILURE
        }
    }
}

/// Remplace « <Content> <fiche> » par les chemins qu'on trouve dans Content.
fn expand_short_form(args: &mut Vec<String>) -> Result<(), Box<dyn Error>> {
    let content = PathBuf::from(&args[0]);
    let locate = |choices: &[&str]| {
        choices
            .iter()
            .find_map(|c| character::find(&content, c))
            .and_then(|p| p.into_os_string().into_string().ok())
            .ok_or_else(|| format!("introuvable dans {} : {}", content.display(), choices.join(" ou ")))
    };
    let human = locate(&["Animation/Human", "Animations/Human", "Human"])?;
    let dictionary = locate(&["tdict_packed_human_dict.xnb"])?;
    let (folder, name) = (args[0].clone(), args[1].clone());
    args.splice(0..2, [human, dictionary, "--character".to_string(), folder, name]);
    Ok(())
}

fn run() -> Result<(), Box<dyn Error>> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // Option : --skins <dossier ou fichier XML>.
    let mut skin_path = None;
    if let Some(i) = args.iter().position(|a| a == "--skins") {
        if i + 1 >= args.len() {
            return Err("--skins attend un dossier ou un fichier".into());
        }
        skin_path = args.drain(i..i + 2).nth(1).map(PathBuf::from);
    }
    // Option : --color R,G,B (couleur du personnage).
    let mut color = None;
    if let Some(i) = args.iter().position(|a| a == "--color") {
        let text = args.get(i + 1).ok_or("--color attend R,G,B")?;
        let parts = text.split(',').map(str::parse).collect::<Result<Vec<u8>, _>>()?;
        color = Some(<[u8; 3]>::try_from(parts).map_err(|_| "--color attend trois valeurs")?);
        args.drain(i..i + 2);
    }
    let mut skin_files: Vec<PathBuf> = Vec::new();
    // Forme courte : view <Content> <fiche>.
    if args.len() >= 2 && !args[0].starts_with("--") && !args[1].starts_with("--") && !args[1].ends_with(".xnb") {
        expand_short_form(&mut args)?;
    }
    // Option : --character <dossier Content> <fiche>, par exemple « zeus/ma-fiche ».
    if let Some(i) = args.iter().position(|a| a == "--character") {
        if i + 2 >= args.len() {
            return Err("--character attend le dossier Content et le nom d'une fiche".into());
        }
        let mut taken = args.drain(i..i + 3).skip(1);
        let content = PathBuf::from(taken.next().unwrap());
        let name = taken.next().unwrap();
        let characters = character::find(&content, "Characters").ok_or_else(|| {
            let full = std::env::current_dir().map(|d| d.join(&content)).unwrap_or_else(|_| content.clone());
            format!(
                "dossier Characters introuvable dans {}\nDonnez après --character le chemin du dossier qui contient Characters, Skins et Settings.",
                full.display()
            )
        })?;
        let sheet = character::load(&characters, &name)?;
        // Seuls les humains sont gérés : les autres types ont leurs propres animations.
        if sheet.kind != "HUMAN" {
            return Err(format!("type {} pas encore géré", sheet.kind).into());
        }
        for file in &sheet.skins {
            let relative = format!("Skins/Human/{file}.xml");
            match character::find(&content, &relative) {
                Some(path) => skin_files.push(path),
                None => eprintln!("apparence introuvable : {relative}"),
            }
        }
        if skin_files.is_empty() {
            return Err("cette fiche n'a aucune apparence utilisable".into());
        }
        if color.is_none() {
            let named = character::find(&content, "Settings/Colors.xml")
                .and_then(|p| fs::read_to_string(p).ok())
                .and_then(|xml| character::player_color(&xml, &sheet.color));
            color = named;
            if color.is_none() && sheet.color != "Green" {
                eprintln!("couleur « {} » inconnue sans Settings/Colors.xml : couleurs d'origine", sheet.color);
            }
        }
        println!("{name} : apparences {:?}, couleur {}", sheet.skins, sheet.color);
    }
    if args.len() != 2 && !(args.len() == 6 && args[2] == "--capture") {
        return Err("usage : view <Content> <fiche>\n   ou : view <dossier_Human> <tdict.xnb> [--skins <chemin>] [--color R,G,B] [--character <Content> <fiche>] [--capture <animation> <temps> <sortie.png>]".into());
    }
    let human = PathBuf::from(&args[0]);
    let anims = NAMES
        .iter()
        .map(|n| {
            let mut a = anim::read(&fs::read(human.join(format!("{n}.xnb")))?)?;
            a.offset_hips(anim::HUMAN_HIP_OFFSET);
            Ok(a)
        })
        .collect::<Result<Vec<_>, Box<dyn Error>>>()?;
    // La première apparence est celle des animations, sans remplacement.
    let mut skins = vec![("Default (animation)".to_string(), skin::Skin::new())];
    let mut files = std::mem::take(&mut skin_files);
    if let Some(path) = skin_path {
        if path.is_dir() {
            for entry in fs::read_dir(&path)? {
                files.push(entry?.path());
            }
            files.sort();
        } else {
            files.push(path);
        }
    } else if !files.is_empty() {
        skins.clear(); // fiche de personnage : seulement ses apparences
    }
    if !files.is_empty() {
        let straight = anim::read(&fs::read(human.join("straight.xnb"))?)?;
        let dict = tdict::read(&fs::read(&args[1])?)?;
        if files.len() == 1 {
            skins.clear(); // un seul fichier : on l'affiche directement
        }
        files.retain(|f| f.extension().is_some_and(|e| e == "xml"));
        for file in files {
            let pairs = skin::parse(&fs::read_to_string(&file)?);
            let name = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            skins.push((name, skin::human(&pairs, &straight, &dict, false)));
        }
        if skins.is_empty() {
            return Err("aucune fiche XML".into());
        }
    }
    let extra: Vec<String> = skins.iter().flat_map(|s| s.1.values().cloned()).collect();
    let assets = Assets::load(&anims.iter().collect::<Vec<_>>(), &extra, args[1].as_ref(), &human.join("Default"))?;
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());

    if args.len() == 6 {
        let i = NAMES.iter().position(|n| *n == args[3]).ok_or("animation inconnue")?;
        let adapter = pollster::block_on(instance.request_adapter(&Default::default()))?;
        let gpu = Gpu::new(&adapter, wgpu::TextureFormat::Rgba8Unorm, &assets.images, wgpu::AddressMode::ClampToEdge)?;
        let view = View { size: (320.0, 320.0), zoom: 1.0, facing_left: false };
        let (k, poses) = anims[i].pose(args[4].parse()?);
        let items = scene::compose(&Frame { anim: &anims[i], k, poses }, None);
        gpu.set_character_color(color);
        let pixels = gpu.capture((320, 320), &scene::build(&items, &assets, &skins[0].1, &view), None, &[]);
        let mut enc = png::Encoder::new(fs::File::create(&args[5])?, 320, 320);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header()?.write_image_data(&pixels)?;
        return Ok(());
    }

    let sdl = sdl3::init()?;
    let window = sdl
        .video()?
        .window("Apotheon - personnage", 900, 700)
        .position_centered()
        .resizable()
        .high_pixel_density()
        .build()?;
    // Sûr : la surface est déclarée après la fenêtre, donc détruite avant elle.
    let surface = unsafe { instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::from_display_and_window(&window, &window)?)? };
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        compatible_surface: Some(&surface),
        ..Default::default()
    }))?;
    // Format non sRGB : XNA mélange les couleurs sans conversion.
    let formats = surface.get_capabilities(&adapter).formats;
    let format = formats.iter().copied().find(|f: &wgpu::TextureFormat| !f.has_srgb_suffix()).ok_or("pas de format non sRGB")?;
    let gpu = Gpu::new(&adapter, format, &assets.images, wgpu::AddressMode::ClampToEdge)?;
    gpu.set_character_color(color);

    let mut events = sdl.event_pump()?;
    let mut config: Option<wgpu::SurfaceConfiguration> = None;
    let mut facing_left = false;
    let mut player = Player::new(&anims, 0);
    let mut overlay: Option<Overlay> = None;
    let mut chosen = 0;
    let mut last = Instant::now();
    'main: loop {
        for event in events.poll_iter() {
            match event {
                Event::Quit { .. } | Event::KeyDown { scancode: Some(Scancode::Escape), .. } => break 'main,
                Event::KeyDown { scancode: Some(Scancode::Tab), repeat: false, .. } => {
                    chosen = (chosen + 1) % skins.len();
                    println!("apparence : {}", skins[chosen].0);
                }
                _ => {}
            }
        }
        let keys = events.keyboard_state();
        let pressed = |k| keys.is_scancode_pressed(k);
        let (left, right) = (pressed(Scancode::Left), pressed(Scancode::Right));
        let run = pressed(Scancode::LShift) || pressed(Scancode::RShift);
        let wanted = match (left != right, run) {
            (false, _) => 0,
            (true, false) => 1,
            (true, true) => 2,
        };
        if left != right {
            facing_left = left;
        }
        let now = Instant::now();
        let dt = now.duration_since(last).as_secs_f32();
        last = now;
        player.transition_to(wanted, TRANSITION);
        let (animation, k, local) = player.update(dt);
        if pressed(Scancode::Space) {
            match &mut overlay {
                Some(o) => o.request(SHIELD, TRANSITION),
                None => overlay = Some(Overlay::new(&player, SHIELD, TRANSITION)),
            }
        } else if let Some(o) = &mut overlay {
            o.release(BLEND_RELEASE);
        }
        let blend = overlay.as_mut().and_then(|o| o.update(dt, 1.0, (animation, k, &local)));
        if blend.is_none() {
            overlay = None;
        }

        let (width, height) = window.size_in_pixels();
        if width == 0 || height == 0 {
            std::thread::sleep(std::time::Duration::from_millis(50));
            continue;
        }
        if config.as_ref().is_none_or(|c| (c.width, c.height) != (width, height)) {
            let mut c = surface.get_default_config(&adapter, width, height).ok_or("surface non gérée")?;
            c.format = format;
            c.present_mode = wgpu::PresentMode::Fifo; // synchronisé avec l'écran
            surface.configure(&gpu.device, &c);
            config = Some(c);
        }
        let frame = match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
            _ => {
                // Surface masquée ou périmée : patienter puis reconfigurer.
                std::thread::sleep(std::time::Duration::from_millis(16));
                config = None;
                continue;
            }
        };
        let view = View { size: (width as f32, height as f32), zoom: ZOOM * window.display_scale(), facing_left };
        let target = frame.texture.create_view(&Default::default());
        let main = Frame { anim: animation, k, poses: animation.world(k, &local) };
        let blend = blend.map(|(anim, k, local)| Frame { anim, k, poses: anim.world(k, &local) });
        let items = scene::compose(&main, blend.as_ref());
        gpu.draw(&target, &scene::build(&items, &assets, &skins[chosen].1, &view));
        gpu.queue.present(frame);
    }
    Ok(())
}
