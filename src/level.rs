//! Niveau immobile : brosses (Brushes.DrawBrush, UseTextureDictionary à false) et objets
//! (OFunc.DrawGameObject) de Content/Levels/<nom>.xml.
use crate::actors::{self, Fixed, Hero, Npc, Outline, Placed};
use crate::loot::Dice;
use crate::loot::Spill;
use crate::memory::Memory;
use crate::physics::{support, Kind, Polygon, Solid, Surface, Vec2, GRAVITY, STEP};
use crate::boats::{Boat, Model};
use crate::character::{self, find, player_color};
use crate::doors::{self, Door, Leads, Lock, Portal};
use crate::traps::Hazard;
use crate::water::Pool;
use crate::waypoints::{Graph, Waypoint};
use crate::inventory;
use crate::noise::{self, Bank, Noise, DEPTH};
use crate::objects::{self, State};
use crate::scene::{Mode, Vertex};
use crate::movers::{Motion, Rig, Stop};
use crate::spawners::Spawner;
use crate::steles::Stele;
use crate::story::{Cue, Event, Gate};
use crate::tdict::{self, Bounds};
use crate::xnb::{self, Texture};
use roxmltree::{Document, Node};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::error::Error;
use std::fs;
use std::path::Path;
use std::rc::Rc;

/// ConvertUnits : pixels par unité du monde (Start.cs).
pub const UNIT: f32 = 24.0;

/// Plans dessinés, du plus lointain au plus proche, avec leur facteur de parallaxe.
/// Les deux derniers vont dans les cartes de lumière ; FULLBRIGHT passe après l'éclairage.
const LAYERS: [(&str, f32); 9] = [
    ("HORIZON3", 0.3), ("HORIZON2", 0.15), ("HORIZON1", 0.075), ("BACKGROUND", 0.0), ("FOREGROUND", 0.0), ("GAME", 0.0),
    ("FULLBRIGHT", 0.0), ("LIGHTMAP", 0.0), ("LIGHTMAPADDITIVE", 0.0),
];
const GAME: usize = 5;
const FULLBRIGHT: usize = 6;
const LIGHTMAP: usize = 7;
const LIGHTMAP_ADDITIVE: usize = 8;

/// Point de rotation d'un objet, en pixels de sa texture.
#[derive(Clone, Copy)]
enum Origin {
    Center,
    /// Barycentre des pixels opaques (objets à contour TextureGeom), plus CollisionOffset.
    Outline(f32, f32),
}

#[derive(Clone)]
enum Shape {
    /// Brosse polygonale : sommets en pixels autour du centre, texture étirée sur `size`.
    Polygon { points: std::rc::Rc<[(f32, f32)]>, size: (f32, f32) },
    /// Rectangle centré, texture répétée (brosses et objets Tile) ou étirée une fois.
    Area { size: (f32, f32), stretch: bool, scale: f32 },
    /// Objet redimensionnable : texture entière étirée autour de son origine.
    Resized { size: (f32, f32), origin: Origin },
    /// Texture à sa taille, multipliée par l'échelle de la classe.
    Sprite { scale: f32, origin: Origin },
}

#[derive(Clone)]
struct Piece {
    /// Identifiant de l'entité (0 pour les brosses que rien n'entraîne).
    id: i32,
    layer: usize,
    /// Chemin de la texture relatif à Content, sans extension.
    texture: String,
    position: (f32, f32),
    rotation: f32,
    flip_h: bool,
    flip_v: bool,
    color: [f32; 4],
    mode: Mode,
    shape: Shape,
    /// Mur, sol ou angle de mur : passe devant les portes.
    structural: bool,
}

struct Image {
    index: usize,
    /// Barycentre des pixels opaques.
    centroid: (f32, f32),
}

/// Objet posé dans le niveau, que l'on peut ramasser.
#[derive(Clone)]
pub struct Item {
    pub id: i32,
    pub classfile: String,
    /// Nom affiché dans l'info-bulle.
    pub name: String,
    /// Centre en pixels, taille en unités du monde.
    pub position: (f32, f32),
    pub size: (f32, f32),
}

/// Mur craquelé, sol fragile ou rideau de lianes : il barre le passage jusqu'à ce qu'on le brise.
struct Wall {
    breaks: String,
    id: i32,
    /// Indice de son solide.
    solid: usize,
    /// Centre, en unités du monde.
    center: (f32, f32),
    /// Force de coups qui le brise (BodyTotalStength) ; None : seule une explosion y parvient.
    toughness: Option<f32>,
    broken: bool,
}

/// Caisse, vase, meuble : il n'arrête pas le joueur, mais se brise et lâche ce qu'il contient.
struct Crate {
    /// Ce qu'on entend quand elle cède.
    breaks: String,
    id: i32,
    /// Encombrement, en unités du monde.
    zone: Polygon,
    center: Vec2,
    /// Demi-largeur et demi-hauteur de sa boîte englobante.
    half: Vec2,
    toughness: f32,
    spill: Spill,
    /// Fixé au décor, ou pendu à une corde.
    fixed: bool,
    /// Vitesse de chute, s'il a perdu son appui.
    fall: Option<f32>,
    /// Descente depuis sa place d'origine, en unités.
    sunk: f32,
}

impl Chest {
    pub fn id(&self) -> i32 {
        self.id
    }
}

/// Coffre à ouvrir (LOCKBOX).
pub struct Chest {
    id: i32,
    /// Centre en pixels, taille en unités.
    pub position: (f32, f32),
    pub size: (f32, f32),
    pub lock: Lock,
    /// Ce qui reste dedans ; None tant qu'on ne l'a pas ouvert et que le hasard en décide.
    pub contents: Option<Vec<String>>,
}

/// Lueur brève d'une explosion.
struct Flash {
    position: (f32, f32),
    range: f32,
    left: f32,
    total: f32,
    strength: f32,
}
const FLASH_TIME: f32 = 0.35;

/// Lampe du Soleil (ApolloHeal) : brisée, elle se reforme au bout de RespawnTime.
struct Sun {
    id: i32,
    at: Vec2,
    away: Option<(f32, Vec<Piece>, Crate)>,
}
const SUN_TIME: f32 = 25.0;
/// Délai avant que revienne une jarre à Respawn.
const REFILL_TIME: f32 = 15.0;
const FLASH_TEXTURE: &str = "Lights/light";

/// Halo de Krypton (Light2D) : texture teintée, de demi-côté `range`.
struct Light {
    /// Entité, pour l'allumer ou l'éteindre.
    id: i32,
    on: bool,
    texture: String,
    position: (f32, f32),
    rotation: f32,
    /// Demi-côté en pixels.
    range: f32,
    color: [f32; 3],
    intensity: f32,
    additive: bool,
}

/// Les deux cartes de lumière : plans en aplats, halos ajoutés par-dessus.
#[derive(Default)]
pub struct Lighting {
    pub map: Vec<(usize, [Vertex; 6])>,
    pub map_lights: Vec<(usize, [Vertex; 6])>,
    pub additive: Vec<(usize, [Vertex; 6])>,
    pub additive_lights: Vec<(usize, [Vertex; 6])>,
}

/// Interrupteur (Switches) : il ajoute son déclencheur, et un levier qu'on relève peut le retirer.
pub struct Switch {
    pub id: i32,
    pub kind: Trip,
    /// Centre en pixels, boîte englobante en unités.
    pub position: (f32, f32),
    pub size: (f32, f32),
    zone: Polygon,
    pub words: String,
    /// WORLDTRIGGER : pour toute la partie.
    pub world: bool,
    pub pulled: bool,
    /// SwitchAllowTurnOff.
    pub returns: bool,
    /// Angle d'origine, et ce que le levier a tourné.
    rotation: f32,
    turn: f32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Trip {
    /// À tirer avec la touche d'action.
    Lever,
    /// Cible : un coup ou un trait suffit.
    Target,
    /// Dalle : il suffit de marcher dessus.
    Weight,
    /// Conque, que l'on sonne une fois.
    Horn,
    /// Pierre des séismes, que l'on brise.
    Stone,
}

/// Angle d'un levier tiré, et son avance par pas.
const LEVER_TURN: f32 = 1.25;
const LEVER_SPEED: f32 = 0.1;

/// Zone invisible qui agit quand le joueur y entre, une seule fois.
struct Zone {
    at: Vec2,
    /// TriggerDistance, ou 0 pour le rectangle `half`.
    reach: f32,
    half: Vec2,
    words: String,
    signal: Signal,
}

/// Ce que fait une zone.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Signal {
    Level,
    World,
    /// ISATTACKER : ceux qui voient le joueur deviennent hostiles.
    Alarm,
    /// MUSIC et MUSIC_STAY.
    Music,
    /// THREATENZONE : les gardes y surveillent le joueur de près.
    Threat,
    /// HOSTILEZONE : lieu interdit.
    Hostile,
}

impl Signal {
    /// Elle sert à chaque passage.
    fn stays(self) -> bool {
        matches!(self, Signal::Alarm | Signal::Threat | Signal::Hostile)
    }
}

/// Ce que l'histoire attache à un objet.
#[derive(Default)]
pub struct Charm {
    /// Trigger : ajouté quand on le prend, l'ouvre ou l'emprunte.
    pub words: Option<String>,
    pub broken: Option<Event>,
    pub unlocked: Option<Event>,
}

/// Objet que l'histoire fait apparaître ou disparaître, et ce qu'on en a mis de côté.
struct Veil {
    id: i32,
    gate: Gate,
    away: Option<(Vec<Piece>, Vec<Item>, Vec<Chest>)>,
}

/// Voile noir des leçons (FADE_OUT), qui bat tant que le joueur n'a pas fait ce qu'elles montrent.
struct Pulse {
    id: i32,
    tag: String,
    /// Centre, en unités.
    at: Vec2,
    on: bool,
    /// Noirceur, de 0 à 255, et s'il s'assombrit.
    dark: i32,
    rising: bool,
}

const FERRY: &str = "boat-ferry01";

/// La boussole du navire (COMPASS), d'où l'on choisit un cap.
#[derive(Clone, Copy)]
pub struct Compass {
    id: i32,
    /// Centre, en pixels, et taille, en unités.
    pub position: (f32, f32),
    pub size: (f32, f32),
}

/// Ce que l'on note d'une charge en lisant le niveau.
#[derive(Clone, Copy, Default)]
struct Rider {
    /// Son premier solide, et combien.
    solids: (usize, usize),
    spot: (f32, f32),
    upright: bool,
    thing: bool,
}

/// Ce qu'un mobile entraîne, tel qu'au départ.
struct Load {
    id: i32,
    /// IgnoreTransformRotation, et les interrupteurs : ils suivent sans tourner.
    upright: bool,
    /// Solides et leurs formes de départ.
    solids: Vec<(usize, Polygon)>,
    /// Images, par rang, avec position et angle de départ.
    pieces: Vec<(usize, (f32, f32), f32)>,
    /// Halos, de même.
    lights: Vec<(usize, f32)>,
    /// Sa place, en pixels ; `thing` : coffre, objet, passage ou interrupteur, à déplacer aussi.
    spot: (f32, f32),
    thing: bool,
}

/// Piège tendu dès le départ : mâchoires ouvertes ou mine.
pub struct Snare {
    pub id: i32,
    pub classfile: String,
    /// Centre, en unités.
    pub position: Vec2,
    pub rotation: f32,
}

/// Effet permanent (ParticleEnt, ou ParticleEffect d'un objet) : où, et tous les combien.
#[derive(Clone, Debug)]
/// SoundEffectEnt, ou AmbientSound d'un objet : un bruit du décor.
struct Hum {
    id: i32,
    bank: Bank,
    cue: String,
    at: Vec2,
    volume: f32,
    depth: f32,
    /// Not3d : il s'entend partout.
    flat: bool,
    /// MinRan et MaxRan : il revient de temps en temps, et non sans cesse.
    gaps: Option<Vec2>,
    next: f32,
    on: bool,
    /// Pièce où il est, et ce que les murs en laissent passer.
    room: Option<usize>,
    heard: f32,
}

/// AMBIENTZONE : ce qu'on y entend du dedans et du dehors.
struct Room {
    at: Vec2,
    half: Vec2,
    inside: f32,
    outside: f32,
}

impl Room {
    fn holds(&self, p: Vec2) -> bool {
        (p.0 - self.at.0).abs() < self.half.0 && (p.1 - self.at.1).abs() < self.half.1
    }
}

pub struct Ambient {
    pub id: i32,
    pub effect: String,
    pub at: Vec2,
    pub period: f32,
    pub on: bool,
    pub age: f32,
}

/// Balance (WEIGHTSWITCH) sans déclencheur : un scénario regarde qui s'y tient.
struct Slab {
    id: i32,
    at: Vec2,
    half: Vec2,
    down: f32,
}

pub struct Level {
    hums: Vec<Hum>,
    rooms: Vec<Room>,
    /// Eaux, effets permanents et balances.
    pub pools: Vec<Pool>,
    pub boats: Vec<Boat>,
    pub compass: Option<Compass>,
    pub steles: Vec<Stele>,
    pub ambients: Vec<Ambient>,
    /// LIGHTNINGAREA et FALLZONE : centre et demi-dimensions.
    pub storms: Vec<(Vec2, Vec2)>,
    pub falls: Vec<(Vec2, Vec2)>,
    slabs: Vec<Slab>,
    /// Fontaines de lune (MOON_FOUNTAIN).
    pub fountains: Vec<(i32, Vec2)>,
    lights: Vec<Light>,
    flashes: Vec<Flash>,
    walls: Vec<Wall>,
    /// Ce qui a changé, visites précédentes comprises.
    memory: Memory,
    /// Entités à Respawn ou Reset : elles reviennent à chaque visite.
    fleeting: HashSet<i32>,
    crates: Vec<Crate>,
    pub chests: Vec<Chest>,
    /// Ce qui s'est brisé depuis la dernière lecture.
    pub spilled: Vec<Spill>,
    /// Piques et lames.
    pub hazards: Vec<Hazard>,
    /// Chemins des animaux.
    pub paths: Rc<Graph>,
    /// Couleurs des serrures ouvertes, fermées et scellées.
    green: [f32; 3],
    red: [f32; 3],
    orange: [f32; 3],
    /// Entités qui portent chaque étiquette, dans l'ordre du niveau.
    tags: HashMap<String, Vec<i32>>,
    pub switches: Vec<Switch>,
    /// Interrupteurs actionnés depuis la dernière lecture.
    pub tripped: Vec<usize>,
    zones: Vec<Zone>,
    charms: HashMap<i32, Charm>,
    /// Ce qui s'est brisé ou descellé, et que l'histoire attend.
    pub omens: Vec<Event>,
    veils: Vec<Veil>,
    /// Mobiles, leurs charges et leurs points d'arrêt.
    pub rigs: Vec<Rig>,
    loads: Vec<Vec<Load>>,
    pub stops: Vec<Stop>,
    pulses: Vec<Pulse>,
    /// Lieux d'apparition.
    pub spawners: Vec<Spawner>,
    /// Place de ce que désigne une étiquette ou un identifiant, en unités.
    places: HashMap<String, Vec2>,
    /// Brosses qui portent une étiquette, leur couleur d'origine et ce qui en paraît.
    painted: HashMap<String, Vec<(i32, [f32; 4], f32)>>,
    /// Objets qu'un scénario a retirés, pour un temps peut-être.
    hidden: HashSet<i32>,
    /// Personnages déplacés par un mobile : identifiant, position (unités) et angle ajouté.
    pub carried: Vec<(i32, Vec2, f32)>,
    /// Le joueur, pour les monte-charge.
    watcher: Option<Vec2>,
    pub items: Vec<Item>,
    pub snares: Vec<Snare>,
    /// Dans l'ordre de dessin.
    pieces: Vec<Piece>,
    images: HashMap<String, Image>,
    /// Personnages non joueurs, animés par crowd::Crowd.
    pub npcs: Vec<Npc>,
    /// Traits des formes de collision, dessinés en dernier sur demande.
    collisions: Vec<Fixed>,
    pub hero: Option<Hero>,
    pub doors: Vec<Door>,
    pub portals: Vec<Portal>,
    /// Décor physique : brosses solides (hors échelles) et portes.
    pub solids: Vec<Solid>,
    /// Indice de la texture blanche, pour les traits.
    pub white: usize,
    /// Textures à envoyer au GPU.
    pub textures: Vec<Texture>,
    /// Couleur du niveau : fond et traits gris du plan GAME.
    pub color: [f32; 4],
    /// Ce qui n'est pas affiché, par motif.
    pub skipped: HashMap<String, usize>,
    suns: Vec<Sun>,
    /// Rochers posés sur une trappe, et ce qui vient d'en tomber.
    poised: Vec<(i32, String, Vec2)>,
    pub dropped: Vec<(String, Vec2)>,
    /// Le joueur vient de briser quelque chose, ou de crocheter une serrure.
    pub havoc: bool,
    pub picked: bool,
    /// Le coup qui porte est le sien.
    pub vandal: bool,
    /// Jarres emportées qui reviendront : combien de temps, et leurs images.
    refills: Vec<(f32, Item, Vec<Piece>)>,
}

pub struct Camera {
    /// Point du monde, en pixels, placé au centre de l'écran.
    pub center: (f32, f32),
    pub zoom: f32,
}

pub(crate) fn child<'a>(node: Node<'a, 'a>, name: &str) -> Option<Node<'a, 'a>> {
    node.children().find(|c| c.has_tag_name(name))
}

pub(crate) fn text<'a>(node: Node<'a, 'a>, name: &str) -> Option<&'a str> {
    child(node, name)?.text()
}

pub(crate) fn number(node: Node, name: &str) -> f32 {
    text(node, name).and_then(|t| t.trim().parse().ok()).unwrap_or(0.0)
}

fn rgba(node: Node) -> [f32; 4] {
    ["R", "G", "B", "A"].map(|c| text(node, c).and_then(|t| t.parse::<f32>().ok()).unwrap_or(255.0) / 255.0)
}

