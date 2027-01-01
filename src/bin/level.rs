//! Affiche un niveau et, avec --play, permet de le parcourir.
//! C : collisions. P : cadrer le joueur. Origine : tout le niveau.
//! --play : flèches pour courir, Maj pour marcher, Espace pour sauter, Bas pour s'accroupir,
//! Haut et Bas pour escalader, Bas + Espace pour descendre d'une plateforme, E pour les portes et
//! L : éclairage. pour ramasser, J pour frapper (tenir puis relâcher), K pour lever le bouclier.
#[path = "../gpu.rs"]
#[allow(dead_code)]
mod gpu;

use gpu::Gpu;
use sdl3::event::Event;
use sdl3::keyboard::Scancode;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;
use xnb2png::actors::{Crowd, Hero};
use xnb2png::doors::{self, Leads};
use xnb2png::equipment::{Equipment, Slot};
use xnb2png::character::find;
use xnb2png::font::{self, Font};
use xnb2png::game::{Input, Play};
use xnb2png::level::{self, Camera, Level};
use xnb2png::physics::STEP;
use xnb2png::scene::{Mode, Vertex};
use xnb2png::xnb;

const CAPTURE: (u32, u32) = (1600, 900);

/// Un niveau chargé, avec son joueur à part pour pouvoir modifier les portes.
struct Scene {
    name: String,
    level: Level,
    hero: Option<Hero>,
    gear: Equipment,
    /// Police des info-bulles et indice de sa texture.
    font: Option<(Font, usize)>,
    /// Settings/Singleplayer.xml : nom affiché de chaque niveau.
    maps: Vec<(String, String)>,
    /// Content/UI/hud-overlay : le vignettage.
    overlay: Option<usize>,
}

impl Scene {
    /// `from` : niveau quitté et identifiant de la porte empruntée.
    /// `carried` : classes des objets portés, conservés d'un niveau à l'autre.
    fn load(content: &Path, name: &str, from: Option<(&str, &str)>, carried: &[String]) -> Result<Self, Box<dyn Error>> {
        let mut level = Level::load(content, name)?;
        let mut hero = level.hero.take();
        if let (Some(hero), Some((last, door))) = (&mut hero, from) {
            if let Some(position) = doors::arrival(&level.portals, last, door) {
                hero.spawn.position = position;
                hero.placed = true;
            }
        }
        println!("{name} : {} textures ; non affichés : {:?}", level.textures.len(), level.skipped);
        let mut gear = Equipment::default();
        for classfile in carried {
            if let Err(e) = gear.equip(content, classfile, &mut level.textures) {
                eprintln!("{e}");
            }
        }
        let maps = find(content, "Settings/Singleplayer.xml").and_then(|p| fs::read_to_string(p).ok()).map_or_else(Vec::new, |xml| map_names(&xml));
        let font = find(content, "dialogueFont.xnb").or_else(|| find(content, "font.xnb")).and_then(|p| fs::read(p).ok()).and_then(|data| match font::read(&data) {
            Ok((font, texture)) => {
                level.textures.push(texture);
                Some((font, level.textures.len() - 1))
            }
            Err(e) => {
                eprintln!("font.xnb : {e}");
                None
            }
        });
        let overlay = find(content, "UI/hud-overlay.xnb").and_then(|p| fs::read(p).ok()).and_then(|data| match xnb::read_texture(&data) {
            Ok(texture) => {
                level.textures.push(texture);
                Some(level.textures.len() - 1)
            }
            Err(e) => {
                eprintln!("UI/hud-overlay.xnb : {e}");
                None
            }
        });
        Ok(Scene { name: name.to_string(), level, hero, gear, font, maps, overlay })
    }

    fn show(&self, gpu: &mut Gpu) {
        let [r, g, b, _] = self.level.color.map(f64::from);
        gpu.background = wgpu::Color { r, g, b, a: 1.0 };
        gpu.set_level_color(self.level.color);
    }
}

/// Caméra de départ : tout le niveau, ou un gros plan sur le joueur.
fn start(level: &Level, hero: Option<&Hero>, screen: (f32, f32), at_player: bool) -> Camera {
    match hero.filter(|h| at_player && h.placed) {
        // Camera2D : zoom 1 sur un écran de 1080 lignes.
        Some(hero) => Camera { center: hero.spawn.position, zoom: screen.1 / 1080.0 },
        None => level.fit(screen),
    }
}

