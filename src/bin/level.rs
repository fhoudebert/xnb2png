//! Affiche un niveau et, avec --play, permet de le parcourir.
//! C : collisions. P : cadrer le joueur. Origine : tout le niveau.
//! --play : flèches pour courir, Maj pour marcher, Espace pour sauter, Bas pour s'accroupir,
//! Haut et Bas pour escalader, Bas + Espace pour descendre d'une plateforme, E pour les portes et
//! pour ramasser, J pour frapper (Haut ou Bas orientent le coup), K pour lever le bouclier,
//! tenir J avec un arc, un javelot ou une bombe pour viser (Haut, Bas) et relâcher pour tirer,
//! I pour lancer l'arme en main, 1 armes, 2 flèches, 3 bombes, Q pour changer de bouclier, F pour boire un nectar. L : éclairage.
#[path = "../gpu.rs"]
#[allow(dead_code)]
mod gpu;

use gpu::Gpu;
use sdl3::event::Event;
use sdl3::keyboard::{Keycode, Scancode};
use std::collections::HashMap;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;
use xnb2png::actors::{Fixed, Hero, Npc};
use xnb2png::crowd::Crowd;
use xnb2png::doors::{self, Leads};
use xnb2png::equipment::Equipment;
use xnb2png::character::{find, player_color};
use xnb2png::font::{self, Font};
use xnb2png::game::{Input, Play};
use xnb2png::hud::{self, Fades, Hud, Quad};
use xnb2png::inventory::{Inventory, Tab, Ware};
use xnb2png::level::{self, Camera, Level};
use xnb2png::physics::STEP;
use xnb2png::scene::{Mode, Vertex};
use xnb2png::shots::Shots;
use xnb2png::xnb;

const CAPTURE: (u32, u32) = (1600, 900);
/// Secondes entre la mort du joueur et la reprise du niveau.
const RETRY_DELAY: f32 = 3.0;

/// Ce que le joueur garde d'un niveau à l'autre. `health` : None pour une santé pleine.
#[derive(Clone, Default)]
struct Keep {
    bag: Inventory,
    health: Option<f32>,
}

/// Un niveau chargé, avec son joueur à part pour pouvoir modifier les portes.
struct Scene {
    name: String,
    level: Level,
    /// Flèches, armes lancées et bombes.
    shots: Shots,
    hero: Option<Hero>,
    gear: Equipment,
    /// Police des info-bulles et indice de sa texture.
    font: Option<(Font, usize)>,
    /// Settings/Singleplayer.xml : nom affiché de chaque niveau.
    maps: Vec<(String, String)>,
    /// Content/UI/hud-overlay : le vignettage.
    overlay: Option<usize>,
    hud: Option<Hud>,
    /// Ce que donne chaque objet à ramasser, par classe.
    wares: HashMap<String, (Ware, usize)>,
    /// Équipements déjà chargés, par classe.
    outfits: HashMap<String, Equipment>,
    colors: HashMap<&'static str, [f32; 3]>,
}