/// La section BrushColors de Colors.xml.
pub fn brush_colors(xml: &str) -> Result<HashMap<String, [f32; 4]>, roxmltree::Error> {
    let doc = Document::parse(xml.trim_start_matches('\u{feff}'))?;
    let colors = child(doc.root_element(), "BrushColors");
    Ok(colors
        .into_iter()
        .flat_map(|list| list.children())
        .filter_map(|s| Some((text(s, "Name")?.to_string(), rgba(child(s, "Color")?))))
        .collect())
}

/// Reconstruit la texture d'origine (bords transparents compris) à partir de l'atlas.
fn untrim(atlas: &Texture, b: &Bounds) -> Option<Texture> {
    let piece = atlas.crop(b.rect)?;
    let width = (b.original.0 as u32).max(piece.width);
    let height = (b.original.1 as u32).max(piece.height);
    let offset = |original: f32, origin: f32, free: u32| ((original / 2.0 - origin).floor().max(0.0) as u32).min(free);
    let x = offset(b.original.0, b.origin.0, width - piece.width) as usize;
    let y = offset(b.original.1, b.origin.1, height - piece.height) as usize;
    let mut rgba = vec![0; width as usize * height as usize * 4];
    let row = piece.width as usize * 4;
    for (i, line) in piece.rgba.chunks_exact(row.max(4)).enumerate() {
        let start = ((y + i) * width as usize + x) * 4;
        rgba[start..start + row].copy_from_slice(line);
    }
    Some(Texture { width, height, rgba })
}

fn centroid(t: &Texture) -> (f32, f32) {
    let (mut x, mut y, mut n) = (0.0_f64, 0.0_f64, 0_u64);
    for (i, pixel) in t.rgba.chunks_exact(4).enumerate() {
        if pixel[3] > 0 {
            x += (i % t.width as usize) as f64 + 0.5;
            y += (i / t.width as usize) as f64 + 0.5;
            n += 1;
        }
    }
    if n == 0 {
        return (t.width as f32 / 2.0, t.height as f32 / 2.0);
    }
    ((x / n as f64) as f32, (y / n as f64) as f32)
}

/// Fait glisser une porte de `step` unités : le solide se déplace, l'image se rétracte par le bas.
fn displace(door: &Door, step: f32, solids: &mut [Solid], pieces: &mut [Piece]) {
    let way = if door.side { (1.0, 0.0) } else { (0.0, -1.0) };
    let solid = &mut solids[door.solid];
    solid.shape = solid.shape.translated((way.0 * step, way.1 * step));
    for piece in pieces.iter_mut().filter(|p| p.id == door.id) {
        if let Shape::Area { size, .. } = &mut piece.shape {
            size.1 = (size.1 - step * UNIT).max(0.0);
            piece.position.0 += way.0 * step * UNIT / 2.0;
            piece.position.1 += way.1 * step * UNIT / 2.0;
        }
    }
}

/// Animaux des portes du Léthé (Hades.cs), et leurs images.
pub const LETHE: [&str; 10] = ["bird", "boar", "bull", "crab", "dog", "dolphin", "fish", "horse", "octopus", "snake"];

fn door_of(animal: &str) -> String {
    format!("GameObjects/TriggerPress/door-lethe-{animal}")
}

fn statue_of(animal: &str) -> String {
    format!("Brushes/statue-lethe-{animal}")
}

/// Acteurs qu'un scénario tient en réserve : nom, puis classe, humeur, mot propre, posture et nombre.
fn cast(level: &str) -> Vec<(String, (String, String, String, String, usize))> {
    let one = |class: &str, mood: &str, n| (class.to_string(), (class.to_string(), mood.to_string(), String::new(), "UP".to_string(), n));
    match level.to_lowercase().as_str() {
        "forest-grove" => vec![one(HIND, "STATIONARY", 1), one(STAG, "STATIONARY", 1), one(DRYAD, "SCARED", 4)],
        "ares-eris" => vec![one(GLADIATOR, "COMBAT", 8)],
        "village-zeus" => vec![one(NIKANDREOS, "STATIONARY", 1)],
        "village-end" => vec![one(NIKANDREOS, "STATIONARY", 1), one(NEWBORN, "STATIONARY", 1)],
        "zeus-palace" => vec![one(WATCHMAN, "COMBAT", 3)],
        "sea-hub" => vec![one("sea\\thetis_fish", "STATIONARY", 1)],
        "troie-duel" => vec![one("troie\\deiphobe", "STATIONARY", 1), one("troie\\hector-glaive", "COMBAT", 1)],
        _ => vec![],
    }
}

/// Le joueur devenu géant, et le premier homme qu'il façonne.
pub const NIKANDREOS: &str = "village-end\\player-giant";
pub const NEWBORN: &str = "village-end\\spawnedguy";

/// Il apporte de quoi percer la protection de Zeus.
pub const WATCHMAN: &str = "zeus\\guard-flying-end";

/// Renfort de l'arène d'Éris.
pub const GLADIATOR: &str = "ares\\gladitor-eris";

/// Artémis en biche, le joueur en cerf, et les dryades que redeviennent les loups.
pub const HIND: &str = "forest\\deer_artemis";
pub const STAG: &str = "forest\\deer_player";
pub const DRYAD: &str = "forest\\dryad";

/// Point de passage d'une entité ; None pour ceux des monte-charge.
fn waypoint(e: Node) -> Option<Waypoint> {
    let class = text(e, "Classfile")?;
    let flag = |name| text(e, name) == Some("true");
    let list = |name| child(e, name).into_iter().flat_map(|l| l.children()).filter_map(|i| i.text()?.trim().parse().ok()).collect::<Vec<i32>>();
    let at = child(e, "Position")?;
    (!class.contains("elevator")).then(|| Waypoint {
        id: text(e, "ID").and_then(|t| t.parse().ok()).unwrap_or(0),
        at: (number(at, "X"), number(at, "Y")),
        links: list("WaypointIDList"),
        jumps: list("WaypointIDList_jump"),
        climbs: [list("WaypointIDList_climb"), list("WaypointIDList_hang")].concat(),
        flying: class.contains("flying"),
        water: flag("IntoWater"),
        hard: flag("ClimbNeeded") || flag("OnCeilingOnly"),
        auto_jump: flag("AutoJump"),
        refuge: flag("Scared"),
        no_wandering: flag("NoWandering"),
    })
}

/// Partie des murs à redessiner par-dessus les portes et murs craquelés qu'ils encadrent, et par-dessus
/// la course des piques (`slots`).
fn frame_over(pieces: &[Piece], recessed: impl Fn(&Piece) -> bool, slots: &[Polygon]) -> Vec<Piece> {
    let holes: Vec<Polygon> = pieces.iter().filter(|p| recessed(p)).filter_map(|p| p.bounds(1.0)).collect();
    let centers: Vec<(f32, f32)> = pieces.iter().filter(|p| recessed(p)).map(|p| (p.position.0 / UNIT, p.position.1 / UNIT)).collect();
    let mut frames: Vec<Polygon> = Vec::new();
    let mut out = Vec::new();
    for piece in pieces.iter().filter(|p| p.layer == GAME - 1) {
        let Some(shape) = piece.bounds(1.0) else { continue };
        let touches = |list: &[Polygon]| list.iter().any(|h| h.overlaps(&shape));
        // De proche en proche : ce qui recouvrait un mur redessiné l'est aussi, dans le même ordre,
        // sauf un décor qui cacherait la porte elle-même.
        let follows = touches(&frames) && (piece.structural || !centers.iter().any(|&c| shape.contains(c)));
        // Rien n'empêche la terre de cacher des piques rentrées.
        if !(follows || (piece.structural && touches(&holes)) || touches(slots)) {
            continue;
        }
        frames.push(shape);
        out.push(Piece { layer: GAME, ..piece.clone() });
    }
    out
}

impl Piece {
    /// Contour en unités du monde, pour les pièces de taille connue. `scale` l'élargit.
    fn bounds(&self, scale: f32) -> Option<Polygon> {
        let (w, h) = match &self.shape {
            Shape::Area { size, .. } | Shape::Resized { size, .. } | Shape::Polygon { size, .. } => *size,
            Shape::Sprite { .. } => return None,
        };
        Polygon::rectangle((self.position.0 / UNIT, self.position.1 / UNIT), (w / UNIT * scale, h / UNIT * scale), self.rotation)
    }
}

struct Parser<'a> {
    hums: Vec<Hum>,
    rooms: Vec<Room>,
    /// Les deux derniers niveaux, et le nôtre : leurs murs invisibles comptent.
    finale: bool,
    content: &'a Path,
    pools: Vec<Pool>,
    boats: Vec<Boat>,
    compass: Option<Compass>,
    steles: Vec<Stele>,
    ambients: Vec<Ambient>,
    storms: Vec<(Vec2, Vec2)>,
    falls: Vec<(Vec2, Vec2)>,
    slabs: Vec<Slab>,
    fountains: Vec<(i32, Vec2)>,
    brush_colors: HashMap<String, [f32; 4]>,
    /// Texte de Colors.xml, pour les PlayerColors.
    colors_xml: String,
    level_color: [f32; 4],
    classes: HashMap<String, Option<objects::Class>>,
    outlines: Vec<Outline>,
    solids: Vec<Solid>,
    doors: Vec<Door>,
    portals: Vec<Portal>,
    snares: Vec<Snare>,
    hazards: Vec<Hazard>,
    waypoints: Vec<Waypoint>,
    items: Vec<Item>,
    lights: Vec<Light>,
    walls: Vec<Wall>,
    fleeting: HashSet<i32>,
    crates: Vec<Crate>,
    chests: Vec<Chest>,
    suns: Vec<Sun>,
    poised: Vec<(i32, String, Vec2)>,
    skipped: HashMap<String, usize>,
    tags: HashMap<String, Vec<i32>>,
    switches: Vec<Switch>,
    zones: Vec<Zone>,
    charms: HashMap<i32, Charm>,
    veils: Vec<Veil>,
    rigs: Vec<Rig>,
    cargo: Vec<Vec<i32>>,
    stops: Vec<Stop>,
    /// Tout ce qu'un mobile entraîne : solides, place et allure.
    riders: HashMap<i32, Rider>,
    pulses: Vec<Pulse>,
    places: HashMap<String, Vec2>,
    painted: HashMap<String, Vec<(i32, [f32; 4], f32)>>,
}