/// Ce que fait la touche d'action.
enum Action {
    None,
    Message(&'static str),
    Travel { to: String, door: String },
    /// Un objet a été ramassé : les textures ont changé.
    Equipped,
}

/// Couples (fichier, nom affiché) des <Map> de Singleplayer.xml.
fn map_names(xml: &str) -> Vec<(String, String)> {
    let field = |block: &str, tag: &str| Some(block.split_once(&format!("<{tag}>"))?.1.split_once('<')?.0.trim().to_string());
    xml.split("<Map>").skip(1).filter_map(|b| Some((field(b, "FileName")?, field(b, "Name")?))).collect()
}

/// Ce que ferait la touche d'action ici : texte de l'info-bulle et point désigné (pixels).
fn hint(scene: &Scene, position: (f32, f32), size: (f32, f32), carried: &[String]) -> Option<(String, (f32, f32))> {
    let level = &scene.level;
    if let Some((_, at)) = level.door_at(position, size) {
        return Some(("E  Open".to_string(), at));
    }
    let item = level.items.iter().find(|i| doors::overlaps(position, size, i.position, i.size) && !carried.contains(&i.classfile));
    if let Some(item) = item {
        let above = (item.position.0, item.position.1 - item.size.1 / 2.0 * level::UNIT);
        return Some((format!("E  Take {}", item.name), above));
    }
    let portal = level.portals.iter().find(|p| doors::overlaps(position, size, p.position, p.size))?;
    // Textes du jeu (ApotheonGame).
    let text = if portal.sealed {
        "Sealed".to_string()
    } else if portal.locked {
        "Locked".to_string()
    } else {
        match &portal.leads {
            Leads::Level(to) => {
                let name = scene.maps.iter().find(|(file, _)| file.eq_ignore_ascii_case(to)).map_or(to.as_str(), |m| &m.1);
                format!("E  Enter {name}")
            }
            Leads::Here => "E  Use Censer".to_string(),
        }
    };
    Some((text, (portal.position.0, portal.position.1 - portal.size.1 / 2.0 * level::UNIT)))
}

/// Vignettage du jeu, étiré sur tout l'écran.
fn vignette(image: usize) -> (usize, [Vertex; 6]) {
    let corner = |x: f32, y: f32| Vertex { position: [x * 2.0 - 1.0, 1.0 - y * 2.0], uv: [x, y], color: [1.0; 4], mode: Mode::Plain as u32 };
    let q = [corner(0.0, 0.0), corner(1.0, 0.0), corner(0.0, 1.0), corner(1.0, 1.0)];
    (image, [q[0], q[1], q[2], q[2], q[1], q[3]])
}

/// Ce qui passe après l'éclairage : FULLBRIGHT puis vignettage.
fn over(scene: &Scene, camera: &Camera, screen: (f32, f32)) -> Vec<(usize, [Vertex; 6])> {
    let mut quads = scene.level.fullbright(camera, screen);
    quads.extend(scene.overlay.map(vignette));
    quads
}

/// Ajoute l'info-bulle aux triangles de la scène.
fn add_bubble(quads: &mut Vec<(usize, [Vertex; 6])>, scene: &Scene, hint: Option<(String, (f32, f32))>, head: f32, camera: &Camera, screen: (f32, f32)) {
    let (Some((font, image)), Some((text, at))) = (&scene.font, hint) else { return };
    // Jamais devant le joueur : au plus bas, juste au-dessus de sa tête.
    let at = (at.0, at.1.min(head));
    let anchor = ((at.0 - camera.center.0) * camera.zoom + screen.0 / 2.0, (at.1 - camera.center.1) * camera.zoom + screen.1 / 2.0);
    let scale = (screen.1 / 720.0 * 1.25).max(1.0);
    quads.extend(font::bubble(font, &text, anchor, screen, scale, *image, scene.level.white));
}

/// Ramasse l'arme ou le bouclier que touche le joueur.
fn pick_up(content: &Path, scene: &mut Scene, position: (f32, f32), size: (f32, f32), carried: &mut Vec<String>) -> Option<Action> {
    let wearable = |classfile: &str| {
        let mut probe = Equipment::default();
        probe.equip(content, classfile, &mut Vec::new()).ok().filter(|s| *s != Slot::Ranged)
    };
    let item = scene.level.take_item(position, size, |i| wearable(&i.classfile).is_some() && !carried.contains(&i.classfile))?;
    let slot = wearable(&item.classfile)?;
    // Un seul objet par emplacement : le nouveau remplace l'ancien.
    carried.retain(|c| wearable(c) != Some(slot));
    carried.push(item.classfile.clone());
    match scene.gear.equip(content, &item.classfile, &mut scene.level.textures) {
        Ok(_) => Some(Action::Equipped),
        Err(e) => {
            eprintln!("{e}");
            Some(Action::None)
        }
    }
}

fn interact(content: &Path, scene: &mut Scene, play: &mut Play, size: (f32, f32), carried: &mut Vec<String>) -> Action {
    let position = play.position();
    if scene.level.open_door(position, size) {
        return Action::None;
    }
    if let Some(action) = pick_up(content, scene, position, size, carried) {
        return action;
    }
    let level = &mut scene.level;
    let Some(i) = level.portals.iter().position(|p| doors::overlaps(position, size, p.position, p.size)) else {
        return Action::None;
    };
    let portal = &level.portals[i];
    if portal.sealed {
        return Action::Message("La porte est scellée");
    }
    if portal.locked {
        return Action::Message("La porte est verrouillée (crochetage non géré)");
    }
    match &portal.leads {
        Leads::Level(to) => Action::Travel { to: to.clone(), door: portal.door_id.clone() },
        Leads::Here => {
            let other = level.portals.iter().enumerate().find(|(j, p)| *j != i && p.leads == Leads::Here && p.door_id == portal.door_id);
            if let Some((_, other)) = other {
                play.body.position = (other.position.0 / level::UNIT, other.position.1 / level::UNIT);
            }
            Action::None
        }
    }
}

struct Options {
    content: PathBuf,
    name: String,
    capture: Option<PathBuf>,
    collisions: bool,
    at_player: bool,
    playing: bool,
    /// « --script right:1,use:0.1 » : rejoué avant la capture, pour les vérifications.
    script: Option<String>,
    /// --weapon et --shield : classes de GameObjects portées au départ.
    carried: Vec<String>,
    lights: bool,
}

fn options() -> Result<Options, Box<dyn Error>> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut value = |flag: &str| {
        let i = args.iter().position(|a| a == flag)?;
        (i + 1 < args.len()).then(|| args.drain(i..i + 2).nth(1)).flatten()
    };
    let (capture, script) = (value("--capture").map(PathBuf::from), value("--script"));
    let carried = [value("--weapon"), value("--shield")].into_iter().flatten().collect();
    let mut take = |flag: &str| args.iter().position(|a| a == flag).map(|i| args.remove(i)).is_some();
    let (collisions, playing) = (take("--collisions"), take("--play"));
    let lights = !take("--no-light");
    let at_player = take("--player") || playing;
    let [content, name] = &args[..] else {
        return Err("usage : level <Content> <niveau> [--play] [--player] [--collisions] [--weapon <classe>] [--shield <classe>] [--capture <sortie.png>]".into());
    };
    Ok(Options { content: content.into(), name: name.clone(), capture, collisions, at_player, playing, script, carried, lights })
}