impl Scene {
    /// `from` : niveau quitté et identifiant de la porte empruntée.
    /// `bag` : l'inventaire, conservé d'un niveau à l'autre.
    fn load(content: &Path, name: &str, from: Option<(&str, &str)>, bag: &Inventory) -> Result<Self, Box<dyn Error>> {
        let mut level = Level::load(content, name)?;
        let mut hero = level.hero.take();
        if let (Some(hero), Some((last, door))) = (&mut hero, from) {
            if let Some(position) = doors::arrival(&level.portals, last, door) {
                hero.spawn.position = position;
                hero.placed = true;
            }
        }
        println!("{name} : {} textures ; non affichés : {:?}", level.textures.len(), level.skipped);
        let maps = find(content, "Settings/Singleplayer.xml").and_then(|p| fs::read_to_string(p).ok()).map_or_else(Vec::new, |xml| map_names(&xml));
        // DrawGameText : TimesNewRoman 22, ou la police de dialogue à défaut.
        let font = ["Fonts/TimesNewRoman_22.xnb", "dialogueFont.xnb", "font.xnb"].iter().find_map(|name| hud::load_font(content, name, &mut level.textures));
        let hud = Hud::load(content, &mut level.textures).map_err(|e| eprintln!("interface : {e}")).ok();
        let wares = level.items.iter().filter_map(|i| Some((i.classfile.clone(), Ware::load(content, &i.classfile)?))).collect();
        let colors_xml = find(content, "Settings/Colors.xml").and_then(|p| fs::read_to_string(p).ok()).unwrap_or_default();
        let colors = ["Green", "Red"].into_iter().filter_map(|n| Some((n, player_color(&colors_xml, n)?.map(|c| f32::from(c) / 255.0)))).collect();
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
        let mut scene = Scene { name: name.to_string(), level, shots: Shots::default(), hero, gear: Equipment::default(), font, maps, overlay, hud, wares, outfits: HashMap::new(), colors };
        scene.equip(content, bag);
        Ok(scene)
    }

    /// Place le joueur ailleurs qu'à son départ (--at).
    fn put_player(&mut self, at: Option<(f32, f32)>) {
        if let (Some(hero), Some((x, y))) = (&mut self.hero, at) {
            (hero.spawn.position, hero.placed) = ((x * level::UNIT, y * level::UNIT), true);
        }
    }

    /// Met à jour l'équipement d'après l'inventaire ; vrai si de nouvelles textures sont chargées.
    fn equip(&mut self, content: &Path, bag: &Inventory) -> bool {
        let before = self.level.textures.len();
        let mut wear = |classfile: &str| {
            if classfile.is_empty() {
                return Equipment::default();
            }
            if let Some(known) = self.outfits.get(classfile) {
                return known.clone();
            }
            let mut one = Equipment::default();
            if let Err(e) = one.equip(content, classfile, &mut self.level.textures) {
                eprintln!("{e}");
            }
            self.outfits.insert(classfile.to_string(), one.clone());
            one
        };
        let shield = wear(&bag.shield().ware.classfile);
        self.gear = wear(&bag.weapon().ware.classfile);
        // Un arc occupe les deux mains.
        if self.gear.shield.is_none() {
            (self.gear.shield, self.gear.shield_side, self.gear.guard) = (shield.shield, shield.shield_side, shield.guard);
        }
        if let Some(guard) = &mut self.gear.guard {
            guard.strength = bag.shield().strengths[0];
        }
        self.level.textures.len() > before
    }