impl Parser<'_> {
    fn skip(&mut self, what: &str) {
        *self.skipped.entry(what.to_string()).or_default() += 1;
    }

    /// `local` en unités du monde, `position` en pixels.
    fn add_solid(&mut self, local: Vec<(f32, f32)>, position: (f32, f32), rotation: f32, kind: Kind, climbable: bool) {
        let (s, c) = rotation.sin_cos();
        let (px, py) = (position.0 / UNIT, position.1 / UNIT);
        let world = local.iter().map(|&(x, y)| (px + x * c - y * s, py + x * s + y * c)).collect();
        if let Some(shape) = Polygon::new(world) {
            self.solids.push(Solid { shape, kind, climbable, motion: (0.0, 0.0), lift: false, surface: Default::default() });
        }
    }

    /// Forme physique d'une brosse Solid : polygone ou rectangle. Jaune : échelle.
    fn brush_collision(&mut self, e: Node, position: (f32, f32)) {
        if text(e, "Solid") != Some("true") {
            return;
        }
        let color = if text(e, "Climbable") == Some("true") { [1.0, 0.9, 0.0, 1.0] } else { [1.0, 0.1, 0.1, 1.0] };
        let local: Vec<(f32, f32)> = match child(e, "PolygonPoints") {
            Some(list) => list.children().filter(|p| p.is_element()).map(|p| (number(p, "X"), number(p, "Y"))).collect(),
            None => Outline::rectangle(number(e, "Width"), number(e, "Height")).to_vec(),
        };
        let climbable = text(e, "Climbable") == Some("true");
        let polygon = child(e, "PolygonPoints").is_some();
        let (w, h) = (number(e, "Width"), number(e, "Height"));
        // Engine : rectangle arrondi de 0,2 (réduit pour les brosses très fines).
        let shape = if polygon {
            local.clone()
        } else {
            let r = 0.2_f32.min(w / 2.0).min(h / 2.0);
            crate::physics::rounded_rectangle(w, h, r, r, 2)
        };
        // Même priorité que ApotheonGame.
        let flag = |name| text(e, name) == Some("true");
        let kind = if flag("TopOnly") {
            Kind::TopOnly
        } else if flag("VLadder") {
            Kind::VLadder { top: position.1 / UNIT - h / 2.0 }
        } else if climbable {
            Kind::Ladder
        } else if flag("isStep") {
            Kind::Step
        } else {
            Kind::Plain
        };
        self.add_solid(shape, position, number(e, "Rotation"), kind, climbable);
        if let Some(solid) = self.solids.last_mut() {
            solid.surface = match text(e, "SurfaceSound") {
                Some("GRASS") => Surface::Grass,
                Some("SHALLOW") => Surface::Shallow,
                _ => Surface::Hard,
            };
        }
        self.outlines.push(Outline::new(local, position, number(e, "Rotation"), color));
    }

    fn brush(&mut self, e: Node, layer: usize, position: (f32, f32)) -> Option<Piece> {
        self.brush_collision(e, position);
        let Some(texture) = text(e, "TextureName") else {
            self.skip("brosse sans texture");
            return None;
        };
        // La couleur nommée l'emporte sur celle enregistrée dans l'entité.
        let color = text(e, "BrushColor")
            .and_then(|name| self.brush_colors.get(name).copied())
            .or_else(|| child(e, "Color").map(rgba))
            .unwrap_or([1.0; 4]);
        Some(Piece {
            // Seules celles qu'un mobile entraîne ont besoin d'être retrouvées.
            id: text(e, "ID").and_then(|t| t.parse().ok()).filter(|id| self.riders.contains_key(id) || text(e, "Tag").is_some_and(|t| !t.trim().is_empty())).unwrap_or(0),
            layer,
            texture: texture.replace('\\', "/"),
            position,
            rotation: number(e, "Rotation"),
            flip_h: text(e, "FlippedHorizontal") == Some("true"),
            flip_v: text(e, "FlipVertical") == Some("true"),
            color,
            // Le plan GAME passe par GameObjectShader, brosses comprises.
            mode: if layer == GAME { Mode::Object } else { Mode::Plain },
            structural: (text(e, "Solid") == Some("true") && text(e, "Climbable") != Some("true")) || texture.contains("floor-cap"),
            shape: {
                let size = (number(e, "Width") * UNIT, number(e, "Height") * UNIT);
                match child(e, "PolygonPoints") {
                    Some(list) => Shape::Polygon {
                        points: list.children().filter(|p| p.is_element()).map(|p| (number(p, "X") * UNIT, number(p, "Y") * UNIT)).collect(),
                        size,
                    },
                    None => Shape::Area {
                        size,
                        stretch: text(e, "Stretch") == Some("true"),
                        scale: text(e, "Scale").and_then(|t| t.parse().ok()).filter(|s| *s > 0.0).unwrap_or(1.0),
                    },
                }
            },
        })
    }

    fn named_color(&self, name: Option<&str>) -> Option<[f32; 3]> {
        name.and_then(|n| self.brush_colors.get(n)).map(|c| [c[0], c[1], c[2]])
    }

    fn light_entity(&mut self, e: Node) {
        let (Some(position), Some(info)) = (child(e, "Position"), child(e, "LightInfo")) else { return };
        let (id, on) = (text(e, "ID").and_then(|t| t.parse().ok()).unwrap_or(0), text(info, "IsOn") != Some("false"));
        if text(e, "Disabled") == Some("true") || !(on || text(e, "Tag").is_some()) {
            return;
        }
        let color = self.named_color(text(e, "LightColor")).or_else(|| child(info, "Color").map(|c| {
            let [r, g, b, _] = rgba(c);
            [r, g, b]
        }));
        self.lights.push(Light {
            id,
            on,
            texture: format!("Lights/{}", text(e, "LightTextureName").unwrap_or("light")),
            position: (number(position, "X") * UNIT, number(position, "Y") * UNIT),
            rotation: number(info, "Angle"),
            range: number(info, "Range") * UNIT,
            color: color.unwrap_or([1.0; 3]),
            intensity: text(info, "Intensity").and_then(|t| t.parse().ok()).unwrap_or(1.0),
            additive: text(info, "m_additive") == Some("true") || text(info, "Additive") == Some("true"),
        });
    }

    /// Mobile ou point d'arrêt ; faux si l'entité sert aussi à autre chose.
    fn rig(&mut self, e: Node) -> bool {
        let (Some(classfile), Some(at)) = (text(e, "Classfile"), child(e, "Position")) else { return false };
        let at = (number(at, "X"), number(at, "Y"));
        let id = text(e, "ID").and_then(|t| t.parse().ok()).unwrap_or(0);
        let tag = text(e, "Tag").map(str::trim).filter(|t| !t.is_empty()).map(str::to_string);
        let list = |name| child(e, name).into_iter().flat_map(|l| l.children()).filter_map(|i| i.text()?.trim().parse().ok()).collect::<Vec<i32>>();
        if classfile.contains("waypoint_elevator") {
            self.stops.push(Stop { id, at, links: list("WaypointIDList"), tag });
            return true;
        }
        let motion = match classfile {
            c if c.ends_with("MoverSin") => Motion::Sway,
            c if c.starts_with("Physics\\Mover") => Motion::Glide,
            c if c.starts_with("Physics\\Spinner") || c.starts_with("Physics\\Ring") => Motion::Spin,
            c if c.starts_with("Physics\\Transformer") => Motion::Still,
            // Le bac de Charon, que seul un scénario déplace.
            c if c.contains(FERRY) || Model::of(c).is_some() => Motion::Still,
            c if c.starts_with("Elevators\\") => Motion::Lift,
            _ => return false,
        };
        let on = |name| text(e, name) == Some("true");
        // StartOn, sauf si On_EditorSet l'a éteint.
        let start = on("On") || !on("On_EditorSet");
        let mut rig = Rig::new(id, tag, motion, start, at, number(e, "Rotation"), number(e, "SpinRotation"));
        rig.sealed = on("Sealed");
        let mut cargo = list("TransformWith");
        // Un anneau et un monte-charge s'entraînent eux-mêmes.
        if motion == Motion::Lift || classfile.contains(FERRY) || Model::of(classfile).is_some() || classfile.starts_with("Physics\\Ring") {
            cargo.push(id);
        }
        if let Some(model) = Model::of(classfile) {
            self.boats.push(Boat::new(model, on("FlippedHorizontal"), self.rigs.len()));
        }
        self.rigs.push(rig);
        self.cargo.push(cargo);
        false
    }

    /// Zone à déclencheur ; faux si l'entité n'en est pas une.
    fn zone(&mut self, e: Node) -> bool {
        let (Some(class), Some(at)) = (text(e, "Classfile"), child(e, "Position")) else { return false };
        let (signal, reach) = match class.strip_prefix("Trigger\\") {
            _ if class.eq_ignore_ascii_case("Editor\\threaten_zone") => (Signal::Threat, 0.0),
            _ if class.eq_ignore_ascii_case("Editor\\hostile_zone") => (Signal::Hostile, 0.0),
            Some("trigger") => (Signal::Level, 10.0),
            Some("trigger_area") => (Signal::Level, 0.0),
            Some("worldtrigger") => (Signal::World, 10.0),
            Some("triggermusic" | "triggermusic_stay") => (Signal::Music, 10.0),
            Some("isattacker") => (Signal::Alarm, 10.0),
            _ => return false,
        };
        let words = text(e, "Trigger").map_or("", str::trim).to_string();
        if !words.is_empty() || signal.stays() {
            self.zones.push(Zone { at: (number(at, "X"), number(at, "Y")), reach, half: (number(e, "Width") / 2.0, number(e, "Height") / 2.0), words, signal });
        }
        true
    }

    /// DisableUnlessTriggered et DisableIfTriggered de la classe d'un objet.
    fn presence(&mut self, e: Node) -> Gate {
        let Some(classfile) = text(e, "Classfile") else { return Gate::default() };
        let content = self.content;
        let class = self.classes.entry(classfile.to_string()).or_insert_with(|| objects::load_class(content, classfile));
        let field = |name| class.as_ref().and_then(|c| c.text(name)).map(str::to_string);
        Gate { when: field("DisableUnlessTriggered"), unless: field("DisableIfTriggered") }
    }

    /// Renvoie les pièces d'un objet (avec sa texture centrale éventuelle) et SendToBack.
    fn object(&mut self, e: Node, layer: usize, position: (f32, f32)) -> (Vec<Piece>, bool) {
        let Some(classfile) = text(e, "Classfile") else {
            self.skip("objet sans classe");
            return (vec![], false);
        };
        let content = self.content;
        let class = self.classes.entry(classfile.to_string()).or_insert_with(|| objects::load_class(content, classfile));
        let Some(class) = class else {
            self.skip("objet de classe introuvable");
            return (vec![], false);
        };
        if let Some((_, barrier)) = [("CollidePlayer", Kind::Glass), ("CollideGiants", Kind::Ledge), ("CollideHorses", Kind::Fence), ("CollideNonScriptedCharacters", Kind::Pane)].into_iter().find(|(f, k)| class.kind() == "INVISIBLEWALL" && class.flag(f) && (*k != Kind::Pane || self.finale)) {
            let (w, h, solid) = (number(e, "Width"), number(e, "Height"), self.solids.len());
            let id = text(e, "ID").and_then(|t| t.parse().ok()).unwrap_or(0);
            self.add_solid(Outline::rectangle(w, h).to_vec(), position, number(e, "Rotation"), barrier, false);
            if self.solids.len() > solid {
                self.walls.push(Wall { id, solid, center: (position.0 / UNIT, position.1 / UNIT), toughness: None, broken: false, breaks: String::new() });
            }
            return (vec![], false);
        }
        let half = (number(e, "Width") / 2.0, number(e, "Height") / 2.0);
        match class.kind() {
            "LIGHTNINGAREA" => self.storms.push(((position.0 / UNIT, position.1 / UNIT), half)),
            "AMBIENTZONE" => {
                let share = |name, usual| text(e, name).and_then(|v| v.parse().ok()).unwrap_or(usual);
                self.rooms.push(Room { at: (position.0 / UNIT, position.1 / UNIT), half, inside: share("AmbientZone_In", 1.0), outside: share("AmbientZone_Out", 0.4) });
            }
            "FALLZONE" => self.falls.push(((position.0 / UNIT, position.1 / UNIT), half)),
            _ => {}
        }
        if class.flag("NoDraw") || class.flag("EditorOnly") || class.flag("MapOnly") || matches!(class.kind(), "DEBUGTEXT" | "MAPTEXT") {
            return (vec![], false);
        }
        let on = |name| text(e, name) == Some("true");
        let door = matches!(class.kind(), "DOOR" | "ACHERON_DOOR") && class.flag("Solid");
        // Seuls les pans de décor : les meubles cassables n'arrêtent pas le joueur ici.
        let wall = class.flag("BreakableBody") && class.flag("CharacterCollide") && class.flag("Tile") && class.flag("Solid");
        let lift = class.kind() == "ELEVATOR";
        let upright = matches!(class.kind(), "SWITCH" | "TARGETSWITCH" | "WEIGHTSWITCH") || class.flag("IgnoreTransformRotation");
        let wall_kind = if class.flag("TopOnly") { Kind::TopOnly } else { Kind::Plain };
        let toughness = class.number("BodyTotalStength").filter(|_| class.kind() != "DESTROYABLE");
        // Objet lumineux (feu, lampe) : la couleur nommée l'emporte sur celle de la classe.
        // On_EditorSet : éteinte à dessein, jusqu'à ce qu'un événement l'allume.
        let glows = text(e, "On") == Some("true") || (class.flag("StartOn") && text(e, "On_EditorSet") != Some("true"));
        let id: i32 = text(e, "ID").and_then(|t| t.parse().ok()).unwrap_or(0);
        if let Some(cue) = class.text("AmbientSound").filter(|s| !s.is_empty() && layer == GAME && !class.flag("UseOnPickup")) {
            let bank = if class.flag("AmbientSound_AmbientSoundbank") { Bank::Ambient } else { Bank::Effects };
            self.hums.push(Hum { id, bank, cue: cue.to_string(), at: (position.0 / UNIT, position.1 / UNIT), volume: 1.0, depth: DEPTH, flat: false, gaps: None, next: 0.0, on: glows, room: None, heard: 1.0 });
        }
        // Éteint, il n'est gardé que si un événement peut l'allumer.
        let light = class.text("LightInfo.TextureName").filter(|_| glows || text(e, "Tag").is_some()).map(|texture| {
            let channel = |c| class.number(&format!("LightInfo.Color.{c}")).unwrap_or(255.0) / 255.0;
            let range = Some(number(e, "LightRange")).filter(|r| *r > 0.0).or_else(|| class.number("LightInfo.Range"));
            let named = text(e, "LightColor").or_else(|| class.text("LightColor"));
            Light {
                id,
                on: glows,
                texture: texture.replace('\\', "/").replace("//", "/"),
                position,
                rotation: 0.0,
                range: range.unwrap_or(1.0) * UNIT,
                color: named.and_then(|n| self.brush_colors.get(n)).map_or_else(|| ["R", "G", "B"].map(channel), |c| [c[0], c[1], c[2]]),
                intensity: class.number("LightInfo.Intensity").unwrap_or(1.0),
                additive: false,
            }
        });
        self.lights.extend(light);
        let side = class.flag("SideDoor");
        // Piège tendu : il vit avec les projectiles, pas avec le décor.
        let set = (class.flag("CharacterStickOnTouch") && on("On")) || (class.number("RemoveOnCharacterHitDistance").is_some() && on("On_EditorSet"));
        if set && layer == GAME && class.kind() == "WEAPON" {
            self.snares.push(Snare { id, classfile: inventory::path(classfile), position: (position.0 / UNIT, position.1 / UNIT), rotation: number(e, "Rotation") });
            return (vec![], false);
        }
        // Lu ici : `class` n'est plus emprunté quand on ajoute les solides.
        let display_name = class.text("Displayname").unwrap_or(classfile).to_string();
        let leads = match class.kind() {
            // Levels.cs : sans ToLevelname, Trigger donne le niveau.
            // Au Léthé, c'est le scénario qui dit où.
            "LEVELDOOR" if classfile.contains("door-lethe") => Some(Leads::Level("Hades-lethe".to_string())),
            "LEVELDOOR" => text(e, "ToLevelname").or_else(|| text(e, "Trigger")).map(|t| Leads::Level(t.to_string())),
            "SAMELEVELDOOR" => Some(Leads::Here),
            _ => None,
        };
        // Les objets à contour TextureGeom sont approchés par leur rectangle.
        if class.flag("Solid") {
            let (w, h) = (number(e, "Width"), number(e, "Height"));
            let cyan = [0.0, 0.9, 1.0, 1.0];
            let shape = if class.flag("EclipseBody") {
                Outline::new(Outline::ellipse(w, h), position, number(e, "Rotation"), cyan)
            } else {
                Outline::new(Outline::rectangle(w, h), position, number(e, "Rotation"), cyan)
            };
            self.outlines.push(shape);
        }
        let path = |name: &str| format!("GameObjects/{}", name.replace("\\\\", "\\").replace('\\', "/"));
        let texture = if !class.random_textures.is_empty() {
            let selected = text(e, "SelectedRandomTexture").filter(|t| !t.is_empty());
            Some(path(selected.unwrap_or_else(|| {
                &class.random_textures[objects::dotnet_random(id, class.random_textures.len())]
            })))
        } else if class.text("Texture").is_some() || class.text("OutOfHandTexture").is_some() {
            text(e, "TextureName").map(|t| t.replace('\\', "/")).or_else(|| class.text("Texture").map(path))
        } else {
            None
        };
        let entity_color = child(e, "Color").map(rgba).unwrap_or([1.0; 4]);
        let color = if class.kind() == "BOAT" {
            self.level_color
        } else if layer != GAME {
            entity_color
        } else {
            let state = State {
                locked: on("Locked"),
                sealed: on("Sealed"),
                on: on("On"),
                on_editor_set: on("On_EditorSet"),
                used_saved: on("UsedSaved"),
                empty: child(e, "ObjectsContained").is_none_or(|n| !n.children().any(|c| c.is_element())),
            };
            let named = objects::state_color(class, &state).and_then(|name| player_color(&self.colors_xml, name));
            let [r, g, b] = named.map_or([1.0; 3], |c| c.map(|v| f32::from(v) / 255.0));
            [r, g, b, entity_color[3]]
        };
        let size = (number(e, "Width") * UNIT, number(e, "Height") * UNIT);
        let scale = class.number("Scale").unwrap_or(1.0);
        let origin = if class.flag("Solid") && class.flag("TextureGeom") && !class.flag("TextureGeomExactCenter") {
            // CollisionTexture : le centre du bac est celui de sa coque, sans le mât.
            let (x, y) = if classfile.contains(FERRY) { (-43.1, 29.4) } else { Model::of(classfile).map_or((0.0, 0.0), |m| m.offset) };
            Origin::Outline(class.number("CollisionOffset.X").unwrap_or(0.0) + x, class.number("CollisionOffset.Y").unwrap_or(0.0) + y)
        } else {
            Origin::Center
        };
        let shape = if class.flag("Tile") {
            Shape::Area { size, stretch: false, scale: 1.0 }
        } else if class.flag("EditorResizeable") {
            Shape::Resized { size, origin }
        } else {
            Shape::Sprite { scale, origin }
        };
        let rotation = number(e, "Rotation");
        let (s, c) = rotation.sin_cos();
        let (ox, oy) = (class.number("TextureOffset.X").unwrap_or(0.0), class.number("TextureOffset.Y").unwrap_or(0.0));
        let drawn = if class.flag("Tile") { position } else { (position.0 + ox * c - oy * s, position.1 + ox * s + oy * c) };
        let piece = |texture, shape| Piece {
            id,
            layer,
            texture,
            position: drawn,
            rotation,
            flip_h: on("FlippedHorizontal"),
            flip_v: on("FlipVertical"),
            color,
            mode: if layer == GAME { Mode::Object } else { Mode::Plain },
            shape,
            structural: false,
        };
        let mut pieces = Vec::new();
        match texture {
            Some(texture) => pieces.push(piece(texture, shape)),
            None => *self.skipped.entry("objet sans texture".to_string()).or_default() += 1,
        }
        if let Some(center) = class.text("CenterTexture") {
            pieces.push(piece(path(center), Shape::Sprite { scale, origin: Origin::Center }));
        }
        let send_to_back = class.flag("SendToBack") && layer == GAME;
        let (w, h) = (number(e, "Width"), number(e, "Height"));
        let flag = |name| text(e, name) == Some("true");
        let coins = class.number("CoinAmount").is_some_and(|n| n > 0.0);
        let meal = class.flag("UseOnPickup") && class.number("HealthAmount").is_some_and(|n| n > 0.0);
        let mends = class.flag("UseOnPickup") && class.number("ArmorAmount").is_some_and(|n| n > 0.0);
        let wearable = (inventory::collectable(class) || coins || meal || mends) && layer == GAME;
        let contents: Vec<String> = child(e, "ObjectsContained").into_iter().flat_map(|o| o.children()).filter_map(|s| s.text()).map(str::trim).filter(|t| !t.is_empty()).map(str::to_string).collect();
        let helm = class.kind() == "COMPASS";
        // « signpost01 », sans texte, n'est qu'un décor.
        let quote = class.text("ItemInfo").filter(|t| class.kind() == "SIGNPOST" && layer == GAME && !t.trim().is_empty());
        let quote = quote.map(|t| [t, class.text("Signature").unwrap_or(""), class.text("SignTextureName").unwrap_or("")].map(|t| t.trim().to_string()));
        // OFunc.Break.
        let breaks = class.text("BreakSoundEffect").filter(|s| !s.is_empty()).map_or_else(
            || {
                match class.text("BreakEffect") {
                    Some("STONE") => "fx_stone_break",
                    Some("CLAY") => "FX_Clay_break",
                    Some("ROCK") => "FX_Rock_Break",
                    Some("METAL") if w > 3.0 => "fx_metallarge_break",
                    Some("METAL") => "fx_metal_break",
                    Some("MEAT") => "PhysGore_FromBody",
                    Some("PLANT") => "fx_break_plant",
                    Some("FIREPIT") => "FX_Campfire_Destroy",
                    Some("NONE") => "",
                    _ => "FX_Wood_Break",
                }
                .to_string()
            },
            str::to_string,
        );
        let bounds = {
            let (s, c) = rotation.sin_cos();
            ((c * w).abs() + (s * h).abs(), (s * w).abs() + (c * h).abs())
        };
        let lock = Lock {
            locked: flag("Locked"),
            // Seul le scénario lève une porte de l'Achéron.
            sealed: flag("Sealed") || class.kind() == "ACHERON_DOOR",
            // TriggerSealed : aucune clé n'y fait rien.
            key: text(e, "Key").map(str::trim).filter(|k| !k.is_empty() && !flag("TriggerSealed")).map(str::to_string),
        };
        if layer == GAME {
            self.hazards.extend(Hazard::read(class, classfile, id, (position.0 / UNIT, position.1 / UNIT), (w, h), rotation));
        }
        let trip = match class.kind() {
            "SWITCH" => Some(Trip::Lever),
            "TARGETSWITCH" => Some(Trip::Target),
            "WEIGHTSWITCH" => Some(Trip::Weight),
            "CONCH" => Some(Trip::Horn),
            "QUAKESTONE" => Some(Trip::Stone),
            _ => None,
        };
        let words = text(e, "Trigger").map(str::trim).filter(|t| !t.is_empty());
        let area = Polygon::rectangle((position.0 / UNIT, position.1 / UNIT), (w, h), rotation);
        let spot = (position.0 / UNIT, position.1 / UNIT);
        if let (Some(Trip::Weight), None, GAME) = (trip, words, layer) {
            self.slabs.push(Slab { id, at: spot, half: (w / 2.0, h / 2.0), down: 0.0 });
        }
        if class.kind() == "MOON_FOUNTAIN" {
            self.fountains.push((id, spot));
            self.ambients.extend(class.text("ParticleEffect").map(|e| Ambient { id, effect: e.to_string(), at: spot, period: 0.0, on: on("On"), age: 0.0 }));
        }
        if let (Some(kind), Some(words), Some(zone), GAME) = (trip, words, area, layer) {
            let pulled = flag("Sealed");
            self.switches.push(Switch {
                id,
                kind,
                position,
                size: bounds,
                zone,
                words: words.to_string(),
                world: class.text("TriggerType") == Some("WORLDTRIGGER"),
                pulled,
                returns: class.flag("SwitchAllowTurnOff"),
                rotation,
                turn: if pulled { LEVER_TURN } else { 0.0 },
            });
        } else if layer == GAME {
            // Sans ToLevelname, le Trigger d'une porte de niveau est sa destination.
            let words = words.filter(|_| class.kind() != "LEVELDOOR" || text(e, "ToLevelname").is_some()).map(str::to_string);
            let cue = ["BrokenEvent", "UnlockedEvent"].iter().any(|n| class.has(n)).then(|| Cue::load(self.content, classfile));
            let (broken, unlocked) = cue.map_or((None, None), |c| (c.broken, c.unlocked));
            if words.is_some() || broken.is_some() || unlocked.is_some() {
                self.charms.insert(id, Charm { words, broken, unlocked });
            }
        }
        if class.kind() == "LOCKBOX" && layer == GAME {
            let used = flag("UsedSaved");
            self.chests.push(Chest { id, position, size: bounds, lock: lock.clone(), contents: (used || !contents.is_empty()).then(|| contents.clone()) });
        }
        // Engine.cs : sans BodyTotalStength, 25 par unité de surface.
        let zone = Polygon::rectangle((position.0 / UNIT, position.1 / UNIT), (w, h), rotation);
        if let Some(zone) = zone.filter(|_| layer == GAME && !wall && (class.flag("ApolloHeal") || matches!(class.kind(), "BASIC" | "HERACLES_STATUE" | "WINE_POT" | "APOLLO_MACHINE")) && class.flag("BreakableBody") && class.flag("Solid")) {
            let center = (position.0 / UNIT, position.1 / UNIT);
            let spill = Spill {
                at: center,
                table: class.text("ItemSpawnType").map(str::to_string),
                rate: class.number("ItemSpawnTypeDropRate").unwrap_or(1.0),
                contents,
                always: class.drops.clone(),
            };
            let toughness = class.number("BodyTotalStength").filter(|n| *n > 0.0).unwrap_or(w * h * 25.0);
            self.crates.push(Crate { breaks: breaks.clone(), id, zone, center, half: (bounds.0 / 2.0, bounds.1 / 2.0), toughness, spill, fixed: matches!(class.kind(), "HERACLES_STATUE" | "APOLLO_MACHINE") || class.flag("ApolloHeal") || class.flag("Static") || class.flag("Rope"), fall: None, sunk: 0.0 });
        }
        if classfile.contains("drop_boulder") && layer == GAME {
            self.poised.push((id, inventory::path(classfile), spot));
        }
        if class.flag("ApolloHeal") && layer == GAME {
            self.suns.push(Sun { id, at: spot, away: None });
        }
        if let Some(rider) = self.riders.get_mut(&id) {
            (rider.upright, rider.thing) = (upright, true);
        }
        if lift && layer == GAME {
            let solid = self.solids.len();
            self.add_solid(Outline::rectangle(w, h).to_vec(), position, rotation, Kind::Plain, false);
            self.solids[solid..].iter_mut().for_each(|s| s.lift = true);
        }
        if classfile.contains(FERRY) && layer == GAME {
            // Relevé sur boat-ferry01-collision, par rapport à son centre : proue, pont, escalier et poupe.
            // (milieu, dessus), largeur, pente.
            let side = if on("FlippedHorizontal") { -1.0 } else { 1.0 };
            for ((x, top), w, slope) in [((-24.0, -1.9), 10.4, 0.0), ((-7.1, -1.26), 23.4, 0.0), ((7.0, -3.05), 6.2, -0.62), ((15.7, -4.84), 12.6, 0.0)] {
                let center = (position.0 + side * x * UNIT, position.1 + (top + 0.5) * UNIT);
                self.add_solid(Outline::rectangle(w, 1.0).to_vec(), center, side * slope, Kind::Plain, false);
            }
        }
        if let Some(model) = Model::of(classfile).filter(|_| layer == GAME) {
            for part in model.parts(on("FlippedHorizontal")) {
                self.add_solid(part, position, rotation, Kind::Hull, false);
            }
        }
        if let Some([text, signature, picture]) = quote {
            self.steles.push(Stele { id, position, size: bounds, text, signature, picture, image: None });
        }
        if helm {
            self.compass = Some(Compass { id, position, size: bounds });
            if let Some(rider) = self.riders.get_mut(&id) {
                rider.thing = true;
            }
        }
        if door {
            let solid = self.solids.len();
            self.add_solid(Outline::rectangle(w, h).to_vec(), position, rotation, Kind::Plain, false);
            if self.solids.len() > solid {
                self.doors.push(Door { id, solid, side, length: h, opening: false, risen: 0.0, lock: lock.clone() });
            }
        }
        if wall && layer == GAME {
            let solid = self.solids.len();
            self.add_solid(Outline::rectangle(w, h).to_vec(), position, rotation, wall_kind, false);
            if self.solids.len() > solid {
                let center = (position.0 / UNIT, position.1 / UNIT);
                self.walls.push(Wall { id, solid, center, toughness, broken: false, breaks: breaks.clone() });
            }
        }
        if wearable {
            // Boîte englobante : les armes de râtelier sont couchées.
            self.items.push(Item { id, classfile: classfile.to_string(), name: display_name, position, size: bounds });
        }
        if let Some(leads) = leads {
            self.portals.push(Portal {
                id,
                leads,
                door_id: text(e, "DoorID").unwrap_or("0").to_string(),
                position,
                size: (w, h),
                lock,
            });
        }
        (pieces, send_to_back)
    }
}