fn body_size(scene: &Scene) -> (f32, f32) {
    scene.hero.as_ref().map_or((3.5, 7.25), |h| h.spawn.size)
}

/// Indique au joueur ce qu'il porte.
fn arm(play: &mut Play, gear: &Equipment) {
    play.style.clone_from(&gear.style);
    (play.armed, play.shielded) = (gear.weapon.is_some(), gear.shield.is_some());
}

/// Rejoue « action:durée,... » (left, right, up, down, walk, jump, use, shield, attack, wait).
fn run_script(options: &Options, mut scene: Scene) -> Result<(Scene, Vec<xnb2png::actors::Fixed>, Option<(f32, f32)>), Box<dyn Error>> {
    let script = options.script.as_deref().unwrap_or("wait:1");
    let mut parts = script.split(',').peekable();
    let mut carried = options.carried.clone();
    loop {
        let size = body_size(&scene);
        let hero = scene.hero.take();
        let Some(mut play) = hero.as_ref().filter(|h| h.placed).and_then(Play::new) else {
            scene.hero = hero;
            return Ok((scene, vec![], None));
        };
        let mut travel = None;
        while let Some(part) = parts.next() {
            let (action, seconds) = part.split_once(':').ok_or("script : action:durée")?;
            for i in 0..(seconds.parse::<f32>()? / STEP).round() as usize {
                let input = Input {
                    left: action.contains("left"),
                    right: action.contains("right"),
                    up: action.contains("up"),
                    down: action.contains("down"),
                    walk: action.contains("walk"),
                    jump: action.contains("jump") && i == 0,
                    jump_held: action.contains("jump"),
                    shield: action.contains("shield"),
                    attack: action.contains("attack"),
                };
                arm(&mut play, &scene.gear);
                play.update(&scene.level.solids, input);
                scene.level.animate(STEP);
                play.draw(STEP, &scene.gear);
                if action == "use" && i == 0 {
                    match interact(&options.content, &mut scene, &mut play, size, &mut carried) {
                        Action::Equipped => println!("ramassé : {}", carried.join(", ")),
                        Action::Message(text) => println!("{text}"),
                        Action::Travel { to, door } => travel = Some((to, door)),
                        Action::None => {}
                    }
                }
                if travel.is_some() {
                    break;
                }
            }
            let p = play.body.position;
            println!("{part} -> x {:.2} y {:.2} sol {} mur {}", p.0, p.1, play.on_ground(), play.on_wall());
            if travel.is_some() {
                break;
            }
        }
        if let Some((to, door)) = travel {
            scene = Scene::load(&options.content, &to, Some((&scene.name, &door)), &carried)?;
            continue;
        }
        let mut drawn = play.draw(0.0, &scene.gear);
        if options.collisions {
            drawn.extend(play.outline(scene.level.white));
        }
        let position = play.position();
        // La caméra de capture a besoin du joueur.
        drop(play);
        scene.hero = hero;
        return Ok((scene, drawn, Some(position)));
    }
}