    /// Interface de combat : fixe, puis ce qui suit les personnages.
    fn interface(&self, play: &Play, crowd: Option<&Crowd>, bag: &Inventory, fades: Fades, camera: &Camera, screen: (f32, f32)) -> Vec<Quad> {
        let Some(hud) = &self.hud else { return vec![] };
        let mut shields = crowd.map_or_else(Vec::new, Crowd::shields);
        shields.extend(play.gear.guard.filter(|_| play.fighter.shield_up).map(|g| (play.position(), play.facing_left(), g)));
        let bars = crowd.map_or_else(Vec::new, Crowd::bars);
        let mut quads = hud.world(&bars, &shields, &self.colors, camera, screen);
        quads.extend(hud.trajectory(&play.trajectory(&self.level.solids), camera, screen));
        quads.extend(hud.draw(&play.fighter, bag, fades, screen));
        quads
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
    /// Cet objet a été ramassé.
    Taken(String, Tab),
}

/// Couples (fichier, nom affiché) des <Map> de Singleplayer.xml.
fn map_names(xml: &str) -> Vec<(String, String)> {
    let field = |block: &str, tag: &str| Some(block.split_once(&format!("<{tag}>"))?.1.split_once('<')?.0.trim().to_string());
    xml.split("<Map>").skip(1).filter_map(|b| Some((field(b, "FileName")?, field(b, "Name")?))).collect()
}

/// Ce que ferait la touche d'action ici : texte de l'info-bulle et point désigné (pixels).
fn hint(scene: &Scene, position: (f32, f32), size: (f32, f32), bag: &Inventory) -> Option<(String, (f32, f32))> {
    let level = &scene.level;
    if let Some((_, at)) = level.door_at(position, size) {
        return Some(("E  Open".to_string(), at));
    }
    let wanted = |classfile: &str| scene.wares.get(classfile).is_some_and(|(ware, _)| bag.accepts(ware));
    let item = level.items.iter().find(|i| doors::overlaps(position, size, i.position, i.size) && wanted(&i.classfile));
    if let Some(item) = item {
        let above = (item.position.0, item.position.1 - item.size.1 / 2.0 * level::UNIT);
        return Some((format!("E  Take {}", item.name), above));
    }
    if let Some((name, above)) = scene.shots.within(units(position), size, |w| bag.accepts(w)) {
        return Some((format!("E  Take {name}"), above));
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
    let scale = (screen.1 / 1080.0).max(1.0);
    quads.extend(font::bubble(font, &text, anchor, screen, scale, *image, scene.level.white));
}

fn units((x, y): (f32, f32)) -> (f32, f32) {
    (x / level::UNIT, y / level::UNIT)
}

/// Ramasse l'objet ou le trait que touche le joueur, s'il a la place.
fn pick_up(scene: &mut Scene, position: (f32, f32), size: (f32, f32), bag: &mut Inventory) -> Option<Action> {
    let wares = &scene.wares;
    let item = scene.level.take_item(position, size, |i| wares.get(&i.classfile).is_some_and(|(ware, _)| bag.accepts(ware)));
    let Some(item) = item else {
        let (ware, strength) = scene.shots.take(units(position), size, |w| bag.accepts(w))?;
        let (name, tab) = (ware.name.clone(), ware.tab);
        bag.take_back(ware, strength);
        return Some(Action::Taken(name, tab));
    };
    let (ware, count) = wares.get(&item.classfile)?.clone();
    let tab = ware.tab;
    bag.add(ware, count);
    Some(Action::Taken(item.name, tab))
}

/// Un pas de jeu : le joueur, les autres, les portes, et l'usure. Vrai si les textures ont changé.
fn advance<'a>(content: &Path, scene: &mut Scene, play: &mut Play<'a>, mut crowd: Option<&mut Crowd<'a>>, keep: &mut Keep, fades: &mut Fades, input: Input) -> bool {
    play.update(&scene.level.solids, input);
    play.fighter.batter(&play.gear.arms, |zones, force| scene.level.batter(zones, force));
    if let Some(crowd) = crowd.as_deref_mut() {
        crowd.update(&scene.level.solids, Some(play));
    }
    scene.shots.update(&mut scene.level, Some(play), crowd);
    scene.level.animate(STEP);
    fades.update();
    keep.health = Some(play.fighter.health);
    let blunted = keep.bag.wear_weapon(std::mem::take(&mut play.wear));
    let broken = play.gear.guard.is_some_and(|g| keep.bag.set_shield(g.strength));
    if blunted || broken {
        (fades.weapons, fades.shields) = (if blunted { 1.0 } else { fades.weapons }, if broken { 1.0 } else { fades.shields });
        return dress(content, scene, play, &keep.bag);
    }
    if play.spent {
        // L'objet lancé quitte l'inventaire ; le suivant arrive en main à la fin du geste.
        if play.held.take().is_some() {
            keep.bag.throw_weapon();
        }
        if !play.fighter.busy() {
            return dress(content, scene, play, &keep.bag);
        }
    }
    false
}

/// Donne au joueur ce que l'inventaire désigne.
fn dress(content: &Path, scene: &mut Scene, play: &mut Play, bag: &Inventory) -> bool {
    let changed = scene.equip(content, bag);
    play.gear = scene.gear.clone();
    (play.held, play.spent) = (bag.held(), false);
    changed
}

/// Change d'arme ou de bouclier, sauf en plein coup.
fn cycle(content: &Path, scene: &mut Scene, play: &mut Play, keep: &mut Keep, fades: &mut Fades, tab: Tab) -> bool {
    let shown = if tab == Tab::Shield { &mut fades.shields } else { &mut fades.weapons };
    *shown = 2.0;
    !play.fighter.busy() && keep.bag.cycle(tab) && dress(content, scene, play, &keep.bag)
}

fn drink(play: &mut Play, bag: &mut Inventory) {
    if let Some((i, heal)) = bag.nectar() {
        if play.fighter.drink(heal) {
            bag.spend(i);
        }
    }
}

fn interact(scene: &mut Scene, play: &mut Play, size: (f32, f32), bag: &mut Inventory) -> Action {
    let position = play.position();
    if scene.level.open_door(position, size) {
        return Action::None;
    }
    if let Some(action) = pick_up(scene, position, size, bag) {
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
    /// --weapon, --shield : classes de GameObjects portées au départ ; --item classe:nombre : en plus.
    keep: Keep,
    /// --hostile : tous les personnages armés attaquent à vue.
    hostile: bool,
    /// --at x,y : point de départ du joueur, en unités du monde.
    at: Option<(f32, f32)>,
    lights: bool,
}

fn options() -> Result<Options, Box<dyn Error>> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut value = |flag: &str| {
        let i = args.iter().position(|a| a == flag)?;
        (i + 1 < args.len()).then(|| args.drain(i..i + 2).nth(1)).flatten()
    };
    let (capture, script) = (value("--capture").map(PathBuf::from), value("--script"));
    let at = value("--at").and_then(|v| v.split_once(',').and_then(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?))));
    let carried: Vec<String> = [value("--weapon"), value("--shield")].into_iter().flatten().collect();
    let mut items = Vec::new();
    while let Some(item) = value("--item") {
        items.push(item);
    }
    let mut take = |flag: &str| args.iter().position(|a| a == flag).map(|i| args.remove(i)).is_some();
    let (collisions, playing) = (take("--collisions"), take("--play"));
    let lights = !take("--no-light");
    let at_player = take("--player") || playing;
    let hostile = take("--hostile");
    let [content, name] = &args[..] else {
        return Err("usage : level <Content> <niveau> [--play] [--player] [--collisions] [--hostile] [--at <x>,<y>] [--weapon <classe>] [--shield <classe>] [--item <classe>[:<nombre>]] [--capture <sortie.png>]".into());
    };
    let content = PathBuf::from(content);
    let mut keep = Keep::default();
    for classfile in &carried {
        match Ware::load(&content, classfile) {
            Some((ware, count)) => keep.bag.add(ware, count),
            None => eprintln!("{classfile} ne se porte pas"),
        }
    }
    for item in &items {
        let (classfile, number) = item.split_once(':').unwrap_or((item, "1"));
        match (Ware::load(&content, classfile), number.parse::<usize>()) {
            (Some((ware, _)), Ok(number)) => keep.bag.add(ware, number),
            _ => eprintln!("{item} ne se porte pas"),
        }
    }
    Ok(Options { content, name: name.clone(), capture, collisions, at_player, playing, script, keep, hostile, at, lights })
}