/// Fond de la mer sous un bateau, s'il est à sa portée.
fn bed(solids: &[Solid], at: Vec2) -> Option<f32> {
    let under = solids.iter().filter(|s| s.kind == Kind::Plain).filter_map(|s| s.shape.entry(at, (at.0, at.1 + 15.0)));
    under.filter(|(_, n)| n.1 < -0.3).map(|(t, _)| at.1 + 15.0 * t).min_by(f32::total_cmp)
}

/// Les <Map> du jeu, puis celles de nos scènes.
pub fn maps(content: &Path) -> String {
    let read = |name| find(content, name).and_then(|p| fs::read_to_string(p).ok()).unwrap_or_default();
    read("Settings/Singleplayer.xml") + &read("Settings/Bonus.xml")
}

/// Ce que dit Singleplayer.xml d'un niveau, dans cette balise.
pub fn map_field(maps: &str, name: &str, tag: &str) -> Option<String> {
    let field = |block: &str, tag: &str| Some(block.split_once(&format!("<{tag}>"))?.1.split_once('<')?.0.trim().to_string());
    let maps = character::without_comments(maps);
    let found = maps.split("<Map>").skip(1).filter_map(|b| b.split_once("</Map>")).find(|(b, _)| field(b, "FileName").is_some_and(|f| f.eq_ignore_ascii_case(name)));
    found.and_then(|(b, _)| field(b, tag))
}

/// Engine.AddPrefab : remplace chaque BOAT_PREFAB par ce qu'il contient, ou par rien si le niveau n'y a pas droit.
/// `reversed` (SeaReverseBoat) retourne le navire du joueur.
fn with_prefabs(content: &Path, xml: &str, name: &str, reversed: bool) -> Result<String, Box<dyn Error>> {
    let doc = Document::parse(xml)?;
    let mut out = xml.to_string();
    for e in child(doc.root_element(), "Entities").into_iter().flat_map(|e| e.children()).collect::<Vec<_>>().into_iter().rev() {
        let Some(class) = text(e, "Classfile").filter(|c| c.contains("Prefab")).and_then(|c| objects::load_class(content, c)).filter(|c| c.kind() == "BOAT_PREFAB") else { continue };
        let (Some(file), Some(at)) = (class.text("Prefab"), child(e, "Position")) else { continue };
        let at = (number(at, "X"), number(at, "Y"));
        let here = class.text("PrefabIsTriggered").is_none_or(|w| w.split("||").any(|w| w.trim().eq_ignore_ascii_case(name)));
        let flip = reversed && file.ends_with("BoatPrefab");
        let mut inside = String::new();
        if here {
            let path = find(content, &format!("Prefabs/{file}.xml")).ok_or_else(|| format!("introuvable : {file}"))?;
            let prefab = fs::read_to_string(path)?;
            let prefab = prefab.trim_start_matches('\u{feff}');
            let doc = Document::parse(prefab)?;
            for one in child(doc.root_element(), "Entities").into_iter().flat_map(|e| e.children()).filter(|e| e.is_element()) {
                let (Some(place), Some(by)) = (child(one, "Position"), child(one, "PrefabOffset")) else { continue };
                let (x, y) = (number(by, "X"), number(by, "Y"));
                let (whole, spot) = (one.range(), place.range());
                let after = &prefab[spot.end..whole.end];
                let after = match flip && one.attribute(("http://www.w3.org/2001/XMLSchema-instance", "type")) == Some("GameObject") {
                    true if after.contains("<FlippedHorizontal>true") => after.replace("<FlippedHorizontal>true", "<FlippedHorizontal>false"),
                    true => after.replace("<FlippedHorizontal>false", "<FlippedHorizontal>true"),
                    false => after.to_string(),
                };
                let x = at.0 + if flip { -x } else { x };
                inside += &format!("{}<Position><X>{x}</X><Y>{}</Y></Position>{after}", &prefab[whole.start..spot.start], at.1 + y);
            }
        }
        out.replace_range(e.range(), &inside);
    }
    Ok(out)
}

impl Level {
    pub fn load(content: &Path, name: &str) -> Result<Level, Box<dyn Error>> {
        let read = |relative: &str| -> Result<Vec<u8>, Box<dyn Error>> {
            let path = find(content, relative).ok_or_else(|| format!("introuvable dans {} : {relative}", content.display()))?;
            Ok(fs::read(path)?)
        };
        let colors_xml = String::from_utf8(read("Settings/Colors.xml")?)?;
        // BaseLevel : plusieurs coins de mer partagent le même niveau.
        let maps = maps(content);
        let base = map_field(&maps, name, "BaseLevel").unwrap_or_else(|| name.to_string());
        let xml = String::from_utf8(read(&format!("Levels/{base}.xml"))?)?;
        let xml = with_prefabs(content, xml.trim_start_matches('\u{feff}'), name, map_field(&maps, name, "SeaReverseBoat").as_deref() == Some("true"))?;
        let doc = Document::parse(&xml)?;
        let root = doc.root_element();
        let color = child(root, "Color").map(rgba).unwrap_or([0.0, 0.0, 0.0, 1.0]);
        let mut parser = Parser {
            hums: Vec::new(),
            rooms: Vec::new(),
            finale: matches!(name.to_lowercase().as_str(), "village-zeus" | "village-end" | "troie-duel"),
            content,
            pools: Vec::new(),
            boats: Vec::new(),
            compass: None,
            steles: vec![],
            ambients: Vec::new(),
            storms: Vec::new(),
            falls: Vec::new(),
            slabs: Vec::new(),
            fountains: Vec::new(),
            brush_colors: brush_colors(&colors_xml)?,
            colors_xml,
            level_color: color,
            classes: HashMap::new(),
            outlines: Vec::new(),
            solids: Vec::new(),
            doors: Vec::new(),
            portals: Vec::new(),
            items: Vec::new(),
            snares: Vec::new(),
            hazards: Vec::new(),
            waypoints: Vec::new(),
            lights: Vec::new(),
            walls: Vec::new(),
            fleeting: HashSet::new(),
            crates: Vec::new(),
            chests: Vec::new(),
            suns: Vec::new(),
            poised: Vec::new(),
            tags: HashMap::new(),
            switches: Vec::new(),
            zones: Vec::new(),
            charms: HashMap::new(),
            veils: Vec::new(),
            rigs: Vec::new(),
            cargo: Vec::new(),
            stops: Vec::new(),
            riders: HashMap::new(),
            pulses: Vec::new(),
            places: HashMap::new(),
            painted: HashMap::new(),
            skipped: HashMap::new(),
        };

        let mut pieces = Vec::new();
        let mut back = Vec::new();
        let mut placed = Vec::new();
        let entities = child(root, "Entities").into_iter().flat_map(|e| e.children());
        let entities: Vec<Node> = entities.filter(|e| e.has_tag_name("Entity")).collect();
        let mut spawners = Vec::new();
        for e in entities.iter().filter(|e| text(**e, "Classfile").is_some()) {
            if let Some(at) = child(*e, "Position").map(|p| (number(p, "X"), number(p, "Y"))) {
                for name in ["ID", "Tag"].iter().filter_map(|n| text(*e, n)).map(str::trim).filter(|n| !n.is_empty()) {
                    parser.places.entry(name.to_string()).or_insert(at);
                }
            }
            parser.rig(*e);
            if let (Some(class), Some(at)) = (text(*e, "Classfile").filter(|c| c.starts_with("Spawner")), child(*e, "Position")) {
                spawners.extend(Spawner::load(content, class, (number(at, "X"), number(at, "Y")), number(*e, "Width")));
            }
        }
        parser.riders = parser.cargo.iter().flatten().map(|id| (*id, Rider::default())).collect();
        for e in entities {
            let kind = e.attribute(("http://www.w3.org/2001/XMLSchema-instance", "type")).unwrap_or("?");
            if let (Some(tag), Some(id)) = (text(e, "Tag").map(str::trim).filter(|t| !t.is_empty()), text(e, "ID").and_then(|t| t.parse().ok())) {
                parser.tags.entry(tag.to_string()).or_default().push(id);
            }
            if kind == "Character" {
                let Some(position) = child(e, "Position") else { continue };
                let position = (number(position, "X") * UNIT, number(position, "Y") * UNIT);
                let (w, h) = (number(e, "Width"), number(e, "Height"));
                if text(e, "Classname") == Some(NIKANDREOS) {
                    // VillageEnd.cs : c'est le joueur, déjà géant ; l'homme part de ses pieds.
                    let position = (position.0, position.1 + (h - 7.25) / 2.0 * UNIT);
                    placed.push(Placed { class: "Player".to_string(), id: 0, position, facing_left: text(e, "FacingLeft") == Some("true"), skinfile: None, state: "UP".to_string(), size: (3.5, 7.25), rotation: 0.0, items: vec![], respawn: false, mood: String::new(), tag: None, disabled: false, own: String::new(), pool: None });
                    continue;
                }
                // Corps du jeu : ellipse de la taille de l'entité.
                if text(e, "Classname") != Some("Player") {
                    parser.outlines.push(Outline::new(Outline::ellipse(w / 2.0, h / 2.0), position, 0.0, [1.0; 4]));
                }
                if let Some(rider) = text(e, "ID").and_then(|t| t.parse().ok()).and_then(|id: i32| parser.riders.get_mut(&id)) {
                    rider.spot = position;
                }
                placed.push(Placed {
                    class: text(e, "Classname").unwrap_or("").to_string(),
                    id: text(e, "ID").and_then(|t| t.parse().ok()).unwrap_or(0),
                    position,
                    facing_left: text(e, "FacingLeft") == Some("true"),
                    size: (w, h),
                    rotation: number(e, "Rotation"),
                    items: child(e, "StartingObjects").into_iter().flat_map(|o| o.children()).filter_map(|s| s.text()).map(str::trim).filter(|t| !t.is_empty()).map(str::to_string).collect(),
                    respawn: text(e, "Respawn") == Some("true"),
                    state: text(e, "State").unwrap_or("UP").to_string(),
                    mood: text(e, "AIState").unwrap_or("NONE").to_string(),
                    tag: text(e, "Tag").map(str::trim).filter(|t| !t.is_empty()).map(str::to_string),
                    disabled: text(e, "Disabled") == Some("true"),
                    own: text(e, "Triggered").unwrap_or("").trim().to_string(),
                    pool: None,
                    skinfile: text(e, "Skinfile").filter(|t| !t.is_empty()).map(|t| t.replace('\\', "/")),
                });
                continue;
            }
            if kind == "Light" {
                parser.light_entity(e);
                continue;
            }
            if text(e, "Classfile").is_some_and(|c| c.starts_with("Editor\\waypoint")) {
                parser.waypoints.extend(waypoint(e));
                continue;
            }
            if kind == "SoundEffectEnt" {
                let (Some(cue), Some(at)) = (text(e, "SoundCue").map(str::trim).filter(|c| !c.is_empty()), child(e, "Position")) else { continue };
                let (low, high) = (number(e, "MinRan"), number(e, "MaxRan"));
                parser.hums.push(Hum {
                    id: text(e, "ID").and_then(|t| t.parse().ok()).unwrap_or(0),
                    bank: Bank::Ambient,
                    cue: cue.to_string(),
                    at: (number(at, "X"), number(at, "Y")),
                    volume: text(e, "Volume").and_then(|v| v.parse().ok()).unwrap_or(1.0),
                    depth: number(e, "Distance"),
                    flat: text(e, "Not3d") == Some("true"),
                    gaps: Some((low, high)).filter(|g| g.1 > 0.0),
                    next: 0.0,
                    on: text(e, "Disabled") != Some("true"),
                    room: None,
                    heard: 1.0,
                });
                continue;
            }
            if kind == "ParticleEnt" {
                let (Some(effect), Some(at)) = (text(e, "ParticleFile"), child(e, "Position")) else { continue };
                let (id, at) = (text(e, "ID").and_then(|t| t.parse().ok()).unwrap_or(0), (number(at, "X"), number(at, "Y")));
                // Ceux des plans lointains suivraient un autre défilement : laissés de côté.
                if text(e, "Layer") == Some("GAME") || text(e, "Layer") == Some("FOREGROUND") {
                    parser.ambients.push(Ambient { id, effect: effect.trim().to_string(), at, period: number(e, "MinTriggerPeriod"), on: text(e, "Disabled") != Some("true"), age: 0.0 });
                } else {
                    parser.skip("ParticleEnt d'un autre plan");
                }
                if let Some(rider) = parser.riders.get_mut(&id) {
                    rider.spot = (at.0 * UNIT, at.1 * UNIT);
                }
                continue;
            }
            if kind != "Brush" && kind != "GameObject" {
                parser.skip(kind);
                continue;
            }
            if kind == "GameObject" && text(e, "Disabled") != Some("true") && parser.zone(e) {
                continue;
            }
            let gate = parser.presence(e);
            // Les ruines des statues (« s- ») attendent leur heure, invisibles.
            let ruin = text(e, "NonVisible") == Some("true") && kind == "Brush" && text(e, "Tag").is_some_and(|t| t.starts_with("s-") || t == "darkness");
            if (text(e, "NonVisible") == Some("true") && !ruin) || (text(e, "Disabled") == Some("true") && gate.is_free()) {
                continue;
            }
            let layer = text(e, "Layer").and_then(|l| LAYERS.iter().position(|(n, _)| *n == l));
            let (Some(layer), Some(position)) = (layer, child(e, "Position")) else {
                parser.skip("élément d'éclairage ou incomplet");
                continue;
            };
            let position = (number(position, "X") * UNIT, number(position, "Y") * UNIT);
            let (id, solid) = (text(e, "ID").and_then(|t| t.parse::<i32>().ok()).unwrap_or(0), parser.solids.len());
            let tag = text(e, "Tag").map(str::trim).filter(|t| !t.is_empty());
            if kind == "Brush" && text(e, "isWater") == Some("true") {
                let half = (number(e, "Width") / 2.0, number(e, "Height") / 2.0);
                parser.pools.push(Pool { id, at: (position.0 / UNIT, position.1 / UNIT), half, poison: text(e, "isPoison") == Some("true") });
            }
            if kind == "Brush" {
                let mut brush = parser.brush(e, layer, position);
                if tag == Some("darkness") {
                    // ApolloUpdate : Color.Black.
                    brush.iter_mut().for_each(|p| p.color = [0.0, 0.0, 0.0, 1.0]);
                }
                if let (Some(tag), Some(piece)) = (tag, brush.iter().next()) {
                    parser.painted.entry(tag.to_string()).or_default().push((piece.id, piece.color, if ruin { 0.0 } else { 1.0 }));
                }
                if ruin {
                    brush.iter_mut().for_each(|p| p.color = [0.0; 4]);
                }
                pieces.extend(brush);
            } else {
                if text(e, "Respawn") == Some("true") || text(e, "Reset") == Some("true") {
                    parser.fleeting.extend(text(e, "ID").and_then(|t| t.parse::<i32>().ok()));
                }
                if !gate.is_free() {
                    parser.veils.push(Veil { id: text(e, "ID").and_then(|t| t.parse().ok()).unwrap_or(0), gate, away: None });
                }
                if text(e, "Classfile") == Some("Editor\\fade_out") {
                    parser.pulses.push(Pulse { id, tag: tag.unwrap_or_default().to_string(), at: (position.0 / UNIT, position.1 / UNIT), on: text(e, "On") == Some("true"), dark: 0, rising: true });
                }
                let (mut object, send_to_back) = parser.object(e, layer, position);
                let boat = text(e, "Classfile").is_some_and(|c| Model::of(c).is_some());
                if boat && layer == GAME {
                    // ApotheonGame : les bateaux passent derrière l'eau.
                    object.iter_mut().for_each(|p| p.layer = GAME - 1);
                }
                if send_to_back || boat {
                    back.push(object);
                } else {
                    pieces.extend(object);
                }
            }
            if let Some(rider) = parser.riders.get_mut(&id) {
                (rider.solids, rider.spot) = ((solid, parser.solids.len() - solid), position);
            }
        }
        // Engine insère chaque SendToBack en tête du plan : le dernier finit derrière les autres.
        let mut ordered: Vec<Piece> = back.into_iter().rev().flatten().collect();
        ordered.append(&mut pieces);
        // Portes et murs craquelés passent sous les murs du décor.
        let recessed = |p: &Piece| {
            p.layer == GAME && p.id != 0 && (parser.portals.iter().any(|d| d.id == p.id) || parser.doors.iter().any(|d| d.id == p.id) || parser.walls.iter().any(|w| w.id == p.id))
        };
        let rising = |p: &Piece| p.layer == GAME && parser.hazards.iter().any(|h| h.id == p.id && !h.turns());
        // TrapBladeUpdate : une lame passe au plan FOREGROUND, à la couleur du niveau.
        for piece in ordered.iter_mut().filter(|p| parser.hazards.iter().any(|h| h.id == p.id && h.turns())) {
            (piece.layer, piece.mode, piece.color) = (GAME - 1, Mode::Plain, parser.level_color);
        }
        ordered.sort_by_key(|p| (p.layer, p.layer == GAME && !recessed(p) && !rising(p)));
        let slots: Vec<Polygon> = parser.hazards.iter().filter_map(Hazard::slot).collect();
        let inserted = frame_over(&ordered, recessed, &slots);
        let at = ordered.iter().position(|p| p.layer > GAME || (p.layer == GAME && !recessed(p) && !rising(p))).unwrap_or(ordered.len());
        ordered.splice(at..at, inserted);

        // Textures : le fichier s'il est là, sinon (brosses) la découpe de l'atlas.
        let atlas = find(content, "packed_brushes_dict.xnb")
            .map(|p| -> Result<_, Box<dyn Error>> {
                let dict = tdict::read(&fs::read(p)?)?;
                let image = xnb::read_texture(&read(&format!("{}.xnb", dict.atlas))?)?;
                Ok((dict, image))
            })
            .transpose()?;
        let mut images = HashMap::new();
        let mut textures = Vec::new();
        // Les animaux du Léthé changent de porte à chaque passage.
        let signs: Vec<String> = if name.eq_ignore_ascii_case("hades-lethe") { LETHE.iter().flat_map(|a| [door_of(a), statue_of(a)]).collect() } else { vec![] };
        for texture in ordered.iter().map(|p| &p.texture).chain(&signs) {
            if images.contains_key(texture) {
                continue;
            }
            let file = find(content, &format!("{texture}.xnb")).and_then(|p| fs::read(p).ok()).or_else(|| {
                // Repli : Content/Lights porte les mêmes noms que les halos de Content/Brushes.
                let name = texture.strip_prefix("Brushes/").filter(|n| n.starts_with("light"))?;
                fs::read(find(content, &format!("Lights/{name}.xnb"))?).ok()
            });
            let loaded = match file.map(|data| xnb::read_texture(&data)) {
                Some(Ok(t)) => Some(t),
                other => {
                    if let Some(Err(e)) = other {
                        eprintln!("{texture}.xnb illisible : {e}");
                    }
                    let name = texture.strip_prefix("Brushes/");
                    name.zip(atlas.as_ref()).and_then(|(n, (dict, a))| dict.entries.get(n).and_then(|b| untrim(a, b)))
                }
            };
            if let Some(t) = loaded {
                images.insert(texture.clone(), Image { index: textures.len(), centroid: centroid(&t) });
                textures.push(t);
            }
        }
        let flash = Light { id: 0, on: true, texture: FLASH_TEXTURE.to_string(), position: (0.0, 0.0), rotation: 0.0, range: 0.0, color: [0.0; 3], intensity: 1.0, additive: false };
        for light in parser.lights.iter().chain([&flash]) {
            if images.contains_key(&light.texture) {
                continue;
            }
            let file = find(content, &format!("{}.xnb", light.texture)).and_then(|p| fs::read(p).ok());
            match file.map(|data| xnb::read_texture(&data)) {
                Some(Ok(t)) => {
                    images.insert(light.texture.clone(), Image { index: textures.len(), centroid: (0.0, 0.0) });
                    textures.push(t);
                }
                _ => *parser.skipped.entry(format!("texture introuvable {}", light.texture)).or_default() += 1,
            }
        }
        for piece in ordered.iter().filter(|p| !images.contains_key(&p.texture)) {
            *parser.skipped.entry(format!("texture introuvable {}", piece.texture)).or_default() += 1;
        }
        let mut skipped = parser.skipped;
        // Les réserves des lieux d'apparition, chacune une seule fois.
        let stock: BTreeMap<String, _> = spawners.iter().flat_map(Spawner::stock).chain(cast(name)).collect();
        for (pool, (class, mood, own, state, n)) in stock {
            for _ in 0..n {
                let id = -100 - placed.len() as i32;
                placed.push(Placed { class: class.clone(), id, position: (0.0, 0.0), facing_left: false, skinfile: None, state: state.clone(), size: (0.0, 0.0), rotation: 0.0, items: vec![], respawn: false, mood: mood.clone(), tag: class.strip_prefix("troie\\").map(str::to_string), disabled: false, own: own.clone(), pool: Some(pool.clone()) });
            }
        }
        let (npcs, hero) = {
            actors::humans(content, placed, &parser.colors_xml, &mut textures, &mut |what| {
                *skipped.entry(what).or_default() += 1;
            })
        };
        let [green, red, orange] = ["Green", "Red", "Orange"].map(|n| player_color(&parser.colors_xml, n).map_or([1.0; 3], |c| c.map(|v| f32::from(v) / 255.0)));
        // Les portes et murs redessinés par-dessus suivent aussi : plusieurs images par entité.
        let load = |id: &i32| {
            let Rider { solids: (first, count), spot, upright, thing } = *parser.riders.get(id)?;
            let pieces = ordered.iter().enumerate().filter(|(_, p)| p.id == *id).map(|(i, p)| (i, p.position, p.rotation)).collect();
            let lights = parser.lights.iter().enumerate().filter(|(_, l)| l.id == *id).map(|(i, l)| (i, l.rotation)).collect();
            Some(Load { id: *id, upright, solids: (first..first + count).map(|s| (s, parser.solids[s].shape.clone())).collect(), pieces, lights, spot, thing })
        };
        let loads = parser.cargo.iter().map(|ids| ids.iter().filter_map(load).collect()).collect();
        let white = textures.len();
        textures.push(Texture { width: 1, height: 1, rgba: vec![255; 4] });
        let collisions = parser.outlines.iter().flat_map(|s| s.outline(white, 3.0)).collect();
        let (rooms, mut hums) = (parser.rooms, parser.hums);
        for hum in &mut hums {
            hum.room = rooms.iter().position(|r| r.holds(hum.at));
        }
        Ok(Level { hums, rooms, pools: parser.pools, boats: parser.boats, compass: parser.compass, steles: parser.steles, ambients: parser.ambients, storms: parser.storms, falls: parser.falls, slabs: parser.slabs, fountains: parser.fountains, pieces: ordered, images, textures, color, skipped, npcs, collisions, hero, solids: parser.solids, white, doors: parser.doors, portals: parser.portals, hazards: parser.hazards, paths: Rc::new(Graph::new(parser.waypoints)), green, red, orange, tags: parser.tags, switches: parser.switches, tripped: vec![], zones: parser.zones, charms: parser.charms, omens: vec![], veils: parser.veils, rigs: parser.rigs, loads, pulses: parser.pulses, spawners, places: parser.places, painted: parser.painted, stops: parser.stops, hidden: HashSet::new(), carried: vec![], watcher: None, items: parser.items, snares: parser.snares, lights: parser.lights, flashes: vec![], walls: parser.walls, memory: Memory::default(), fleeting: parser.fleeting, crates: parser.crates, chests: parser.chests, spilled: vec![], suns: parser.suns, poised: parser.poised, dropped: vec![], havoc: false, picked: false, vandal: false, refills: vec![] })
    }