fn capture(options: &Options, path: &Path) -> Result<(), Box<dyn Error>> {
    let mut scene = Scene::load(&options.content, &options.name, None, &options.carried)?;
    let mut drawn = scene.hero.as_ref().filter(|h| h.placed).map_or_else(Vec::new, |h| h.standing(&scene.gear));
    let mut center = None;
    if options.playing {
        (scene, drawn, center) = run_script(options, scene)?;
    }
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&Default::default()))?;
    let mut gpu = Gpu::new(&adapter, wgpu::TextureFormat::Rgba8Unorm, &scene.level.textures, wgpu::AddressMode::Repeat)?;
    scene.show(&mut gpu);
    let screen = (CAPTURE.0 as f32, CAPTURE.1 as f32);
    let mut camera = start(&scene.level, scene.hero.as_ref(), screen, options.at_player);
    if let Some(center) = center {
        camera.center = center;
    }
    // Les autres personnages passent derrière le joueur.
    if let Some(hero) = &scene.hero {
        let mut all = Crowd::new(hero, &scene.level.npcs).draw(0.0, &scene.level.npcs);
        all.append(&mut drawn);
        drawn = all;
    }
    let quads = scene.level.build(&camera, screen, options.collisions, &drawn);
    let mut top = over(&scene, &camera, screen);
    if let Some(center) = center {
        let hint = hint(&scene, center, body_size(&scene), &options.carried);
        add_bubble(&mut top, &scene, hint, center.1 - body_size(&scene).1 / 2.0 * level::UNIT, &camera, screen);
    }
    let light = options.lights.then(|| scene.level.lighting(&camera, screen));
    println!("{} éléments dessinés", quads.len());
    let mut enc = png::Encoder::new(fs::File::create(path)?, CAPTURE.0, CAPTURE.1);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()?.write_image_data(&gpu.capture(CAPTURE, &quads, light.as_ref(), &top))?;
    Ok(())
}