fn body_size(scene: &Scene) -> (f32, f32) {
    scene.hero.as_ref().map_or((3.5, 7.25), |h| h.spawn.size)
}

/// Le joueur prêt à jouer, avec sa santé et son équipement.
fn enter<'a>(hero: &'a Hero, scene: &Scene, keep: &Keep) -> Option<Play<'a>> {
    let mut play = Play::new(hero)?;
    play.gear = scene.gear.clone();
    play.held = keep.bag.held();
    if let Some(health) = keep.health {
        play.fighter.health = health;
    }
    Some(play)
}

/// Résultat d'un script : la scène, les personnages, la position du joueur et l'interface.
struct Shot {
    scene: Scene,
    drawn: Vec<Fixed>,
    center: Option<(f32, f32)>,
    interface: Vec<Quad>,
    bag: Inventory,
}

/// Rejoue « action:durée,... » (left, right, up, down, walk, jump, use, shield, attack, throw, hold,
/// weapon, arrows, bombs, guard, drink, wait). « throw » tient la touche de lancer, « attack+hold »
/// celle d'attaque.
fn run_script(options: &Options, mut scene: Scene) -> Result<Shot, Box<dyn Error>> {
    let script = options.script.as_deref().unwrap_or("wait:1");
    let mut parts = script.split(',').peekable();
    let mut keep = options.keep.clone();
    let mut fades = Fades::default();
    let content = &options.content;
    loop {
        let size = body_size(&scene);
        let npcs: Vec<Npc> = std::mem::take(&mut scene.level.npcs);
        let hero = scene.hero.take();
        let Some(mut play) = hero.as_ref().filter(|h| h.placed).and_then(|h| enter(h, &scene, &keep)) else {
            let drawn = hero.as_ref().map_or_else(Vec::new, |h| Crowd::new(h, &npcs, false).draw());
            scene.hero = hero;
            return Ok(Shot { scene, drawn, center: None, interface: vec![], bag: keep.bag });
        };
        let mut crowd = hero.as_ref().map(|h| Crowd::new(h, &npcs, options.hostile));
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
                    attack: action.contains("attack") && i == 0,
                    throw: action.contains("throw") && i == 0,
                    hold: action.contains("throw") || action.contains("hold"),
                };
                advance(content, &mut scene, &mut play, crowd.as_mut(), &mut keep, &mut fades, input);
                if i == 0 {
                    match action {
                        "weapon" => _ = cycle(content, &mut scene, &mut play, &mut keep, &mut fades, Tab::Weapon),
                        "arrows" => _ = cycle(content, &mut scene, &mut play, &mut keep, &mut fades, Tab::Arrows),
                        "bombs" => _ = cycle(content, &mut scene, &mut play, &mut keep, &mut fades, Tab::Bombs),
                        "guard" => _ = cycle(content, &mut scene, &mut play, &mut keep, &mut fades, Tab::Shield),
                        "drink" => drink(&mut play, &mut keep.bag),
                        _ => {}
                    }
                }
                if action == "use" && i == 0 {
                    match interact(&mut scene, &mut play, size, &mut keep.bag) {
                        Action::Taken(name, tab) => {
                            println!("ramassé : {name} ({tab:?})");
                            dress(content, &mut scene, &mut play, &keep.bag);
                        }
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
            println!(
                "{part} -> x {:.2} y {:.2} sol {} mur {} santé {:.1} endurance {:.2} bouclier {:.1}",
                p.0, p.1, play.on_ground(), play.on_wall(), play.fighter.health, play.fighter.stamina, play.gear.guard.map_or(0.0, |g| g.strength)
            );
            if travel.is_some() {
                break;
            }
        }
        if let Some((to, door)) = travel {
            scene = Scene::load(content, &to, Some((&scene.name, &door)), &keep.bag)?;
            continue;
        }
        let mut drawn = Vec::new();
        if let Some(crowd) = &crowd {
            for (class, health, alive) in crowd.report() {
                println!("  {class} : {}", if alive { format!("{health:.1}") } else { "mort".to_string() });
            }
            // Les autres personnages passent derrière le joueur.
            drawn = crowd.draw();
        }
        drawn.extend(play.draw());
        drawn.extend(scene.shots.draw());
        if options.collisions {
            drawn.extend(play.outline(scene.level.white));
        }
        let screen = (CAPTURE.0 as f32, CAPTURE.1 as f32);
        let camera = Camera { center: play.position(), zoom: screen.1 / 1080.0 };
        let interface = scene.interface(&play, crowd.as_ref(), &keep.bag, fades, &camera, screen);
        let center = Some(play.position());
        drop((play, crowd));
        scene.hero = hero;
        return Ok(Shot { scene, drawn, center, interface, bag: keep.bag });
    }
}