    /// Ouvre la porte battante que touche le joueur ; false s'il n'y en a pas.
    pub fn open_door(&mut self, player: (f32, f32), body: (f32, f32)) -> bool {
        let found = self.door_at(player, body).filter(|(i, _)| self.doors[*i].lock.open());
        if let Some((i, _)) = found {
            self.doors[i].opening = true;
        }
        found.is_some()
    }

    /// Une bête lancée pousse la porte devant elle, si rien ne la verrouille.
    pub fn shove(&mut self, at: Vec2, reach: f32) {
        for door in self.doors.iter_mut().filter(|d| !d.opening && !d.side && d.lock.open()) {
            let center = self.solids[door.solid].shape.center;
            door.opening = (center.0 - at.0).abs() < reach && (center.1 - at.1).abs() < door.length / 2.0 + 2.0;
        }
    }

    /// Retire et renvoie l'objet le plus proche que touche le joueur.
    pub fn take_item(&mut self, player: (f32, f32), body: (f32, f32), accept: impl Fn(&Item) -> bool) -> Option<Item> {
        let distance = |i: &Item| (i.position.0 - player.0).hypot(i.position.1 - player.1);
        let index = (0..self.items.len())
            .filter(|&i| doors::overlaps(player, body, self.items[i].position, self.items[i].size) && accept(&self.items[i]))
            .min_by(|&a, &b| distance(&self.items[a]).total_cmp(&distance(&self.items[b])))?;
        let item = self.items.remove(index);
        let pieces: Vec<Piece> = self.pieces.extract_if(.., |p| p.id == item.id).collect();
        // Les jarres d'eau reviennent toujours : un lieu d'apparition y veille au jardin.
        if (self.fleeting.contains(&item.id) && item.classfile.starts_with("Carry")) || item.classfile.ends_with("daphne-water") {
            self.refills.push((REFILL_TIME, item.clone(), pieces));
        } else {
            self.memory.removed.insert(item.id);
        }
        Some(item)
    }

    /// Centre (pixels) de la porte battante fermée que touche le joueur.
    pub fn door_at(&self, player: (f32, f32), body: (f32, f32)) -> Option<(usize, (f32, f32))> {
        self.doors.iter().enumerate().filter(|(_, d)| !d.opening).find_map(|(i, door)| {
            let piece = self.pieces.iter().find(|p| p.id == door.id)?;
            let Shape::Area { size: (w, h), .. } = piece.shape else { return None };
            let (s, c) = piece.rotation.sin_cos();
            // Boîte englobante de la porte, élargie d'une unité.
            let size = (((c * w).abs() + (s * h).abs()) / UNIT + 1.0, ((s * w).abs() + (c * h).abs()) / UNIT + 1.0);
            doors::overlaps(player, body, piece.position, size).then_some((i, piece.position))
        })
    }

    /// Porte un coup aux murs et aux caisses que touchent ces zones ; vrai si un mur est touché.
    pub fn batter(&mut self, zones: &[Polygon], force: f32) -> bool {
        let solids = &self.solids;
        let hit = |w: &Wall| !w.broken && zones.iter().any(|z| z.overlaps(&solids[w.solid].shape));
        let (mut fallen, mut touched) = (Vec::new(), false);
        for (i, wall) in self.walls.iter_mut().enumerate() {
            if let Some(left) = wall.toughness.filter(|_| hit(wall)) {
                touched = true;
                wall.toughness = Some(left - force);
                if left <= force {
                    fallen.push(i);
                }
            }
        }
        self.shatter(&fallen);
        self.havoc |= !fallen.is_empty();
        self.vandal = true;
        for c in self.crates.iter_mut().filter(|c| zones.iter().any(|z| z.overlaps(&c.zone))) {
            c.toughness -= force;
        }
        self.smash();
        self.vandal = false;
        self.hit(|zone| zones.iter().any(|z| z.overlaps(zone))) || touched
    }

    /// Un trait qui file de `from` à `to` frappe les caisses sur son chemin.
    pub fn pierce(&mut self, from: Vec2, to: Vec2, force: f32) -> bool {
        let mut hit = false;
        for c in self.crates.iter_mut().filter(|c| c.zone.crossed(from, to)) {
            hit = true;
            c.toughness -= force;
        }
        self.smash();
        self.hit(|zone| zone.crossed(from, to)) || hit
    }

    /// TargetSwitchInteract : les cibles touchées s'enclenchent pour de bon. Vrai si l'une l'est, même de nouveau.
    fn hit(&mut self, touches: impl Fn(&Polygon) -> bool) -> bool {
        let found: Vec<usize> = (0..self.switches.len()).filter(|&i| self.switches[i].kind == Trip::Target && touches(&self.switches[i].zone)).collect();
        for &i in &found {
            if !self.switches[i].pulled {
                self.pull(i);
            }
        }
        !found.is_empty()
    }

    /// Actionne un interrupteur, ou remet en place un levier qui le permet.
    pub fn pull(&mut self, i: usize) {
        let switch = &mut self.switches[i];
        switch.pulled = !switch.pulled;
        let (id, pulled) = (switch.id, switch.pulled);
        self.memory.pulled.insert(id, pulled);
        self.repaint(id, if pulled { self.orange } else { self.green });
        self.tripped.push(i);
        let at = (self.switches[i].position.0 / UNIT, self.switches[i].position.1 / UNIT);
        match self.switches[i].kind {
            Trip::Lever => noise::cue("FX_Lever_Finish", at),
            Trip::Horn => noise::cue("FX_ConchHorn", at),
            Trip::Stone => noise::cue("fx_stone_break", at),
            Trip::Target => noise::cue("misc_objective", at),
            Trip::Weight => noise::cue("FX_Door_Stone_Button", at),
        }
    }

    /// Levier, conque ou pierre que touche le joueur, s'il peut encore servir.
    pub fn lever_at(&self, player: (f32, f32), body: (f32, f32)) -> Option<usize> {
        self.switches.iter().position(|s| matches!(s.kind, Trip::Lever | Trip::Horn | Trip::Stone) && (!s.pulled || s.returns) && doors::overlaps(player, body, s.position, s.size))
    }

    /// Le joueur est là (unités) : dalles enfoncées et zones traversées, avec leurs mots.
    pub fn tread(&mut self, player: Vec2, body: Vec2) -> Vec<(Signal, String)> {
        let at = (player.0 * UNIT, player.1 * UNIT);
        let slabs: Vec<usize> = (0..self.switches.len()).filter(|&i| {
            let s = &self.switches[i];
            s.kind == Trip::Weight && !s.pulled && doors::overlaps(at, (body.0 * 0.5, body.1 + 0.5), s.position, s.size)
        }).collect();
        for i in slabs {
            self.pull(i);
        }
        let inside = |z: &Zone| {
            let (dx, dy) = (player.0 - z.at.0, player.1 - z.at.1);
            if z.reach > 0.0 { dx.hypot(dy) < z.reach } else { dx.abs() < z.half.0 && dy.abs() < z.half.1 }
        };
        let crossed: Vec<(Signal, String)> = self.zones.iter().filter(|z| inside(z)).map(|z| (z.signal, z.words.clone())).collect();
        // Une alarme reste ; les autres zones servent une fois, toutes celles du même mot ensemble.
        self.zones.retain(|z| z.signal.stays() || !crossed.iter().any(|(_, w)| *w == z.words));
        crossed
    }

    pub fn charm(&self, id: i32) -> Option<&Charm> {
        self.charms.get(&id)
    }

    /// EntityByTagOrID : l'identifiant, ou la première entité de cette étiquette.
    fn named(&self, name: &str) -> Option<i32> {
        name.parse().ok().filter(|id| self.pieces.iter().any(|p| p.id == *id)).or_else(|| self.tags.get(name)?.first().copied())
    }

    /// Event.Seal : la porte se referme, et aucune clé ne l'ouvre.
    pub fn seal(&mut self, name: &str) {
        if let Some(id) = self.named(name) {
            self.shut(id, true);
        }
    }

    /// Event.UnSeal.
    pub fn unseal(&mut self, name: &str) {
        if let Some(id) = self.named(name) {
            self.release(id, true);
        }
    }

    /// Interact d'une porte que rien ne scelle : elle s'ouvre d'elle-même.
    pub fn throw_open(&mut self, name: &str) {
        let Some(id) = self.named(name) else { return };
        self.doors.iter_mut().filter(|d| d.id == id && !d.lock.sealed).for_each(|d| d.opening = true);
    }

    /// Referme et scelle une porte qui ne l'est pas encore ; vrai si elle vient de l'être.
    pub fn latch(&mut self, name: &str) -> bool {
        let Some(id) = self.named(name).filter(|id| self.doors.iter().any(|d| d.id == *id && !d.lock.sealed)) else { return false };
        self.shut(id, true);
        true
    }