fn run() -> Result<(), Box<dyn Error>> {
    let options = options()?;
    if let Some(path) = &options.capture {
        return capture(&options, path);
    }
    let mut scene = Scene::load(&options.content, &options.name, None, &options.carried)?;
    let mut carried = options.carried.clone();

    let sdl = sdl3::init()?;
    let window = sdl.video()?.window("Apotheon - niveau", 1280, 720).position_centered().resizable().high_pixel_density().build()?;
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    // Sûr : la surface est déclarée après la fenêtre, donc détruite avant elle.
    let surface = unsafe { instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::from_display_and_window(&window, &window)?)? };
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        compatible_surface: Some(&surface),
        ..Default::default()
    }))?;
    let formats = surface.get_capabilities(&adapter).formats;
    let format = formats.iter().copied().find(|f| !f.has_srgb_suffix()).ok_or("pas de format non sRGB")?;
    let mut gpu = Gpu::new(&adapter, format, &scene.level.textures, wgpu::AddressMode::Repeat)?;
    let mut events = sdl.event_pump()?;
    let mut config: Option<wgpu::SurfaceConfiguration> = None;
    let (mut collisions, mut follow) = (options.collisions, options.at_player);
    let mut lights = options.lights;

    // Un tour de cette boucle par niveau visité.
    'level: loop {
        scene.show(&mut gpu);
        let size = body_size(&scene);
        // Le joueur est sorti de la scène : ramasser un objet la modifie.
        let hero = scene.hero.take();
        let mut play = hero.as_ref().filter(|h| options.playing && h.placed).and_then(Play::new);
        let mut crowd = hero.as_ref().map(|h| Crowd::new(h, &scene.level.npcs));
        let mut camera: Option<Camera> = None;
        let (mut accumulator, mut jump, mut action) = (0.0_f32, false, false);
        let mut last = Instant::now();
        let (to, door) = 'frames: loop {
            for event in events.poll_iter() {
                match event {
                    Event::KeyDown { scancode: Some(Scancode::Space), repeat: false, .. } => jump = true,
                    Event::KeyDown { scancode: Some(Scancode::E), repeat: false, .. } => action = true,
                    Event::Quit { .. } | Event::KeyDown { scancode: Some(Scancode::Escape), .. } => break 'level,
                    Event::KeyDown { scancode: Some(Scancode::Home), .. } => (camera, follow) = (None, false),
                    Event::KeyDown { scancode: Some(Scancode::P), repeat: false, .. } => (camera, follow) = (None, true),
                    Event::KeyDown { scancode: Some(Scancode::C), repeat: false, .. } => collisions = !collisions,
                    Event::KeyDown { scancode: Some(Scancode::L), repeat: false, .. } => lights = !lights,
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
            let view = camera.get_or_insert_with(|| start(&scene.level, hero.as_ref(), screen, follow));
            let keys = events.keyboard_state();
            let held = |k| keys.is_scancode_pressed(k);
            let mut dynamic = Vec::new();
            if let Some(play) = &mut play {
                // Physique à pas fixe, comme le jeu.
                accumulator = (accumulator + dt).min(0.25);
                while accumulator >= STEP {
                    accumulator -= STEP;
                    let input = Input {
                        left: held(Scancode::Left),
                        right: held(Scancode::Right),
                        up: held(Scancode::Up),
                        down: held(Scancode::Down),
                        walk: held(Scancode::LShift) || held(Scancode::RShift),
                        jump: std::mem::take(&mut jump),
                        jump_held: held(Scancode::Space),
                        shield: held(Scancode::K),
                        attack: held(Scancode::J),
                    };
                    arm(play, &scene.gear);
                    play.update(&scene.level.solids, input);
                    scene.level.animate(STEP);
                }
                if std::mem::take(&mut action) {
                    match interact(&options.content, &mut scene, play, size, &mut carried) {
                        Action::Equipped => gpu.set_textures(&scene.level.textures),
                        Action::Message(text) => {
                            println!("{text}");
                            window.set_title(&format!("Apotheon - {text}"))?;
                        }
                        Action::Travel { to, door } => break 'frames (to, door),
                        Action::None => {}
                    }
                }
                view.center = play.position();
                dynamic = play.draw(dt, &scene.gear);
                if collisions {
                    dynamic.extend(play.outline(scene.level.white));
                }
            } else {
                // Vitesse constante à l'écran, quel que soit le zoom.
                let axis = |negative, positive| f32::from(i8::from(held(positive)) - i8::from(held(negative)));
                let step = 600.0 * dt / view.zoom;
                view.center.0 += axis(Scancode::Left, Scancode::Right) * step;
                view.center.1 += axis(Scancode::Up, Scancode::Down) * step;
                if let Some(hero) = hero.as_ref().filter(|h| h.placed) {
                    dynamic = hero.standing(&scene.gear);
                }
            }
            if let Some(crowd) = &mut crowd {
                let mut all = crowd.draw(dt, &scene.level.npcs);
                all.append(&mut dynamic);
                dynamic = all;
            }
            let zoom = i8::from(held(Scancode::PageUp)) - i8::from(held(Scancode::PageDown));
            view.zoom = (view.zoom * 2.0_f32.powf(f32::from(zoom) * dt)).clamp(0.02, 8.0);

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
            let quads = scene.level.build(view, screen, collisions, &dynamic);
            let mut top = over(&scene, view, screen);
            if let Some(play) = &play {
                let hint = hint(&scene, play.position(), size, &carried);
                add_bubble(&mut top, &scene, hint, play.position().1 - size.1 / 2.0 * level::UNIT, view, screen);
            }
            let light = lights.then(|| scene.level.lighting(view, screen));
            gpu.draw_lit(&frame.texture.create_view(&Default::default()), (width, height), &quads, light.as_ref(), &top);
            gpu.queue.present(frame);
        };
        match Scene::load(&options.content, &to, Some((&scene.name, &door)), &carried) {
            Ok(next) => {
                scene = next;
                gpu.set_textures(&scene.level.textures);
                window.set_title(&format!("Apotheon - {to}"))?;
            }
            // Niveau absent : on reste où l'on est.
            Err(e) => {
                eprintln!("Impossible d'ouvrir {to} : {e}");
                scene.hero = hero;
            }
        }
    }
    Ok(())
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