fn capture(options: &Options, path: &Path) -> Result<(), Box<dyn Error>> {
    let mut scene = Scene::load(&options.content, &options.name, None, &options.keep.bag)?;
    scene.put_player(options.at);
    let Shot { scene, drawn, center, interface, bag } = if options.playing {
        run_script(options, scene)?
    } else {
        let mut drawn = Vec::new();
        if let Some(hero) = &scene.hero {
            drawn = Crowd::new(hero, &scene.level.npcs, false).draw();
            if hero.placed {
                drawn.extend(hero.standing(&scene.gear));
            }
        }
        Shot { scene, drawn, center: None, interface: vec![], bag: Inventory::default() }
    };
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&Default::default()))?;
    let mut gpu = Gpu::new(&adapter, wgpu::TextureFormat::Rgba8Unorm, &scene.level.textures, wgpu::AddressMode::Repeat)?;
    scene.show(&mut gpu);
    let screen = (CAPTURE.0 as f32, CAPTURE.1 as f32);
    let mut camera = start(&scene.level, scene.hero.as_ref(), screen, options.at_player);
    if let Some(center) = center {
        camera.center = center;
    }
    let quads = scene.level.build(&camera, screen, options.collisions, &drawn);
    let mut top = over(&scene, &camera, screen);
    if let Some(center) = center {
        let hint = hint(&scene, center, body_size(&scene), &bag);
        add_bubble(&mut top, &scene, hint, center.1 - body_size(&scene).1 / 2.0 * level::UNIT, &camera, screen);
    }
    top.extend(interface);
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
    let content = &options.content;
    let mut scene = Scene::load(content, &options.name, None, &options.keep.bag)?;
    scene.put_player(options.at);
    let mut keep = options.keep.clone();
    // De quoi reprendre le niveau après une mort : d'où l'on venait, et avec quoi.
    let mut entry: (Option<(String, String)>, Inventory) = (None, keep.bag.clone());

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
        let npcs: Vec<Npc> = std::mem::take(&mut scene.level.npcs);
        let mut play = hero.as_ref().filter(|h| options.playing && h.placed).and_then(|h| enter(h, &scene, &keep));
        let mut crowd = hero.as_ref().map(|h| Crowd::new(h, &npcs, options.hostile));
        let mut fades = Fades::default();
        let mut camera: Option<Camera> = None;
        let (mut accumulator, mut jump, mut action, mut attack, mut throw) = (0.0_f32, false, false, false, false);
        let (mut switch, mut thirsty) = (None, false);
        let mut last = Instant::now();
        // Où aller ensuite ; None : reprendre ce niveau.
        let next = 'frames: loop {
            for event in events.poll_iter() {
                match event {
                    Event::KeyDown { scancode: Some(Scancode::Space), repeat: false, .. } => jump = true,
                    Event::KeyDown { scancode: Some(Scancode::E), repeat: false, .. } => action = true,
                    Event::KeyDown { scancode: Some(Scancode::J), repeat: false, .. } => attack = true,
                    Event::KeyDown { scancode: Some(Scancode::I), repeat: false, .. } => throw = true,
                    Event::KeyDown { scancode: Some(Scancode::_1), repeat: false, .. } => switch = Some(Tab::Weapon),
                    Event::KeyDown { scancode: Some(Scancode::_2), repeat: false, .. } => switch = Some(Tab::Arrows),
                    Event::KeyDown { scancode: Some(Scancode::_3), repeat: false, .. } => switch = Some(Tab::Bombs),
                    Event::KeyDown { keycode: Some(Keycode::Q), repeat: false, .. } => switch = Some(Tab::Shield),
                    Event::KeyDown { scancode: Some(Scancode::F), repeat: false, .. } => thirsty = true,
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
                let mut reload = false;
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
                        // Un appui bref entre deux pas compte aussi.
                        attack: std::mem::take(&mut attack),
                        throw: std::mem::take(&mut throw),
                        hold: held(Scancode::J) || held(Scancode::I),
                    };
                    reload |= advance(content, &mut scene, play, crowd.as_mut(), &mut keep, &mut fades, input);
                }
                if let Some(tab) = switch.take() {
                    reload |= cycle(content, &mut scene, play, &mut keep, &mut fades, tab);
                }
                if std::mem::take(&mut thirsty) {
                    drink(play, &mut keep.bag);
                }
                if std::mem::take(&mut action) && play.fighter.alive() {
                    match interact(&mut scene, play, size, &mut keep.bag) {
                        Action::Taken(_, tab) => {
                            match tab {
                                Tab::Weapon | Tab::Arrows | Tab::Bombs if keep.bag.current() == tab => fades.weapons = 2.0,
                                Tab::Shield => fades.shields = 2.0,
                                _ => {}
                            }
                            reload |= dress(content, &mut scene, play, &keep.bag);
                        }
                        Action::Message(text) => {
                            println!("{text}");
                            window.set_title(&format!("Apotheon - {text}"))?;
                        }
                        Action::Travel { to, door } => break 'frames Some((to, door)),
                        Action::None => {}
                    }
                }
                if play.fighter.death.as_ref().is_some_and(|d| play.fighter.time > d.at + RETRY_DELAY) {
                    break 'frames None;
                }
                if reload {
                    gpu.set_textures(&scene.level.textures);
                }
                view.center = play.position();
                dynamic = play.draw();
                dynamic.extend(scene.shots.draw());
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
                if play.is_none() {
                    accumulator = (accumulator + dt).min(0.25);
                    while accumulator >= STEP {
                        accumulator -= STEP;
                        crowd.update(&scene.level.solids, None);
                        scene.shots.update(&mut scene.level, None, Some(crowd));
                    }
                }
                let mut all = crowd.draw();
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
                let hint = hint(&scene, play.position(), size, &keep.bag).filter(|_| play.fighter.alive());
                add_bubble(&mut top, &scene, hint, play.position().1 - size.1 / 2.0 * level::UNIT, view, screen);
                top.extend(scene.interface(play, crowd.as_ref(), &keep.bag, fades, view, screen));
            }
            let light = lights.then(|| scene.level.lighting(view, screen));
            gpu.draw_lit(&frame.texture.create_view(&Default::default()), (width, height), &quads, light.as_ref(), &top);
            gpu.queue.present(frame);
        };
        let loaded = match &next {
            Some((to, door)) => Scene::load(content, to, Some((&scene.name, door)), &keep.bag).map(|s| (s, Some((scene.name.clone(), door.clone())))),
            None => {
                keep = Keep { bag: entry.1.clone(), health: None };
                let from = entry.0.as_ref().map(|(level, door)| (level.as_str(), door.as_str()));
                Scene::load(content, &scene.name, from, &keep.bag).map(|s| (s, entry.0.clone()))
            }
        };
        match loaded {
            Ok((next, from)) => {
                entry = (from, keep.bag.clone());
                window.set_title(&format!("Apotheon - {}", next.name))?;
                scene = next;
                gpu.set_textures(&scene.level.textures);
            }
            // Niveau absent : on reste où l'on est.
            Err(e) => {
                eprintln!("Impossible d'ouvrir {} : {e}", next.as_ref().map_or(scene.name.as_str(), |n| &n.0));
                drop((play, crowd));
                scene.hero = hero;
                scene.level.npcs = npcs;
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