    /// Descelle une porte une seule fois.
    pub fn unbar(&mut self, name: &str) {
        let Some(id) = self.named(name).filter(|id| self.doors.iter().any(|d| d.id == *id && d.lock.sealed)) else { return };
        self.release(id, true);
    }

    fn shut(&mut self, id: i32, close: bool) {
        for lock in self.locks(id) {
            lock.sealed = true;
        }
        self.memory.sealed.insert(id, true);
        self.memory.unlocked.remove(&id);
        self.repaint(id, self.orange);
        if !close {
            return;
        }
        self.memory.opened.remove(&id);
        for door in self.doors.iter_mut().filter(|d| d.id == id) {
            let back = -std::mem::take(&mut door.risen);
            door.opening = false;
            displace(door, back, &mut self.solids, &mut self.pieces);
        }
    }

    /// `open` : la porte battante s'ouvre d'elle-même, comme dans le jeu.
    fn release(&mut self, id: i32, open: bool) {
        let mut locked = false;
        for lock in self.locks(id) {
            lock.sealed = false;
            locked |= lock.locked;
        }
        self.memory.sealed.insert(id, false);
        self.repaint(id, if locked { self.red } else { self.green });
        for door in self.doors.iter_mut().filter(|d| d.id == id && open && !locked) {
            door.opening = true;
        }
        if open && !locked {
            self.give_way(id);
        }
    }

    /// Portes et passages scellés, avec leur étiquette.
    fn sealed(&self, tag: &str) -> Vec<i32> {
        let doors = self.doors.iter().filter(|d| d.lock.sealed).map(|d| d.id);
        let sealed: Vec<i32> = doors.chain(self.portals.iter().filter(|p| p.lock.sealed).map(|p| p.id)).collect();
        self.tags.get(tag).into_iter().flatten().copied().filter(|id| sealed.contains(id)).collect()
    }

    /// TriggerObjects : les portes de cette étiquette se descellent, les lampes basculent.
    pub fn rouse(&mut self, tag: &str) {
        self.pulses.iter_mut().filter(|p| p.tag == tag).for_each(|p| p.on = !p.on);
        for id in self.sealed(tag) {
            self.release(id, tag != "firstdoor");
        }
        self.rigs.iter_mut().filter(|r| r.tag.as_deref() == Some(tag)).for_each(|r| r.on = !r.on);
        for id in self.tags.get(tag).cloned().unwrap_or_default() {
            if let Some(on) = self.lights.iter().find(|l| l.id == id).map(|l| l.on) {
                self.switch_light(id, !on);
            }
        }
    }

    /// RemoveLevelTrigger : elles se scellent de nouveau, sans se refermer.
    pub fn quell(&mut self, tag: &str) {
        let shut = self.sealed(tag);
        self.rigs.iter_mut().filter(|r| r.tag.as_deref() == Some(tag)).for_each(|r| r.on = !r.on);
        for id in self.tags.get(tag).cloned().unwrap_or_default() {
            if self.locks(id).next().is_some() && !shut.contains(&id) {
                self.shut(id, false);
            } else if let Some(on) = self.lights.iter().find(|l| l.id == id).map(|l| l.on) {
                self.switch_light(id, !on);
            }
        }
    }

    /// ObjectSetup : un sceau dont le déclencheur est déjà connu ne tient plus.
    pub fn lift(&mut self, known: impl Fn(&str) -> bool) {
        self.pulses.iter_mut().for_each(|p| p.on &= !known(&p.tag));
        let tags: Vec<String> = self.tags.keys().filter(|t| known(t)).cloned().collect();
        let ids: Vec<i32> = tags.iter().flat_map(|t| self.sealed(t)).collect();
        for id in ids {
            self.release(id, false);
        }
    }

    /// Event.TurnOn et TurnOff.
    pub fn light(&mut self, name: &str, on: bool) {
        if let Some(id) = self.named(name) {
            self.rigs.iter_mut().filter(|r| r.id == id).for_each(|r| r.on = on);
            self.switch_light(id, on);
        }
    }

    fn switch_light(&mut self, id: i32, on: bool) {
        self.hums.iter_mut().filter(|h| h.id == id).for_each(|h| h.on = on);
        for light in self.lights.iter_mut().filter(|l| l.id == id) {
            light.on = on;
            self.memory.lit.insert(id, on);
        }
    }

    /// Dresse ou retire un mur invisible.
    pub fn pane(&mut self, tag: &str, on: bool) {
        let Some(id) = self.named(tag) else { return };
        for wall in self.walls.iter().filter(|w| w.id == id) {
            let solid = &mut self.solids[wall.solid];
            let away = solid.shape.center.0 > 5e5;
            if away == on {
                solid.shape = solid.shape.translated((if on { -1e6 } else { 1e6 }, 0.0));
            }
        }
    }

    /// Event.Remove : l'objet disparaît du niveau.
    pub fn erase(&mut self, name: &str) {
        let Some(id) = self.named(name) else { return };
        self.memory.removed.insert(id);
        self.pieces.retain(|p| p.id != id);
        self.items.retain(|i| i.id != id);
        self.chests.retain(|c| c.id != id);
        self.crates.retain(|c| c.id != id);
        self.lights.retain(|l| l.id != id);
        let walls: Vec<usize> = (0..self.walls.len()).filter(|&i| self.walls[i].id == id).collect();
        self.shatter(&walls);
        for door in self.doors.iter().filter(|d| d.id == id) {
            let solid = &mut self.solids[door.solid];
            solid.shape = solid.shape.translated((1e6, 0.0));
        }
    }

    /// Abat tout ce qui porte cette étiquette, solides compris. Rend les lieux.
    pub fn shed(&mut self, tag: &str) -> Vec<Vec2> {
        let mut out = Vec::new();
        for id in self.tags.get(tag).cloned().unwrap_or_default() {
            let Some(at) = self.pieces.iter().find(|p| p.id == id).map(|p| (p.position.0 / UNIT, p.position.1 / UNIT)) else { continue };
            self.erase(&id.to_string());
            out.push(at);
        }
        out
    }

    /// Fait paraître ou disparaître les objets soumis à un déclencheur.
    pub fn veil(&mut self, holds: impl Fn(&str) -> bool) {
        for veil in &mut self.veils {
            let id = veil.id;
            match (veil.gate.open(&holds), veil.away.take()) {
                (true, Some((pieces, items, chests))) => {
                    let at = self.pieces.iter().position(|p| p.layer > GAME).unwrap_or(self.pieces.len());
                    self.pieces.splice(at..at, pieces);
                    self.items.extend(items);
                    self.chests.extend(chests);
                }
                (false, None) => {
                    veil.away = Some((self.pieces.extract_if(.., |p| p.id == id).collect(), self.items.extract_if(.., |i| i.id == id).collect(), self.chests.extract_if(.., |c| c.id == id).collect()));
                }
                (_, away) => veil.away = away,
            }
        }
    }

    /// Retire les caisses à bout, note leur butin et fait tomber ce qui reposait dessus.
    fn smash(&mut self) {
        let (broken, kept): (Vec<Crate>, Vec<Crate>) = std::mem::take(&mut self.crates).into_iter().partition(|c| c.toughness <= 0.0);
        self.crates = kept;
        self.havoc |= self.vandal && !broken.is_empty();
        for c in broken {
            if let Some(i) = self.suns.iter().position(|s| s.id == c.id) {
                let pieces = self.pieces.extract_if(.., |p| p.id == c.id).collect();
                self.lights.iter_mut().filter(|l| l.id == c.id).for_each(|l| l.on = false);
                self.suns[i].away = Some((SUN_TIME, pieces, c));
                continue;
            }
            noise::cue(c.breaks.as_str(), c.center);
            self.memory.removed.insert(c.id);
            self.pieces.retain(|p| p.id != c.id);
            self.loosen(c.center, c.half);
            self.omens.extend(self.charms.get(&c.id).and_then(|c| c.broken.clone()));
            self.spilled.push(Spill { at: c.center, ..c.spill });
        }
    }

    /// L'appui de centre `at` cède : ce qui est posé dessus commence à tomber.
    fn loosen(&mut self, at: Vec2, half: Vec2) {
        for c in self.crates.iter_mut().filter(|c| !c.fixed && c.fall.is_none()) {
            let on_top = (c.center.1 + c.half.1 - (at.1 - half.1)).abs() < 1.0 && (c.center.0 - at.0).abs() < c.half.0 + half.0 - 0.2;
            if on_top {
                c.fall = Some(0.0);
            }
        }
    }

    /// Chute des caisses sans appui, jusqu'au sol ou à une autre caisse.
    fn settle(&mut self, dt: f32) {
        for i in 0..self.crates.len() {
            let Some(speed) = self.crates[i].fall else { continue };
            let (center, half) = (self.crates[i].center, self.crates[i].half);
            let (speed, feet) = (speed + GRAVITY * dt, center.1 + half.1);
            let reach = feet + speed * dt;
            let grounds = [-0.7, 0.0, 0.7].into_iter().filter_map(|u| support(&self.solids, center.0 + half.0 * u, feet - half.1.min(0.5), reach));
            let others = self.crates.iter().enumerate().filter(|(j, c)| *j != i && !c.fixed && (c.center.0 - center.0).abs() < c.half.0 + half.0 - 0.2);
            let tops = others.map(|(_, c)| (c.center.1 - c.half.1, c.fall.is_some())).filter(|(top, _)| *top >= feet - 0.3 && *top <= reach);
            let floor = grounds.map(|y| (y, false)).chain(tops).min_by(|a, b| a.0.total_cmp(&b.0));
            let down = floor.map_or(reach, |f| f.0) - feet;
            // Ce qu'il porte perd son appui à son tour.
            self.loosen(center, half);
            let c = &mut self.crates[i];
            c.center.1 += down;
            c.sunk += down;
            c.zone = c.zone.translated((0.0, down));
            // Hors du niveau, on l'oublie.
            c.fall = match floor {
                // Posé sur une caisse qui tombe encore, il la suit.
                Some((_, moving)) => moving.then_some(0.0),
                None => (speed < 200.0).then_some(speed),
            };
            for piece in self.pieces.iter_mut().filter(|p| p.id == c.id) {
                piece.position.1 += down * UNIT;
            }
        }
    }

    /// Tout ce qui peut lâcher quelque chose, pour en charger les images.
    pub fn spills(&self) -> impl Iterator<Item = &Spill> {
        self.crates.iter().map(|c| &c.spill)
    }

    /// Coffre que touche le joueur.
    pub fn chest_at(&self, player: (f32, f32), body: (f32, f32)) -> Option<usize> {
        self.chests.iter().position(|c| !c.contents.as_ref().is_some_and(Vec::is_empty) && doors::overlaps(player, body, c.position, c.size))
    }

    /// Serrure crochetée : l'objet prend la couleur des objets ouverts.
    pub fn repaint(&mut self, id: i32, [r, g, b]: [f32; 3]) {
        for piece in self.pieces.iter_mut().filter(|p| p.id == id) {
            piece.color = [r, g, b, piece.color[3]];
        }
    }

    /// UnlockedEvent, quand le joueur vient d'ouvrir cette serrure.
    pub fn herald(&mut self, id: i32) {
        self.omens.extend(self.charms.get(&id).and_then(|c| c.unlocked.clone()));
    }

    /// L'état du niveau au moment de le quitter ; personnages et butin s'y ajoutent ensuite.
    pub fn remember(&self) -> Memory {
        let mut memory = self.memory.clone();
        memory.opened.extend(self.doors.iter().filter(|d| d.opening).map(|d| d.id));
        memory.chests.extend(self.chests.iter().filter_map(|c| Some((c.id, c.contents.clone()?))));
        memory.sunk = self.crates.iter().filter(|c| c.sunk > 0.0).map(|c| (c.id, c.sunk)).collect();
        memory.moved = self.rigs.iter().enumerate().filter(|(i, r)| r.altered() && self.boats.iter().all(|b| b.rig != *i)).map(|(_, r)| r).map(|r| (r.id, (r.on, r.at.0, r.at.1, r.angle))).collect();
        memory.left.clear();
        memory.stocks.clear();
        memory
    }

    /// Serrure ou sceau ouvert, à retenir. Une porte battante s'ouvre aussitôt.
    pub fn unlock(&mut self, id: i32) {
        self.memory.unlocked.insert(id);
        self.repaint(id, self.green);
        for lock in self.locks(id) {
            (lock.locked, lock.sealed) = (false, false);
        }
        self.memory.sealed.remove(&id);
        for door in self.doors.iter_mut().filter(|d| d.id == id) {
            door.opening = true;
        }
    }

    fn locks(&mut self, id: i32) -> impl Iterator<Item = &mut Lock> {
        let doors = self.doors.iter_mut().filter(move |d| d.id == id).map(|d| &mut d.lock);
        let portals = self.portals.iter_mut().filter(move |p| p.id == id).map(|p| &mut p.lock);
        doors.chain(portals).chain(self.chests.iter_mut().filter(move |c| c.id == id).map(|c| &mut c.lock))
    }

    /// Remet un niveau fraîchement chargé dans l'état où on l'a laissé.
    pub fn recall(&mut self, memory: &Memory) {
        let mut memory = memory.clone();
        let fleeting = &self.fleeting;
        memory.removed.retain(|id| !fleeting.contains(id));
        memory.opened.retain(|id| !fleeting.contains(id));
        memory.unlocked.retain(|id| !fleeting.contains(id));
        memory.chests.retain(|id, _| !fleeting.contains(id));
        for kept in [&mut memory.sealed, &mut memory.pulled, &mut memory.lit] {
            kept.retain(|id, _| !fleeting.contains(id));
        }
        let gone = &memory.removed;
        let fallen: Vec<usize> = (0..self.walls.len()).filter(|&i| gone.contains(&self.walls[i].id)).collect();
        self.items.retain(|i| !gone.contains(&i.id));
        self.snares.retain(|s| !gone.contains(&s.id));
        let crates: HashSet<i32> = self.crates.iter().map(|c| c.id).filter(|id| gone.contains(id)).collect();
        self.crates.retain(|c| !crates.contains(&c.id));
        self.pieces.retain(|p| p.id == 0 || !gone.contains(&p.id));
        self.shatter(&fallen);
        for c in &mut self.crates {
            let Some(&down) = memory.sunk.get(&c.id) else { continue };
            (c.center.1, c.sunk) = (c.center.1 + down, down);
            c.zone = c.zone.translated((0.0, down));
            // Encore en l'air quand on est parti, elle finit sa chute.
            c.fall = Some(0.0);
            for piece in self.pieces.iter_mut().filter(|p| p.id == c.id) {
                piece.position.1 += down * UNIT;
            }
        }
        for door in self.doors.iter_mut().filter(|d| memory.opened.contains(&d.id)) {
            door.opening = true;
        }
        for id in &memory.unlocked {
            self.unlock(*id);
        }
        for (&id, &sealed) in &memory.sealed {
            if sealed {
                self.shut(id, true);
            } else {
                self.release(id, memory.opened.contains(&id));
            }
        }
        for (&id, &pulled) in &memory.pulled {
            for s in self.switches.iter_mut().filter(|s| s.id == id) {
                (s.pulled, s.turn) = (pulled, if pulled { LEVER_TURN } else { 0.0 });
            }
            self.repaint(id, if pulled { self.orange } else { self.green });
        }
        for (&id, &on) in &memory.lit {
            self.switch_light(id, on);
        }
        for i in 0..self.rigs.len() {
            let rig = &mut self.rigs[i];
            if let Some(&(on, x, y, angle)) = memory.moved.get(&rig.id) {
                (rig.on, rig.at, rig.angle) = (on, (x, y), angle);
                rig.stirred();
                self.haul(i);
            }
        }
        self.solids.iter_mut().for_each(|s| s.motion = (0.0, 0.0));
        // Les zones déjà traversées ont laissé leur mot.
        self.zones.retain(|z| z.signal.stays() || !z.words.split_whitespace().all(|w| memory.triggers.contains(w)));
        self.slide(f32::MAX);
        for chest in &mut self.chests {
            if let Some(contents) = memory.chests.get(&chest.id) {
                chest.contents = Some(contents.clone());
            }
        }
        let empty: Vec<i32> = self.chests.iter().filter(|c| memory.chests.get(&c.id).is_some_and(Vec::is_empty)).map(|c| c.id).collect();
        for id in empty {
            self.repaint(id, [0.0; 3]);
        }
        memory.settle(&mut self.npcs);
        self.memory = memory;
    }

    /// Lueur d'une flamme, à redemander à chaque pas.
    pub fn glow(&mut self, at: Vec2, range: f32, strength: f32) {
        let left = 1.5 * STEP;
        self.flashes.push(Flash { position: (at.0 * UNIT, at.1 * UNIT), range: range * UNIT, left, total: left / 3.0, strength });
    }

    /// Torche du joueur : elle éclaire comme les lampes du niveau. None : éteinte.
    pub fn lantern(&mut self, flame: Option<(Vec2, f32)>) {
        self.flare(i32::MIN, flame);
    }

    /// Ce que le feu d'Apollon éclaire.
    pub fn beacon(&mut self, flame: Option<(Vec2, f32)>) {
        self.flare(i32::MIN + 1, flame);
    }

    /// Une lumière qui se déplace, connue par ce numéro.
    fn flare(&mut self, id: i32, flame: Option<(Vec2, f32)>) {
        if !self.lights.iter().any(|l| l.id == id) {
            if flame.is_none() {
                return;
            }
            // PackedValue, lu en dernier, l'emporte : blanche.
            let color = [1.0; 3];
            self.lights.push(Light { id, on: false, texture: FLASH_TEXTURE.to_string(), position: (0.0, 0.0), rotation: 0.0, range: 0.0, color, intensity: 0.6, additive: false });
        }
        for light in self.lights.iter_mut().filter(|l| l.id == id) {
            light.on = flame.is_some();
            if let Some(((x, y), range)) = flame {
                (light.position, light.range) = ((x * UNIT, y * UNIT), range * UNIT);
            }
        }
    }

    /// Un piège du niveau a servi, ou n'est plus tendu.
    pub fn forget(&mut self, id: i32) {
        self.memory.removed.insert(id);
    }

    /// CauseExplosion : brise les murs dont le centre est à moins de `size`, avec une lueur.
    pub fn explode(&mut self, at: (f32, f32), size: f32) {
        self.flashes.push(Flash { position: (at.0 * UNIT, at.1 * UNIT), range: size * 2.0 * UNIT, left: FLASH_TIME, total: FLASH_TIME, strength: 1.0 });
        let near = |w: &Wall| !w.broken && self.solids[w.solid].kind != Kind::Glass && (w.center.0 - at.0).hypot(w.center.1 - at.1) < size;
        let fallen: Vec<usize> = (0..self.walls.len()).filter(|&i| near(&self.walls[i])).collect();
        self.shatter(&fallen);
        for c in self.crates.iter_mut().filter(|c| (c.center.0 - at.0).hypot(c.center.1 - at.1) < size) {
            c.toughness = 0.0;
        }
        self.smash();
        // Les serrures sautent : portes à portée, et coffres que le souffle atteint.
        let (x, y) = (at.0 * UNIT, at.1 * UNIT);
        let near = |p: (f32, f32)| (p.0 - x).hypot(p.1 - y) < size * UNIT;
        let clear = |p: (f32, f32)| !self.solids.iter().any(|s| s.opaque() && s.shape.crossed((at.0, at.1 - 0.5), (p.0 / UNIT, p.1 / UNIT)));
        let doors = self.doors.iter().filter(|d| d.lock.locked && !d.opening && self.pieces.iter().any(|p| p.id == d.id && near(p.position))).map(|d| d.id);
        let portals = self.portals.iter().filter(|p| p.lock.locked && near(p.position)).map(|p| p.id);
        let chests = self.chests.iter().filter(|c| c.lock.locked && near(c.position) && clear(c.position)).map(|c| c.id);
        let open: Vec<i32> = doors.chain(portals).chain(chests).collect();
        for id in open {
            self.unlock(id);
        }
    }

    fn shatter(&mut self, fallen: &[usize]) {
        for &i in fallen {
            let wall = &mut self.walls[i];
            wall.broken = true;
            noise::cue(wall.breaks.as_str(), wall.center);
            self.memory.removed.insert(wall.id);
            // Le solide garde son rang, connu des contacts en cours : on l'éloigne.
            let solid = &mut self.solids[wall.solid];
            solid.shape = solid.shape.translated((1e6, 0.0));
            self.pieces.retain(|p| p.id != wall.id);
        }
    }

    /// Fait avancer les portes : le solide se déplace, l'image se rétracte par le bas.
    pub fn animate(&mut self, dt: f32) {
        self.flashes.retain_mut(|f| {
            f.left -= dt;
            f.left > 0.0
        });
        self.settle(dt);
        self.slide(dt);
        self.renew(dt);
        self.drive();
        self.beat();
        for s in self.switches.iter_mut().filter(|s| s.kind == Trip::Lever) {
            let goal = if s.pulled { LEVER_TURN } else { 0.0 };
            if s.turn != goal {
                s.turn += (goal - s.turn).clamp(-LEVER_SPEED, LEVER_SPEED);
            }
            for piece in self.pieces.iter_mut().filter(|p| p.id == s.id) {
                piece.rotation = s.rotation + s.turn;
            }
        }
        for h in &mut self.hazards {
            h.step();
            let (x, y) = h.center();
            for piece in self.pieces.iter_mut().filter(|p| p.id == h.id) {
                (piece.position, piece.rotation) = ((x * UNIT, y * UNIT), h.rotation);
            }
        }
    }

    /// Ce qui revient avec le temps : lampes du Soleil et jarres.
    fn renew(&mut self, dt: f32) {
        let mut back = Vec::new();
        for sun in &mut self.suns {
            let Some((mut left, pieces, mut lamp)) = sun.away.take() else { continue };
            left -= dt;
            if left > 0.0 {
                sun.away = Some((left, pieces, lamp));
                continue;
            }
            lamp.toughness = 100.0;
            self.crates.push(lamp);
            self.lights.iter_mut().filter(|l| l.id == sun.id).for_each(|l| l.on = true);
            back.extend(pieces);
        }
        self.refills.iter_mut().for_each(|r| r.0 -= dt);
        for (_, item, pieces) in self.refills.extract_if(.., |r| r.0 <= 0.0) {
            self.items.push(item);
            back.extend(pieces);
        }
        if !back.is_empty() {
            let at = self.pieces.iter().position(|p| p.layer > GAME).unwrap_or(self.pieces.len());
            self.pieces.splice(at..at, back);
        }
    }

    /// Lampes du Soleil allumées.
    pub fn lamps(&self) -> Vec<Vec2> {
        self.suns.iter().filter(|s| s.away.is_none()).map(|s| s.at).collect()
    }

    /// Brise toutes les lampes, sans retour.
    pub fn extinguish(&mut self) {
        let ids: Vec<i32> = self.suns.drain(..).map(|s| s.id).collect();
        self.crates.iter_mut().filter(|c| ids.contains(&c.id)).for_each(|c| c.toughness = 0.0);
        self.lights.iter_mut().filter(|l| ids.contains(&l.id)).for_each(|l| l.on = false);
        self.smash();
    }

    /// Une explosion vient d'avoir lieu.
    pub fn blown(&self) -> bool {
        self.flashes.iter().any(|f| f.strength >= 1.0 && f.left >= f.total - 0.1)
    }

    /// Piques et lames s'arrêtent pour de bon.
    pub fn disarm(&mut self) {
        self.hazards.clear();
    }

    /// La trappe s'ouvre : ce qui reposait dessus tombe.
    fn give_way(&mut self, id: i32) {
        let Some(door) = self.doors.iter().find(|d| d.id == id && d.side) else { return };
        let (at, half) = (self.solids[door.solid].shape.center, door.length / 2.0 + 1.0);
        let above = |p: Vec2| (p.0 - at.0).abs() < half && p.1 < at.1 + 2.0 && p.1 > at.1 - 14.0;
        let mines: Vec<(i32, String, Vec2)> = self.items.iter().filter(|i| i.classfile.contains("mine")).map(|i| (i.id, inventory::path(&i.classfile), (i.position.0 / UNIT, i.position.1 / UNIT))).filter(|m| above(m.2)).collect();
        self.items.retain(|i| !mines.iter().any(|m| m.0 == i.id));
        for (id, classfile, spot) in self.poised.extract_if(.., |p| above(p.2)).chain(mines) {
            self.pieces.retain(|p| p.id != id);
            self.dropped.push((classfile, spot));
        }
    }

    fn slide(&mut self, dt: f32) {
        for door in &mut self.doors {
            let starts = door.risen == 0.0;
            let step = door.advance(dt);
            if step <= 0.0 {
                continue;
            }
            if starts {
                noise::cue(if door.length > 10.0 && !door.side { "FX_Door_Med_OpenClose" } else { "FX_Door_OpenClose" }, self.solids[door.solid].shape.center);
            }
            displace(door, step, &mut self.solids, &mut self.pieces);
        }
    }

    /// Les bruits du décor, pour qui écoute en `ear` : SoundUpdate, et les pièces d'Engine.Update.
    pub fn murmur(&mut self, ear: Vec2, dice: &mut Dice) {
        let here = self.rooms.iter().rposition(|r| r.holds(ear));
        for (i, hum) in self.hums.iter_mut().enumerate().filter(|(_, h)| h.on && !self.memory.removed.contains(&h.id)) {
            let goal = match (here, hum.room) {
                (Some(room), _) if self.rooms[room].holds(hum.at) => self.rooms[room].inside,
                (_, Some(own)) => self.rooms[own].outside,
                (Some(room), None) => self.rooms[room].outside,
                (None, None) => 1.0,
            };
            hum.heard += (goal - hum.heard) * 0.05;
            let (at, volume) = ((!hum.flat).then_some(hum.at), hum.volume * hum.heard);
            if let Some((low, high)) = hum.gaps {
                let mut wait = || low + (high - low) * dice.roll();
                if hum.next == 0.0 {
                    hum.next = wait();
                }
                hum.next -= STEP;
                if hum.next <= 0.0 {
                    hum.next = 0.0;
                    noise::push(Noise::Far { bank: hum.bank, name: hum.cue.clone(), at, volume, depth: hum.depth });
                }
                continue;
            }
            noise::push(Noise::Hold { key: i as u64, bank: hum.bank, name: hum.cue.clone(), at, volume, pitch: None, depth: hum.depth });
        }
        for (i, rig) in self.rigs.iter_mut().enumerate().filter(|(_, r)| r.motion == Motion::Lift) {
            let moves = rig.rumbles();
            if moves {
                noise::hold((1 << 32) + i as u64, Bank::Effects, "FX_Elevator_MovingLoop", rig.at, 1.0);
            } else if rig.roared {
                noise::cue("FX_Elevator_Stop", rig.at);
            }
            rig.roared = moves;
        }
    }

    /// Ce que fait entendre ce passage quand on l'emprunte.
    pub fn creak(&self, i: usize) -> Option<&'static str> {
        let texture = self.pieces.iter().find(|p| p.id == self.portals[i].id).map_or("", |p| p.texture.as_str()).to_lowercase();
        if texture.contains("cave") || texture.contains("lethe") {
            None
        } else if texture.contains("gate") {
            Some("FX_BigFlatDoorOpen")
        } else {
            Some("FX_FlatDoorOpen")
        }
    }

    /// FadeOutUpdate.
    fn beat(&mut self) {
        for p in &mut self.pulses {
            let seen = self.watcher.is_some_and(|w| (w.0 - p.at.0).hypot(w.1 - p.at.1) < 20.0 && p.at.1 <= w.1 + 10.0);
            if !p.on || !seen {
                p.dark = (p.dark - 5).max(0);
            } else if p.rising {
                p.dark += 10;
                p.rising = p.dark < 250;
            } else {
                p.dark = (p.dark - 10).max(0);
                p.rising = p.dark == 0;
            }
            for piece in self.pieces.iter_mut().filter(|q| q.id == p.id) {
                piece.color = [0.0, 0.0, 0.0, p.dark as f32 / 255.0];
            }
        }
    }

    /// Une peinture paraît ou s'efface peu à peu (FadeColor) ; `at_once` : aussitôt.
    pub fn paint(&mut self, tag: &str, shown: bool, at_once: bool) {
        for (id, full, seen) in self.painted.get_mut(tag).into_iter().flatten() {
            let goal = if shown { 1.0 } else { 0.0 };
            if *seen == goal {
                continue;
            }
            let step = if at_once { 1.0 } else { 0.01 };
            *seen += (goal - *seen).clamp(-step, step);
            // Couleurs prémultipliées : les quatre s'effacent ensemble.
            for piece in self.pieces.iter_mut().filter(|p| p.id == *id) {
                piece.color = full.map(|c| c * *seen);
            }
        }
    }

    /// La pluie cesse peu à peu.
    pub fn dry(&mut self) {
        for piece in self.pieces.iter_mut().filter(|p| p.texture.contains("rain01") && p.color[3] > 0.0) {
            piece.color = piece.color.map(|c| (c - 1.0 / 255.0).max(0.0));
        }
    }

    /// Où sont les points de passage de cette étiquette.
    pub fn spots(&self, tag: &str) -> Vec<Vec2> {
        let ids = self.tags.get(tag).map_or(&[][..], Vec::as_slice);
        self.paths.points.iter().filter(|p| ids.contains(&p.id)).map(|p| p.at).collect()
    }

    /// Ce point est-il dans une zone de chute ?
    pub fn falling(&self, at: Vec2) -> bool {
        self.falls.iter().any(|(c, h)| (at.0 - c.0).abs() < h.0 && (at.1 - c.1).abs() < h.1)
    }

    /// Les objets de cette classe ne paraissent qu'une fois ce mot connu.
    pub fn reserve(&mut self, class: &str, word: &str) {
        let ids: Vec<i32> = self.items.iter().filter(|i| i.classfile.contains(class)).map(|i| i.id).collect();
        self.veils.extend(ids.into_iter().map(|id| Veil { id, gate: Gate { when: Some(word.to_string()), unless: None }, away: None }));
    }

    /// Ce que cette étiquette désigne a-t-il été brisé ou retiré ?
    pub fn lost(&self, tag: &str) -> bool {
        self.named(tag).is_none_or(|id| self.memory.removed.contains(&id))
    }

    /// Lethe_RandomizeArea : les animaux d'une salle, mélangés. Les portes sans statue mènent plus loin, les autres
    /// ramènent au début.
    pub fn shuffle(&mut self, room: usize, dice: &mut Dice) {
        let mut mixed = |mut list: Vec<i32>| {
            for i in (1..list.len()).rev() {
                list.swap(i, dice.below(i + 1));
            }
            list
        };
        let named = |tag: String| self.tags.get(&tag).cloned().unwrap_or_default();
        let (doors, statues) = (mixed(named(room.to_string())), mixed(named(format!("{room}b"))));
        let animals = mixed((0..LETHE.len() as i32).collect());
        for (i, (door, animal)) in doors.iter().zip(animals.iter().map(|a| LETHE[*a as usize])).enumerate() {
            let statue = statues.get(i);
            for piece in self.pieces.iter_mut() {
                if piece.id == *door {
                    piece.texture = door_of(animal);
                } else if Some(&piece.id) == statue {
                    piece.texture = statue_of(animal);
                }
            }
            let (to, tag) = match statue {
                Some(_) => ("Hades-lethe", 1),
                None if room < 3 => ("Hades-lethe", room + 1),
                None => ("Hades", 0),
            };
            for portal in self.portals.iter_mut().filter(|p| p.id == *door) {
                (portal.leads, portal.door_id) = (Leads::Level(to.to_string()), tag.to_string());
            }
            if to == "Hades" {
                self.charms.insert(*door, Charm { words: Some("cross-lethe".to_string()), broken: None, unlocked: None });
            }
        }
    }

    /// WeightSwitchUpdate : la balance de cette étiquette est-elle enfoncée ? `who` : pieds de ceux qui pèsent.
    pub fn weighs(&mut self, tag: &str, who: &[Vec2]) -> bool {
        let Some(id) = self.named(tag) else { return false };
        let Some(slab) = self.slabs.iter_mut().find(|s| s.id == id) else { return false };
        let (at, half) = (slab.at, slab.half);
        let held = who.iter().any(|p| (p.0 - at.0).abs() < half.0 && (p.1 - at.1).abs() < half.1 + 1.5);
        // Elle s'enfonce de 40 % de sa hauteur, et compte à partir d'une unité.
        let (before, most) = (slab.down, half.1 * 0.8);
        slab.down = (slab.down + if held { 0.15 } else { -0.15 }).clamp(0.0, most);
        let (moved, down) = (slab.down - before, slab.down);
        if moved != 0.0 {
            self.pieces.iter_mut().filter(|p| p.id == id).for_each(|p| p.position.1 += moved * UNIT);
        }
        if (before > 1.0) != (down > 1.0) {
            self.repaint(id, if down > 1.0 { self.orange } else { self.green });
        }
        down > 1.0
    }

    /// Lève (ou abaisse) une porte que seul un scénario commande. Vrai si elle est en haut de sa course.
    pub fn hoist(&mut self, tag: &str, step: f32) -> bool {
        let Some(id) = self.named(tag) else { return false };
        let Some(door) = self.doors.iter_mut().find(|d| d.id == id) else { return false };
        let most = door.length * 0.9;
        let risen = (door.risen + step).clamp(0.0, most);
        let step = risen - std::mem::replace(&mut door.risen, risen);
        if step != 0.0 {
            displace(door, step, &mut self.solids, &mut self.pieces);
        }
        risen >= most
    }

    /// Allume ou éteint une fontaine de lune.
    pub fn kindle(&mut self, id: i32, on: bool) {
        self.ambients.iter_mut().filter(|a| a.id == id).for_each(|a| a.on = on);
        self.repaint(id, if on { self.red } else { self.orange });
    }

    /// Une porte se scelle sans qu'aucun mot ne le demande (GameObject.Sealed).
    pub fn bar(&mut self, tag: &str) {
        if let Some(id) = self.named(tag).filter(|id| !self.portals.iter().any(|p| p.id == *id && p.lock.sealed)) {
            self.shut(id, false);
        }
    }

    /// Où est ce que désigne cette étiquette, ou cet identifiant.
    pub fn place(&self, name: &str) -> Option<Vec2> {
        self.places.get(name).copied()
    }

    /// Un pas pour les mobiles, puis pour tout ce qu'ils entraînent.
    fn drive(&mut self) {
        for boat in &mut self.boats {
            let rig = &mut self.rigs[boat.rig];
            let bed = [-12.0, 0.0, 12.0].iter().filter_map(|x| bed(&self.solids, (rig.at.0 + x, rig.at.1))).min_by(f32::total_cmp);
            (rig.at, rig.angle) = boat.step(&self.pools, rig.at, rig.angle, bed);
        }
        for i in 0..self.loads.len() {
            let rig = &mut self.rigs[i];
            rig.step(&self.stops, self.watcher);
            let moving = rig.stirred();
            // À l'arrêt, les solides ne poussent plus personne.
            for (solid, _) in self.loads[i].iter().flat_map(|l| &l.solids) {
                self.solids[*solid].motion = (0.0, 0.0);
            }
            if moving {
                self.haul(i);
            }
        }
    }

    /// Laisse les bateaux trouver leur ligne de flottaison, avant que l'on arrive.
    pub fn moor(&mut self) {
        for _ in 0..1200 {
            for boat in &mut self.boats {
                let rig = &mut self.rigs[boat.rig];
                (rig.at, rig.angle) = boat.step(&self.pools, rig.at, rig.angle, None);
            }
        }
        for i in 0..self.boats.len() {
            let rig = self.boats[i].rig;
            self.rigs[rig].stirred();
            self.haul(rig);
            // Les tonneaux du bord se reposent sur le pont.
            let at = self.rigs[rig].at;
            let aboard = |c: &&mut Crate| !c.fixed && (c.center.0 - at.0).abs() < 32.0 && (at.1 - 16.0..at.1).contains(&c.center.1);
            self.crates.iter_mut().filter(aboard).for_each(|c| c.fall = Some(0.0));
        }
        self.solids.iter_mut().for_each(|s| s.motion = (0.0, 0.0));
    }

    /// Le navire du joueur, et où il flotte.
    pub fn ship(&mut self) -> Option<(&mut Boat, Vec2)> {
        let boat = self.boats.iter_mut().find(|b| b.ship)?;
        let at = self.rigs[boat.rig].at;
        Some((boat, at))
    }

    /// ObjectTransformUpdate : remet chaque charge à sa place par rapport au mobile.
    fn haul(&mut self, i: usize) {
        if self.loads[i].iter().flat_map(|l| l.pieces.iter().map(|p| (p.0, l.id))).any(|(rank, id)| self.pieces.get(rank).is_none_or(|p| p.id != id)) {
            self.rank(i);
        }
        let (rig, turned) = (&self.rigs[i], self.rigs[i].turned());
        for load in &self.loads[i] {
            // BreakableBodyBreak : ce qui est brisé ne suit plus ; une porte ouverte non plus.
            if self.memory.removed.contains(&load.id) || (load.thing && self.doors.iter().any(|d| d.id == load.id && d.opening)) {
                continue;
            }
            let angle = if load.upright { 0.0 } else { turned };
            for (solid, shape) in &load.solids {
                let to = rig.carry(shape.center);
                let (solid, hidden) = (&mut self.solids[*solid], self.hidden.contains(&load.id));
                let from = solid.shape.center;
                solid.shape = shape.moved(shape.center, if hidden { (1e6, to.1) } else { to }, angle);
                solid.motion = (to.0 - from.0, to.1 - from.1);
                if let Kind::VLadder { top } = &mut solid.kind {
                    *top += solid.motion.1;
                }
            }
            let place = |p: (f32, f32)| {
                let (x, y) = rig.carry((p.0 / UNIT, p.1 / UNIT));
                (x * UNIT, y * UNIT)
            };
            for (rank, position, rotation) in &load.pieces {
                let piece = &mut self.pieces[*rank];
                // Un interrupteur tourne déjà par lui-même.
                piece.position = place(*position);
                if !load.upright {
                    piece.rotation = rotation + angle;
                }
            }
            let spot = place(load.spot);
            for (rank, rotation) in &load.lights {
                (self.lights[*rank].position, self.lights[*rank].rotation) = (spot, rotation + angle);
            }
            // La mer monte avec ce qui la porte.
            self.pools.iter_mut().filter(|p| p.id == load.id).for_each(|p| p.at = (spot.0 / UNIT, spot.1 / UNIT));
            if !load.thing {
                self.ambients.iter_mut().filter(|a| a.id == load.id).for_each(|a| a.at = (spot.0 / UNIT, spot.1 / UNIT));
                if load.solids.is_empty() && load.pieces.is_empty() && load.lights.is_empty() {
                    self.carried.push((load.id, (spot.0 / UNIT, spot.1 / UNIT), angle));
                }
                continue;
            }
            self.items.iter_mut().filter(|o| o.id == load.id).for_each(|o| o.position = spot);
            self.steles.iter_mut().filter(|o| o.id == load.id).for_each(|o| o.position = spot);
            self.compass.iter_mut().filter(|o| o.id == load.id).for_each(|o| o.position = spot);
            self.chests.iter_mut().filter(|o| o.id == load.id).for_each(|o| o.position = spot);
            self.portals.iter_mut().filter(|o| o.id == load.id).for_each(|o| o.position = spot);
            for s in self.switches.iter_mut().filter(|s| s.id == load.id) {
                let by = ((spot.0 - s.position.0) / UNIT, (spot.1 - s.position.1) / UNIT);
                (s.position, s.zone) = (spot, s.zone.translated(by));
            }
        }
    }

    /// Une image retirée du niveau a décalé les rangs : on les retrouve.
    fn rank(&mut self, i: usize) {
        let mut ranks: HashMap<i32, VecDeque<usize>> = HashMap::new();
        for (rank, piece) in self.pieces.iter().enumerate().filter(|(_, p)| p.id != 0) {
            ranks.entry(piece.id).or_default().push_back(rank);
        }
        for load in &mut self.loads[i] {
            let ranks = ranks.entry(load.id).or_default();
            load.pieces.retain_mut(|p| ranks.pop_front().map(|r| p.0 = r).is_some());
        }
    }

    /// Où est le joueur : les monte-charge lointains le rejoignent.
    pub fn watch(&mut self, player: Option<Vec2>) {
        self.watcher = player;
    }

    /// Monte-charge que touche le joueur : son rang, l'étage où il irait et s'il descendrait ; rien s'il est scellé.
    pub fn lift_at(&self, player: (f32, f32), body: (f32, f32)) -> Option<(usize, Option<(usize, bool)>)> {
        self.rigs.iter().enumerate().filter(|(_, r)| r.motion == Motion::Lift).find_map(|(i, r)| {
            let solid = self.loads[i].iter().flat_map(|l| &l.solids).next()?.0;
            // Il faut le toucher : une demi-unité de marge autour du corps.
            let zone = Polygon::rectangle((player.0 / UNIT, player.1 / UNIT), (body.0 + 0.5, body.1 + 1.0), 0.0)?;
            let way = r.way(&self.stops);
            ((way.is_some() || r.sealed) && zone.overlaps(&self.solids[solid].shape)).then_some((i, way))
        })
    }

    /// Point de passage ou d'arrêt le plus proche.
    pub fn haven(&self, at: Vec2) -> Option<Vec2> {
        let far = |p: &Vec2| (p.0 - at.0).hypot(p.1 - at.1);
        self.paths.points.iter().filter(|p| !p.flying).map(|p| p.at).chain(self.stops.iter().map(|s| s.at)).min_by(|a, b| far(a).total_cmp(&far(b)))
    }

    /// Premier mobile de cette étiquette.
    pub fn rig_mut(&mut self, tag: &str) -> Option<&mut Rig> {
        self.rigs.iter_mut().find(|r| r.tag.as_deref() == Some(tag))
    }

    /// GameObject.Disabled, décidé par un scénario : ni vu, ni solide.
    pub fn hide(&mut self, tag: &str, hide: bool) {
        let Some(id) = self.named(tag) else { return };
        let changed = if hide { self.hidden.insert(id) } else { self.hidden.remove(&id) };
        if let Some(i) = self.loads.iter().position(|l| l.iter().any(|l| l.id == id)).filter(|_| changed) {
            self.haul(i);
            self.loads[i].iter().flat_map(|l| &l.solids).for_each(|(s, _)| self.solids[*s].motion = (0.0, 0.0));
        }
    }

    /// Rectangle d'une pièce autour de sa position, avant rotation : (min, max, répétitions).
    fn local_rect(&self, piece: &Piece, image: &Image) -> ((f32, f32), (f32, f32), (f32, f32)) {
        let t = &self.textures[image.index];
        let (tw, th) = (t.width as f32, t.height as f32);
        let pixel = |origin: Origin| match origin {
            Origin::Center => ((t.width / 2) as f32, (t.height / 2) as f32),
            Origin::Outline(x, y) => (image.centroid.0 + x, image.centroid.1 + y),
        };
        match piece.shape {
            Shape::Polygon { ref points, .. } => {
                let min = points.iter().fold((f32::MAX, f32::MAX), |m, p| (m.0.min(p.0), m.1.min(p.1)));
                let max = points.iter().fold((f32::MIN, f32::MIN), |m, p| (m.0.max(p.0), m.1.max(p.1)));
                (min, max, (1.0, 1.0))
            }
            Shape::Area { size: (w, h), stretch, scale } => {
                let tiles = if stretch { (1.0, 1.0) } else { (w / scale / tw, h / scale / th) };
                ((-w / 2.0, -h / 2.0), (w / 2.0, h / 2.0), tiles)
            }
            Shape::Resized { size: (w, h), origin } => {
                let (ox, oy) = pixel(origin);
                let (sx, sy) = (w / tw, h / th);
                ((-ox * sx, -oy * sy), ((tw - ox) * sx, (th - oy) * sy), (1.0, 1.0))
            }
            Shape::Sprite { scale, origin } => {
                let (ox, oy) = pixel(origin);
                ((-ox * scale, -oy * scale), ((tw - ox) * scale, (th - oy) * scale), (1.0, 1.0))
            }
        }
    }

    /// Caméra qui montre tout le plan de jeu et l'avant-plan.
    pub fn fit(&self, screen: (f32, f32)) -> Camera {
        let (mut min, mut max) = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
        // Les grands aplats _full* masquent les abords : ils fausseraient le cadrage.
        for p in self.pieces.iter().filter(|p| (4..=GAME).contains(&p.layer) && !p.texture.contains("/_full")) {
            let Some(image) = self.images.get(&p.texture) else { continue };
            let (a, b, _) = self.local_rect(p, image);
            let (s, c) = p.rotation.sin_cos();
            for (x, y) in [(a.0, a.1), (b.0, a.1), (a.0, b.1), (b.0, b.1)] {
                let point = (p.position.0 + x * c - y * s, p.position.1 + x * s + y * c);
                min = (min.0.min(point.0), min.1.min(point.1));
                max = (max.0.max(point.0), max.1.max(point.1));
            }
        }
        if min.0 > max.0 {
            return Camera { center: (0.0, 0.0), zoom: 1.0 };
        }
        let zoom = (screen.0 / (max.0 - min.0).max(1.0)).min(screen.1 / (max.1 - min.1).max(1.0));
        Camera { center: ((min.0 + max.0) / 2.0, (min.1 + max.1) / 2.0), zoom }
    }

    /// Triangles visibles à l'écran, avec l'indice de leur texture.
    /// `dynamic` : ce qui bouge (le joueur), dessiné en dernier.
    pub fn build(&self, camera: &Camera, screen: (f32, f32), collisions: bool, dynamic: &[Fixed]) -> Vec<(usize, [Vertex; 6])> {
        let overlay = if collisions { &self.collisions[..] } else { &[] };
        let place = |f: &Fixed| {
            let q = f.corners.map(|((x, y), (u, v))| Vertex {
                position: [
                    (x - camera.center.0) * camera.zoom * 2.0 / screen.0,
                    -(y - camera.center.1) * camera.zoom * 2.0 / screen.1,
                ],
                uv: [u, v],
                color: f.color,
                mode: f.mode as u32,
            });
            (f.image, [q[0], q[1], q[2], q[2], q[1], q[3]])
        };
        let mut quads = self.layers(camera, screen, 0..=GAME - 1);
        quads.extend(dynamic.iter().filter(|f| f.under).map(place));
        quads.extend(self.layers(camera, screen, GAME..=GAME));
        // Les collisions passent sous ce qui bouge.
        quads.extend(overlay.iter().chain(dynamic.iter().filter(|f| !f.under)).map(place));
        quads
    }

    /// Plan FULLBRIGHT et lueurs d'explosion, dessinés après l'éclairage.
    pub fn fullbright(&self, camera: &Camera, screen: (f32, f32)) -> Vec<(usize, [Vertex; 6])> {
        let mut quads = self.layers(camera, screen, FULLBRIGHT..=FULLBRIGHT);
        let Some(image) = self.images.get(FLASH_TEXTURE) else { return quads };
        for f in &self.flashes {
            let fade = f.left / f.total;
            let range = f.range * (1.3 - fade * 0.8);
            let corner = |cx: f32, cy: f32| Vertex {
                position: [
                    (f.position.0 + (cx * 2.0 - 1.0) * range - camera.center.0) * camera.zoom * 2.0 / screen.0,
                    -(f.position.1 + (cy * 2.0 - 1.0) * range - camera.center.1) * camera.zoom * 2.0 / screen.1,
                ],
                uv: [cx, cy],
                // Alpha nul : la lueur s'ajoute à l'image.
                color: [fade * f.strength, fade * f.strength * 0.75, fade * f.strength * 0.35, 0.0],
                mode: Mode::Plain as u32,
            };
            let q = [corner(0.0, 0.0), corner(1.0, 0.0), corner(0.0, 1.0), corner(1.0, 1.0)];
            quads.push((image.index, [q[0], q[1], q[2], q[2], q[1], q[3]]));
        }
        quads
    }

    pub fn lighting(&self, camera: &Camera, screen: (f32, f32)) -> Lighting {
        let mut lighting = Lighting {
            map: self.layers(camera, screen, LIGHTMAP..=LIGHTMAP),
            additive: self.layers(camera, screen, LIGHTMAP_ADDITIVE..=LIGHTMAP_ADDITIVE),
            ..Lighting::default()
        };
        for light in self.lights.iter().filter(|l| l.on) {
            let Some(image) = self.images.get(&light.texture) else { continue };
            let (s, c) = light.rotation.sin_cos();
            let [r, g, b] = light.color;
            // PointLight_Light : la texture est élevée à la puissance 1 / intensité².
            let exponent = 1.0 / light.intensity.max(0.05).powi(2);
            let corner = |cx: f32, cy: f32| {
                let (lx, ly) = ((cx * 2.0 - 1.0) * light.range, (cy * 2.0 - 1.0) * light.range);
                let x = light.position.0 + lx * c - ly * s - camera.center.0;
                let y = light.position.1 + lx * s + ly * c - camera.center.1;
                Vertex {
                    position: [x * camera.zoom * 2.0 / screen.0, -y * camera.zoom * 2.0 / screen.1],
                    uv: [cx, cy],
                    color: [r, g, b, exponent],
                    mode: Mode::Light as u32,
                }
            };
            let q = [corner(0.0, 0.0), corner(1.0, 0.0), corner(0.0, 1.0), corner(1.0, 1.0)];
            let outside = |axis: usize, side: f32| q.iter().all(|v| v.position[axis] * side > 1.0);
            if outside(0, 1.0) || outside(0, -1.0) || outside(1, 1.0) || outside(1, -1.0) {
                continue;
            }
            let list = if light.additive { &mut lighting.additive_lights } else { &mut lighting.map_lights };
            list.push((image.index, [q[0], q[1], q[2], q[2], q[1], q[3]]));
        }
        lighting
    }

    fn layers(&self, camera: &Camera, screen: (f32, f32), which: std::ops::RangeInclusive<usize>) -> Vec<(usize, [Vertex; 6])> {
        let mut quads = Vec::new();
        for p in self.pieces.iter().filter(|p| which.contains(&p.layer) && (self.hidden.is_empty() || !self.hidden.contains(&p.id))) {
            let Some(image) = self.images.get(&p.texture) else { continue };
            let (a, b, tiles) = self.local_rect(p, image);
            let (s, c) = p.rotation.sin_cos();
            let parallax = 1.0 - LAYERS[p.layer].1;
            if let Shape::Polygon { points, size } = &p.shape {
                // TexturePolygon : triangles en éventail depuis le premier sommet.
                let vertex = |&(lx, ly): &(f32, f32)| {
                    let x = p.position.0 + lx * c - ly * s - camera.center.0 * parallax;
                    let y = p.position.1 + lx * s + ly * c - camera.center.1 * parallax;
                    Vertex {
                        position: [x * camera.zoom * 2.0 / screen.0, -y * camera.zoom * 2.0 / screen.1],
                        uv: [((lx + size.0 / 2.0) / size.0).abs(), ((ly + size.1 / 2.0) / size.1).abs()],
                        color: p.color,
                        mode: p.mode as u32,
                    }
                };
                let corners: Vec<Vertex> = points.iter().map(vertex).collect();
                for pair in corners.windows(2).skip(1) {
                    let (a, b, d) = (corners[0], pair[0], pair[1]);
                    quads.push((image.index, [a, b, d, d, d, d]));
                }
                continue;
            }
            // cx et cy valent 0 ou 1 : les quatre coins.
            let corner = |cx: f32, cy: f32| {
                let lx = a.0 + (b.0 - a.0) * cx;
                let ly = a.1 + (b.1 - a.1) * cy;
                let x = p.position.0 + lx * c - ly * s - camera.center.0 * parallax;
                let y = p.position.1 + lx * s + ly * c - camera.center.1 * parallax;
                let u = if p.flip_h { 1.0 - cx } else { cx };
                let v = if p.flip_v { 1.0 - cy } else { cy };
                Vertex {
                    position: [x * camera.zoom * 2.0 / screen.0, -y * camera.zoom * 2.0 / screen.1],
                    uv: [u * tiles.0, v * tiles.1],
                    color: p.color,
                    mode: p.mode as u32,
                }
            };
            let q = [corner(0.0, 0.0), corner(1.0, 0.0), corner(0.0, 1.0), corner(1.0, 1.0)];
            // Hors écran : les quatre coins du même côté.
            let outside = |axis: usize, side: f32| q.iter().all(|v| v.position[axis] * side > 1.0);
            if !(outside(0, 1.0) || outside(0, -1.0) || outside(1, 1.0) || outside(1, -1.0)) {
                quads.push((image.index, [q[0], q[1], q[2], q[2], q[1], q[3]]));
            }
        }
        quads
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn une_porte_scellee_se_referme() {
        let shape = Polygon::rectangle((0.0, 0.0), (1.0, 10.0), 0.0).unwrap();
        let mut solids = vec![Solid { shape, kind: Kind::Plain, climbable: false, motion: (0.0, 0.0), lift: false, surface: Default::default() }];
        let mut door = Door { id: 1, solid: 0, side: false, length: 10.0, opening: true, risen: 0.0, lock: Lock::default() };
        let step = door.advance(1.0);
        displace(&door, step, &mut solids, &mut []);
        assert!(!solids[0].shape.contains((0.0, 0.0)));
        let back = -std::mem::take(&mut door.risen);
        displace(&door, back, &mut solids, &mut []);
        assert!(solids[0].shape.contains((0.0, 4.5)) && solids[0].shape.contains((0.0, -4.5)));
    }

    #[test]
    fn restaure_les_bords_rognes() {
        let atlas = Texture { width: 2, height: 1, rgba: vec![1, 2, 3, 4, 5, 6, 7, 8] };
        let bounds = Bounds { rect: [1, 0, 1, 1], origin: (0.0, 0.0), original: (3.0, 1.0) };
        let t = untrim(&atlas, &bounds).unwrap();
        assert_eq!((t.width, t.height), (3, 1));
        assert_eq!(t.rgba, [0, 0, 0, 0, 5, 6, 7, 8, 0, 0, 0, 0]);
    }
}
