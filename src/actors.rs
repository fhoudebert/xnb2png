//! Personnages d'un niveau (apparence, équipement, pose) et formes de collision.
use crate::anim::{self, Animation};
use crate::combat::{Moves, Stance, Weapon};
use crate::equipment::{Equipment, Gear, Slot};
use crate::scene::{self, Frame};
use crate::character::{self, find, player_color, Traits};
use crate::level::UNIT;
use crate::loot::Spill;
use crate::trade::{self, Line, Offer};
use crate::objects::{self, dotnet_random};
use crate::scene::Mode;
use crate::shots::Explosion;
use crate::story::Part;
use crate::xnb::{self, Texture};
use crate::{beasts, dialogue, sentry, skin, tdict};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::error::Error;
use std::fs;
use std::path::Path;
use std::sync::Mutex;

/// Quadrilatère déjà placé : coins (position, uv) dans l'ordre haut-gauche, haut-droit,
/// bas-gauche, bas-droit.
pub struct Fixed {
    pub image: usize,
    pub corners: [((f32, f32), (f32, f32)); 4],
    pub color: [f32; 4],
    pub mode: Mode,
    /// Dessiné sous le décor du plan GAME : le sol cache ce qui s'y enfonce.
    pub under: bool,
}

/// Personnage tel qu'enregistré dans le niveau.
pub struct Placed {
    pub class: String,
    pub id: i32,
    /// Position en pixels : centre du corps physique.
    pub position: (f32, f32),
    pub facing_left: bool,
    pub skinfile: Option<String>,
    /// CharacterState enregistré : UP, ONCHAIR, SITTING...
    pub state: String,
    /// Largeur et hauteur du corps, en unités du monde.
    pub size: (f32, f32),
    /// Rotation du corps : les sentinelles se fixent aussi aux murs et aux plafonds.
    pub rotation: f32,
    /// StartingObjects : ce que le niveau lui donne.
    pub items: Vec<String>,
    /// Respawn : mort, il revient.
    pub respawn: bool,
    /// AIState enregistré : WANDER, STATIONARY... Seuls les animaux le suivent.
    pub mood: String,
    /// Tag : le nom que lui donnent les événements.
    pub tag: Option<String>,
    /// Absent tant que l'histoire ne l'appelle pas.
    pub disabled: bool,
    /// Triggered : mots qu'il connaît dès le départ, et réserve dont il sort.
    pub own: String,
    pub pool: Option<String>,
}

/// Couleur verte d'origine des textures : la remplacer par elle-même ne change rien.
const ART_GREEN: [f32; 3] = [64.0 / 255.0, 87.0 / 255.0, 53.0 / 255.0];

pub struct Human {
    atlas_size: (f32, f32),
    straight: Animation,
    dict: tdict::TextureDictionary,
    image: usize,
}

/// Nature d'un personnage : elle choisit ses animations et son dessin.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    Human,
    Sentry,
    Dog,
    Bird,
    /// Lapins, rats et écureuils.
    Vermin,
    /// Cerfs et chevaux.
    Ungulate,
    Fish,
    Hippocamp,
    /// Géants et cyclopes : des hommes en plus grand, avec leurs propres gestes.
    Giant,
}

impl Kind {
    /// Type de la fiche.
    fn read(kind: &str) -> Option<Kind> {
        Some(match kind {
            "HUMAN" => Kind::Human,
            "SENTRY" => Kind::Sentry,
            "DOG" => Kind::Dog,
            "BIRD" => Kind::Bird,
            "VERMIN" => Kind::Vermin,
            "UNGULATE" => Kind::Ungulate,
            "GIANT" => Kind::Giant,
            "FISH" => Kind::Fish,
            "HIPPOCAMP" => Kind::Hippocamp,
            _ => return None,
        })
    }

    pub fn beast(self) -> bool {
        !matches!(self, Kind::Human | Kind::Sentry | Kind::Giant)
    }

    /// Il vit dans l'eau.
    pub fn swims(self) -> bool {
        matches!(self, Kind::Fish | Kind::Hippocamp)
    }

    /// Dossier de ses animations et de ses apparences, puis dictionnaire de ses textures.
    fn names(self) -> (&'static str, &'static str) {
        match self {
            Kind::Human => ("Human", "tdict_packed_human_dict.xnb"),
            Kind::Sentry => ("sentry", "tdict_packed_sentry_dict.xnb"),
            Kind::Dog => ("dog", "tdict_packed2_dogdict.xnb"),
            Kind::Bird => ("Bird", "tdict_packed_bird_dict.xnb"),
            Kind::Vermin => ("vermin", "tdict_packed_vermin_dict.xnb"),
            Kind::Ungulate => ("ungulate", "tdict_packed_ungulate_dict.xnb"),
            Kind::Giant => ("giant", "tdict_packed_giant_dict.xnb"),
            Kind::Fish => ("fish", "tdict_packed_fish_dict.xnb"),
            Kind::Hippocamp => ("hippocamp", "tdict_packed_hippocamp_dict.xnb"),
        }
    }

    fn folder(self, content: &Path) -> Option<std::path::PathBuf> {
        let name = self.names().0;
        ["Animation/", "Animations/", ""].iter().find_map(|f| find(content, &format!("{f}{name}")))
    }

    fn hips(self) -> (f32, f32) {
        match self {
            Kind::Human => anim::HUMAN_HIP_OFFSET,
            Kind::Sentry => sentry::HIP_OFFSET,
            // ClassProperties.cs : à l'échelle de l'animal.
            Kind::Dog => (-18.0, -18.0),
            Kind::Ungulate | Kind::Hippocamp => (-15.0, -15.0),
            Kind::Bird | Kind::Vermin | Kind::Giant | Kind::Fish => (0.0, 0.0),
        }
    }
}

/// Les animations qui existent, avec leur nom.
fn animations(content: &Path, kind: Kind, names: &[&'static str]) -> (Vec<&'static str>, Vec<Animation>) {
    let folder = kind.folder(content);
    let load = |n: &str| {
        let mut a = anim::read(&fs::read(find(folder.as_deref()?, &format!("{n}.xnb"))?).ok()?).ok()?;
        // « default\torso » : la nage de l'hippocampe garde le dossier d'où venaient ses images.
        for t in &mut a.textures {
            t.name = t.name.rsplit('\\').next().unwrap_or_default().to_string();
        }
        a.offset_hips(kind.hips());
        Some(a)
    };
    names.iter().filter_map(|&n| Some((n, load(n)?))).unzip()
}

fn assets(content: &Path, kind: Kind, textures: &mut Vec<Texture>) -> Result<Human, Box<dyn Error>> {
    let folder = kind.folder(content).ok_or("animations introuvables dans Content")?;
    let animation = |name: &str| -> Result<Animation, Box<dyn Error>> {
        let path = find(&folder, name).ok_or_else(|| format!("introuvable : {name}"))?;
        let mut a = anim::read(&fs::read(path)?)?;
        a.offset_hips(kind.hips());
        Ok(a)
    };
    let file = kind.names().1;
    let path = find(content, file).ok_or_else(|| format!("{file} introuvable"))?;
    let dict = tdict::read(&fs::read(path)?)?;
    let atlas = find(content, &format!("{}.xnb", dict.atlas)).ok_or("atlas des personnages introuvable")?;
    let image = textures.len();
    let atlas = xnb::read_texture(&fs::read(atlas)?)?;
    let atlas_size = (atlas.width as f32, atlas.height as f32);
    textures.push(atlas);
    Ok(Human { atlas_size, straight: animation("straight.xnb")?, dict, image })
}

/// Apparence d'un personnage.
#[derive(Clone)]
pub struct Look {
    pub kind: Kind,
    replacements: skin::Skin,
    color: [f32; 4],
    scale: f32,
    /// Boutique : nom et marchandises ; vide pour les autres.
    pub name: String,
    pub sells: Vec<Offer>,
    /// Ce qu'il offre au cours d'un dialogue.
    pub gifts: Vec<Offer>,
    /// Armurier ou maître d'armes : ce qu'il fait progresser, et le niveau le plus haut qu'il vend.
    pub teaches: Option<(Line, u32)>,
    /// ResetOnReEnter.
    resets: bool,
    habit: Option<String>,
    items: Vec<String>,
    traits: Traits,
    part: Part,
}

fn look(content: &Path, assets: &Human, kits: &Kits, actor: &Placed, colors_xml: &str) -> Result<Look, String> {
    let characters = find(content, "Characters");
    let sheet = match characters.as_deref().map(|dir| character::load(dir, &actor.class)) {
        Some(Ok(sheet)) => sheet,
        _ => return Err(format!("fiche de personnage {}", actor.class)),
    };
    if actor.disabled && sheet.part.presence.is_free() {
        return Err(format!("personnage que seul un scénario appelle {}", actor.class));
    }
    let Some(kind) = Kind::read(&sheet.kind).filter(|k| *k == Kind::Human || kits.contains_key(k)) else {
        return Err(format!("personnage de type {}", sheet.kind));
    };
    // Le jeu tire l'apparence au hasard ; ici elle dépend de l'identifiant, donc stable.
    let file = actor.skinfile.clone().or_else(|| {
        (!sheet.skins.is_empty()).then(|| sheet.skins[dotnet_random(actor.id, sheet.skins.len())].clone())
    });
    let replacements = file
        .and_then(|f| find(content, &format!("Skins/{}/{f}.xml", kind.names().0)))
        .and_then(|p| fs::read_to_string(p).ok())
        .map(|xml| match kits.get(&kind) {
            Some(kit) if kind.beast() => skin::beast(&skin::parse(&xml), &kit.assets.dict),
            Some(kit) => {
                // Vue de dos ou de trois quarts : même image, suivie de « -b ».
                let all = skin::parse(&xml).into_iter().flat_map(|(n, t)| [(format!("{n}-b"), format!("{t}-b")), (n, t)]);
                all.filter(|(_, t)| kit.assets.dict.entries.contains_key(t)).collect()
            }
            None => skin::human(&skin::parse(&xml), &assets.straight, &assets.dict, sheet.traits.feathered),
        })
        .unwrap_or_default();
    let [r, g, b] = player_color(colors_xml, &sheet.color).map_or(ART_GREEN, |c| c.map(|v| f32::from(v) / 255.0));
    // Ce que donne le niveau passe d'abord ; les tirages aussi dépendent de l'identifiant.
    let mut sheet = sheet;
    if sheet.follows_owner {
        // ActionsFromOwner : il suit et se bat selon la fiche du joueur.
        if let Some(Ok(owner)) = characters.as_deref().map(|dir| character::load(dir, "Player")) {
            (sheet.part.feuds, sheet.part.follows) = (owner.part.feuds, owner.part.follows);
        }
    }
    let drawn = sheet.choices.iter().enumerate().map(|(i, list)| list[dotnet_random(actor.id.wrapping_add(i as i32 + 1), list.len())].clone());
    let hands = sheet.hands.filter(|_| kind != Kind::Human);
    let mut traits = sheet.traits;
    if !sheet.poses.is_empty() {
        traits.statue = Some(sheet.poses[dotnet_random(actor.id, sheet.poses.len())].clone());
    }
    let scale = sheet.scale + (dotnet_random(actor.id, 1000) as f32 / 500.0 - 1.0) * if kind.beast() { sheet.spread } else { 0.0 };
    let items = hands.into_iter().chain(actor.items.iter().cloned()).chain(sheet.items).chain(drawn).filter(|n| !n.is_empty()).collect();
    Ok(Look { kind, replacements, color: [r, g, b, 1.0], scale, name: sheet.name, sells: sheet.sells, gifts: sheet.gifts, teaches: sheet.teaches, resets: sheet.resets, habit: sheet.habit, items, traits, part: sheet.part })
}

impl Look {
    /// AnimationScale.
    pub fn size(&self) -> f32 {
        self.scale
    }

    pub fn resize(&mut self, scale: f32) {
        self.scale = scale;
    }

    /// SecondHead : la gueule ouverte du chien qui mord.
    pub fn jaws(&self) -> (String, String) {
        ("head".to_string(), format!("{}-b", self.replacements.get("head").map_or("head", String::as_str)))
    }
}

/// Habillage de chaque pièce d'armure (ArmorSkin), par classe.
pub fn armor_skins(content: &Path, assets: &Human) -> HashMap<String, skin::Skin> {
    let skin = |name: &str| {
        let file = objects::load_class(content, name)?.text("ArmorSkin")?.to_string();
        let xml = fs::read_to_string(find(content, &format!("Skins/Armor/{file}.xml"))?).ok()?;
        Some(skin::human(&skin::parse(&xml), &assets.straight, &assets.dict, false))
    };
    trade::classes(content, "Armor").into_iter().filter_map(|name| Some((name.clone(), skin(&name)?))).collect()
}

/// Dessine une pose (et le haut du corps superposé) avec l'équipement, comme DrawBone.
pub fn draw(assets: &Human, look: &Look, gear: &Equipment, stance: &Stance, position: (f32, f32), facing_left: bool, alpha: f32) -> Vec<Fixed> {
    let (atlas_w, atlas_h) = assets.atlas_size;
    let mirror = if facing_left { -1.0 } else { 1.0 };
    let mut out = Vec::new();
    // En vol, ses ailes sont des os : le torse les montre déjà repliées, il ne les porte plus.
    let spread = look.traits.feathered && stance.main.anim.keyframes[0].bones.iter().any(|b| b.name.starts_with("wing"));
    for (texture, bone, pose) in scene::compose(&stance.main, stance.blend.as_ref()) {
        let name = gear.skin.get(texture).or_else(|| look.replacements.get(texture)).map_or(texture, String::as_str);
        if matches!(name, "skirt-top" | "skirt-bottom") {
            continue;
        }
        let bare = Some(name.replace(skin::FOLDED, "")).filter(|_| spread && name.contains(skin::FOLDED));
        let name = bare.as_deref().unwrap_or(name);
        // Sans arme ou sans bouclier, l'os correspondant n'est pas dessiné.
        let held = if bone.name.contains("weapon") {
            match gear.weapon {
                Some(g) => Some(g),
                None => continue,
            }
        } else if bone.name.contains("shield") {
            let side = gear.shield_side.filter(|_| name == "shield-b");
            match side.or(gear.shield) {
                Some(g) => Some(g),
                None => continue,
            }
        } else {
            None
        };
        // (image, rectangle dans l'image, origine, taille de l'image, échelle de la texture)
        let (image, [rx, ry, w, h], origin, (tw, th), scale) = match held {
            Some(g) => {
                let (w, h) = g.size;
                (g.image, [0.0, 0.0, w, h], ((w / 2.0).floor(), (h / 2.0).floor()), g.size, 1.0)
            }
            None => {
                let Some(e) = assets.dict.entries.get(name) else { continue };
                (assets.image, e.rect.map(|v| v as f32), e.origin, (atlas_w, atlas_h), look.scale * look.traits.grain)
            }
        };
        let (s, c) = pose.rotation.sin_cos();
        let corner = |cx: f32, cy: f32| {
            let (lx, ly) = ((cx - origin.0) * scale, (cy - origin.1) * scale);
            let x = (pose.x * look.scale + lx * c - ly * s) * mirror;
            let y = pose.y * look.scale + lx * s + ly * c;
            let u = if bone.flip_h { w - cx } else { cx };
            let v = if bone.flip_v { h - cy } else { cy };
            ((position.0 + x, position.1 + y), ((rx + u) / tw, (ry + v) / th))
        };
        out.push(Fixed {
            image,
            corners: [corner(0.0, 0.0), corner(w, 0.0), corner(0.0, h), corner(w, h)],
            color: [look.color[0], look.color[1], look.color[2], look.color[3] * alpha],
            mode: Mode::Object,
            under: look.kind == Kind::Sentry,
        });
    }
    out
}

/// Une image d'objet (centrée, tournée) à dessiner hors des mains.
pub fn sprite(gear: Gear, position: (f32, f32), rotation: f32, color: [f32; 4]) -> Fixed {
    let (w, h) = gear.size;
    let (s, c) = rotation.sin_cos();
    let corner = |cx: f32, cy: f32| {
        let (x, y) = ((cx - 0.5) * w, (cy - 0.5) * h);
        ((position.0 + x * c - y * s, position.1 + x * s + y * c), (cx, cy))
    };
    Fixed { image: gear.image, corners: [corner(0.0, 0.0), corner(1.0, 0.0), corner(0.0, 1.0), corner(1.0, 1.0)], color, mode: Mode::Object, under: false }
}

/// Un os placé dans le monde (unités du monde), pour savoir qui touche quoi.
#[derive(Clone, Copy)]
pub struct Limb<'a> {
    pub name: &'a str,
    pub center: (f32, f32),
    pub rotation: f32,
    /// Taille de l'image avant rognage.
    pub size: (f32, f32),
    pub scale: f32,
    /// Personnage tourné vers la gauche.
    pub mirrored: bool,
}

/// Les os d'une pose, `position` en unités du monde (CFunc.GetBonePosition).
pub fn limbs<'a>(assets: &Human, look: &Look, stance: &Stance<'a>, position: (f32, f32), facing_left: bool) -> Vec<Limb<'a>> {
    let mirror = if facing_left { -1.0 } else { 1.0 };
    let place = |(texture, bone, pose): scene::Item<'a>| {
        let name = look.replacements.get(texture).map_or(texture, String::as_str);
        let (w, h) = assets.dict.entries.get(name)?.original;
        let scale = look.scale;
        Some(Limb {
            name: bone.name.as_str(),
            center: (position.0 + pose.x * scale * mirror / UNIT, position.1 + pose.y * scale / UNIT),
            rotation: pose.rotation * mirror,
            size: (w * scale * look.traits.grain / UNIT, h * scale * look.traits.grain / UNIT),
            scale,
            mirrored: facing_left,
        })
    };
    scene::compose(&stance.main, stance.blend.as_ref()).into_iter().filter_map(place).collect()
}

/// Ceux qu'invoque le joueur (CharactersSpawnOnRemove), et combien en garder en réserve de chaque sorte.
const SUMMONED: [(&str, usize); 4] = [("spawned/sentry_friend", sentry::MOST), ("spawned/soldier_friend", 4), ("spawned/wolf_friend", 4), ("spawned/hawk_friend", 6)];

/// Animations du joueur et des personnages ; celles qui manquent sont ignorées.
const ANIMATIONS: &[&str] = &[
    "base-stand", "walk", "run", "jump-up", "jump-down", "climb", "climb-idle", "crouch-idle", "crouch-walk",
    "idle", "idle-spear", "walk-spear", "torso-shield-block", "torso-shield-bash", "torso-meleethrust-charge",
    "torso-meleethrust-release", "torso-meleethrust-release-spear", "torso-meleethrust-charge-spear", "sprint",
    "onchair_idle", "sitting_idle", "prone-back-idle",
    "torso-throw-charge", "torso-throw-release", "torso-throw-charge-bow", "torso-throw-release-bow",
    "torso-throw-charge-spear", "torso-throw-release-spear", "torso-throw-charge-javelin", "torso-throw-release-javelin",
    "torso-throw-charge-knife", "torso-throw-release-knife", "torso-throw-charge-sling", "torso-throw-release-sling",
    "idle-bow", "walk-bow", "run-bow", "sprint-bow", "crouch-idle-bow", "crouch-walk-bow", "jump-up-bow", "jump-down-bow",
    "idle-sling", "walk-sling",
    "roll", "rollback", "flying-dash", "flying-dashback",
    "walkback", "runback", "runback-bow", "runback-hands", "jumpback-up", "jumpback-down", "walkback-combat",
    "merchant-idle-apothecary", "merchant-idle-hammer", "merchant-idle-weaponpose", "merchant-idle-weaponsharpen",
    "torso-blockstun", "torso-item-drink", "torso-item-repair", "torso-onfire", "place-trap", "death-quick01", "death-quick02",
    "torso-meleeup-charge", "torso-meleeup-release", "torso-meleeup-charge-hands", "torso-meleeup-release-hands",
    "torso-meleedown-charge", "torso-meleedown-release", "torso-meleedown-charge-hands", "torso-meleedown-release-hands",
    "divine_rise", "divine_inair", "prone-front-kneel", "prone-front-recover-b", "thetis_rise",
    "swimming-idle", "swimming-forward", "swimming-back",
    "flying-idle", "flying-forward", "flying-backward", "flying-wings-idle", "riding", "riding-mount", "riding-dismount", "special-groundpound", "special-lunge", "special-airlunge", "torso-carry-pot", "divine_goddeath",
    "prone-back-inair", "prone-back-recover", "idle-daphne", "daphne-awake", "item-lyre", "gesture-weaponfidgit",
    "divine_rise_end", "onground_stand", "onground_idle",
    "statue_pose01", "statue_pose02", "statue_pose03", "statue_pose04", "statue_pose05", "statue_pose06", "statue_pose07", "statue_pose08", "statue_pose09",
];

/// Celles d'un géant ; les chutes remplacent « death-quick ».
const GIANT: &[&str] = &[
    "idle", "idle-b", "idle-combat", "walk", "walk-b", "run", "jump-up", "jump-down", "stomp", "die-forward", "die-up",
    "torso-blockstun", "torso-shield-block", "torso-talk", "torso-talk-neutral", "torso-gesture-point-combat", "torso-gesture-emphasis01-combat",
    "torso-meleethrust-charge", "torso-meleethrust-release", "torso-meleethrust-release-spear", "torso-meleeup-charge", "torso-meleeup-release",
    "torso-meleedown-charge", "torso-meleedown-release", "torso-throw-charge", "torso-throw-release",
    "walkback", "transform", "create", "create-lightning", "create-idle",
];

/// De quoi dessiner et animer les sentinelles ou une sorte d'animaux.
pub struct Kit {
    pub names: Vec<&'static str>,
    pub anims: Vec<Animation>,
    assets: Human,
}

type Kits = HashMap<Kind, Kit>;

impl Kit {
    fn load(content: &Path, kind: Kind, textures: &mut Vec<Texture>) -> Option<Kit> {
        let wanted = match kind {
            Kind::Sentry => &sentry::ANIMATIONS[..],
            Kind::Giant => GIANT,
            _ => beasts::animations(kind),
        };
        let assets = assets(content, kind, textures).map_err(|e| eprintln!("{kind:?} : {e}")).ok()?;
        let (names, anims) = animations(content, kind, wanted);
        (names.len() == wanted.len()).then_some(Kit { names, anims, assets })
    }
}

/// Un personnage non joueur, avec son apparence et ce qu'il porte.
pub struct Npc {
    pub spawn: Placed,
    pub look: Look,
    pub gear: Equipment,
    /// Arme de jet, sortie quand le joueur est loin.
    pub far: Option<Equipment>,
    pub traits: Traits,
    /// Ce que l'histoire change pour lui.
    pub part: Part,
    /// Dialogues déjà tenus, par UseClass.
    pub said: HashMap<i32, u32>,
    /// Santé gardée d'une visite précédente.
    pub health: Option<f32>,
    /// Sentinelle du joueur, en réserve tant qu'il ne l'a pas posée.
    pub dormant: bool,
    /// Réserve d'un lieu d'apparition (voir spawners.rs) : il n'existe que quand on l'en tire.
    pub pool: Option<String>,
    /// Arcs qu'un scénario lui donnera : ceux d'Artémis blessée.
    pub spares: Vec<Equipment>,
    /// Il frappe le sol du pied ou du poing.
    pub stomp: Option<Stomp>,
}

/// Coup au sol (ares_stomp, otus_stomp...) : le geste, l'image où il porte, et le souffle.
#[derive(Clone)]
pub struct Stomp {
    pub gesture: String,
    pub frame: f32,
    pub blast: Explosion,
    pub effect: String,
    pub reach: f32,
    /// Temps entre deux coups.
    pub every: f32,
}

impl Stomp {
    fn load(content: &Path, item: &str) -> Option<Stomp> {
        let class = objects::load_class(content, &item.replace('\\', "/")).filter(|c| c.flag("ExplodeOnUse"))?;
        let n = |name, default| class.number(name).unwrap_or(default);
        Some(Stomp {
            gesture: class.text("UseAnimation")?.to_string(),
            frame: n("UseFrame", 0.0),
            blast: Explosion::read(&class)?,
            effect: class.text("ExplosionParticleEffect").unwrap_or("impact-stomp").to_string(),
            reach: n("AIRangeMax", 30.0),
            every: n("AINextFiringTime", 10.0) / n("AIFiringNumberMax", 1.0).max(1.0),
        })
    }
}

impl Npc {
    /// Le niveau ne retient rien de lui. `staying` : on ne l'a pas quitté.
    pub fn returns(&self, staying: bool) -> bool {
        self.spawn.respawn || (self.look.resets && !staying)
    }

    /// Ce qu'il peut lâcher en mourant, arme en main comprise.
    pub fn spill(&self) -> Spill {
        let arms = [Some(&self.gear), self.far.as_ref()].into_iter().flatten().map(|g| g.classfile.clone()).filter(|c| !c.is_empty());
        Spill { at: (0.0, 0.0), table: self.traits.loot.clone(), rate: self.traits.loot_rate, contents: vec![], always: arms.chain(self.traits.drops.clone()).collect() }
    }

    pub fn color(&self) -> [f32; 4] {
        self.look.color
    }

    /// Posée par le joueur : elle n'est pas une entité du niveau.
    pub fn summoned(&self) -> bool {
        self.spawn.id < 0 && self.spawn.class.starts_with("spawned/")
    }

    /// Animation de repos selon la posture, dans l'ordre de préférence.
    pub fn rest(&self) -> [String; 4] {
        let pose = match self.spawn.state.as_str() {
            "ONCHAIR" => "onchair_idle".to_string(),
            "SITTING" => "sitting_idle".to_string(),
            // Ses os tombent d'une pose debout, et y reviennent.
            "DEAD" if self.traits.reforms.is_some() => "idle".to_string(),
            "DEAD" | "GROUND" => "prone-back-idle".to_string(),
            _ if !self.gear.style.is_empty() => format!("idle-{}", self.gear.style),
            _ => "idle".to_string(),
        };
        [self.look.habit.clone().unwrap_or_default(), pose, "idle".to_string(), "base-stand".to_string()]
    }
}

/// Le personnage « Player » du niveau, avec de quoi l'animer.
pub struct Hero {
    pub spawn: Placed,
    /// Faux si le niveau n'enregistre pas de joueur : il n'apparaît qu'en y entrant.
    pub placed: bool,
    pub anims: Vec<Animation>,
    pub names: Vec<&'static str>,
    assets: Human,
    look: Look,
    kits: Kits,
}

impl Hero {
    pub fn animation(&self, name: &str) -> Option<usize> {
        self.names.iter().position(|n| *n == name)
    }

    pub fn moves(&self) -> Moves<'_> {
        Moves { anims: &self.anims, names: &self.names }
    }

    pub fn assets(&self) -> &Human {
        &self.assets
    }

    /// Animations de ce personnage.
    pub fn moves_of(&self, npc: &Npc) -> Moves<'_> {
        match self.kits.get(&npc.look.kind) {
            Some(kit) => Moves { anims: &kit.anims, names: &kit.names },
            None => self.moves(),
        }
    }

    pub fn assets_of(&self, npc: &Npc) -> &Human {
        self.kits.get(&npc.look.kind).map_or(&self.assets, |k| &k.assets)
    }

    pub fn color(&self) -> [f32; 4] {
        self.look.color
    }

    pub fn traits(&self) -> &Traits {
        &self.look.traits
    }

    pub fn draw(&self, gear: &Equipment, stance: &Stance, position: (f32, f32), facing_left: bool) -> Vec<Fixed> {
        draw(&self.assets, &self.look, gear, stance, position, facing_left, 1.0)
    }

    pub fn limbs<'a>(&self, stance: &Stance<'a>, position: (f32, f32), facing_left: bool) -> Vec<Limb<'a>> {
        limbs(&self.assets, &self.look, stance, position, facing_left)
    }

    /// Debout à sa position enregistrée.
    pub fn standing(&self, gear: &Equipment) -> Vec<Fixed> {
        let (k, poses) = self.anims[0].pose(0.0);
        self.draw(gear, &Stance { main: Frame { anim: &self.anims[0], k, poses }, blend: None }, self.spawn.position, self.spawn.facing_left)
    }
}

/// Gestes des dialogues et des paroles de ce niveau qui ne sont pas déjà chargés.
fn gestures(content: &Path, npcs: &[Npc]) -> Vec<&'static str> {
    let files: HashSet<&str> = npcs.iter().filter(|n| n.look.kind == Kind::Human).flat_map(|n| &n.part.talks).map(|t| t.file.as_str()).filter(|f| !f.is_empty()).collect();
    let folder = dialogue::folder(content);
    let mut wanted: HashSet<String> = files.into_iter().filter_map(|f| dialogue::load(folder.as_deref()?, f)).flat_map(|d| d.gestures().map(str::to_string).collect::<Vec<_>>()).collect();
    wanted.insert("torso-talk-neutral".to_string());
    wanted.extend(npcs.iter().filter(|n| n.look.kind == Kind::Human).flat_map(|n| &n.part.lines).filter_map(|l| l.animation.clone()));
    wanted.into_iter().filter(|w| !ANIMATIONS.contains(&w.as_str())).map(intern).collect()
}

/// Un nom gardé jusqu'à la fin du programme, une seule fois.
fn intern(name: String) -> &'static str {
    static NAMES: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());
    let mut names = NAMES.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(known) = names.get(name.as_str()) {
        return known;
    }
    let kept: &'static str = name.leak();
    names.insert(kept);
    kept
}

/// Les humains du niveau : le joueur à part, les autres avec leur équipement.
pub fn humans(
    content: &Path,
    mut placed: Vec<Placed>,
    colors_xml: &str,
    textures: &mut Vec<Texture>,
    skipped: &mut impl FnMut(String),
) -> (Vec<Npc>, Option<Hero>) {
    let assets = match assets(content, Kind::Human, textures) {
        Ok(a) => a,
        Err(e) => {
            skipped(format!("personnages ({e})"));
            return (vec![], None);
        }
    };
    let found = placed.iter().position(|p| p.class == "Player").map(|i| placed.remove(i));
    let in_level = found.is_some();
    let player = found.or_else(|| {
        Some(Placed { class: "Player".to_string(), id: 0, position: (0.0, 0.0), facing_left: false, skinfile: None, state: "UP".to_string(), size: (3.5, 7.25), rotation: 0.0, items: vec![], respawn: false, mood: String::new(), tag: None, disabled: false, own: String::new(), pool: None })
    });
    // Les animaux ne chargent leurs images que s'ils sont là.
    let classes: HashSet<&str> = placed.iter().map(|p| p.class.as_str()).collect();
    let sheets = find(content, "Characters").into_iter().flat_map(|dir| classes.iter().filter_map(|c| character::load(&dir, c).ok()).collect::<Vec<_>>());
    let mut kinds: HashSet<Kind> = [Kind::Sentry, Kind::Dog, Kind::Bird].into();
    kinds.extend(sheets.filter_map(|s| Kind::read(&s.kind)).filter(|k| k.beast() || *k == Kind::Giant));
    let kits: Kits = kinds.into_iter().filter_map(|k| Some((k, Kit::load(content, k, textures)?))).collect();
    // Compagnons en réserve, pour ceux qu'invoquera le joueur.
    let reserve = SUMMONED.iter().enumerate().flat_map(|(k, (class, n))| (1..=*n as i32).map(move |i| (*class, -(k as i32 * 10 + i))));
    placed.extend(reserve.map(|(class, id)| Placed {
        class: class.to_string(), id, position: (0.0, 0.0), facing_left: false, skinfile: None, state: "UP".to_string(), size: if class.contains("sentry") { (4.0, 6.0) } else { (0.0, 0.0) }, rotation: 0.0, items: vec![], respawn: false, mood: String::new(), tag: None, disabled: false, own: String::new(), pool: None,
    }));
    let mut npcs = Vec::new();
    for mut spawn in placed {
        match look(content, &assets, &kits, &spawn, colors_xml) {
            Ok(look) => {
                // La première arme de chaque sorte et le premier bouclier.
                let (mut gear, mut far) = (Equipment::default(), None);
                for item in &look.items {
                    let mut one = Equipment::default();
                    // Un objet qui ne se porte pas (cor, clé...) est ignoré.
                    match one.equip(content, item, textures) {
                        Ok(Slot::Shield) if gear.shield.is_none() => (gear.shield, gear.shield_side, gear.guard) = (one.shield, one.shield_side, one.guard),
                        Ok(Slot::Weapon) if gear.weapon.is_none() => {
                            (gear.weapon, gear.style, gear.arms, gear.missile) = (one.weapon, one.style, one.arms, one.missile);
                        }
                        Ok(Slot::Ranged) if far.is_none() => far = Some(one),
                        _ => {}
                    }
                }
                if gear.weapon.is_none() && far.is_some() {
                    // Rien d'autre qu'un arc : il le garde en main.
                    let (shield, side, guard) = (gear.shield, gear.shield_side, gear.guard);
                    gear = far.take().unwrap_or_default();
                    if gear.shield.is_none() {
                        (gear.shield, gear.shield_side, gear.guard) = (shield, side, guard);
                    }
                }
                if let Some(far) = &mut far {
                    // Un javelot laisse une main au bouclier, pas un arc.
                    if far.shield.is_none() {
                        (far.shield, far.shield_side, far.guard) = (gear.shield, gear.shield_side, gear.guard);
                    }
                }
                let (mut traits, part) = (look.traits.clone(), look.part.clone());
                let (pool, summoned) = (spawn.pool.clone(), spawn.id < 0 && spawn.class.starts_with("spawned/"));
                let dormant = summoned || pool.is_some();
                if spawn.size.1 == 0.0 {
                    // CharacterClassProperties : taille de chaque sorte, à l'échelle de la fiche.
                    let (w, h) = match look.kind {
                        Kind::Dog | Kind::Sentry => (4.0, 4.0),
                        Kind::Ungulate => (6.0, 4.0),
                        Kind::Bird => (2.25, 2.25),
                        Kind::Vermin => (1.95, 1.95),
                        Kind::Human => (3.5, 7.25),
                        Kind::Giant => (4.5, 11.25),
                        Kind::Fish => (5.0, 5.0),
                        Kind::Hippocamp => (4.0, 6.0),
                    };
                    spawn.size = (w * look.scale, h * look.scale);
                }
                if look.kind == Kind::Sentry {
                    // Son arc fait partie d'elle : elle ne le lâche pas. Et elle ne s'enfuit pas en feu.
                    gear.classfile.clear();
                    (traits.keeps_weapon, traits.fearless, traits.no_head_bonus) = (true, true, true);
                }
                if look.kind.beast() {
                    // BaseHands : ses crocs, qu'il ne lâche pas. CFunc.DamageHit : la tête d'un chien ne compte pas double.
                    let bite = look.items.first().and_then(|hands| objects::load_class(content, &hands.replace('\\', "/")));
                    gear = Equipment { arms: bite.map(|class| Weapon::read(&class)).unwrap_or_default(), ..Equipment::default() };
                    far = None;
                    (traits.keeps_weapon, traits.no_head_bonus) = (true, true);
                }
                if summoned {
                    // Compagnon du joueur : il se bat de lui-même.
                    traits.team = 1;
                    (traits.wild.hunts, traits.wild.timid) = (true, false);
                }
                let mut spares = Vec::new();
                if spawn.class.ends_with("\\artemis") {
                    for bow in ["Weapons\\rare-bow-exploding", "Weapons\\rare-bow-hydra"] {
                        let mut one = Equipment::default();
                        spares.extend(one.equip(content, bow, textures).is_ok().then_some(one));
                    }
                }
                if spawn.class.ends_with("zeus\\zeus") {
                    // AI_NeededPotion et AI_IsTriggered : le scénario lui met l'épée ou la foudre en main.
                    for arm in ["WeaponsEnemies\\Zeus-sword", "WeaponsEnemies\\Zeus-bolt"] {
                        let mut one = Equipment::default();
                        spares.extend(one.equip(content, arm, textures).is_ok().then_some(one));
                    }
                    far = None;
                    gear = spares.first().cloned().unwrap_or(gear);
                    traits.keeps_weapon = true;
                }
                // DieDropItems : le scénario décide de ce que lâchent ceux-là.
                traits.keeps_weapon |= spawn.class.ends_with("guard-flying-end");
                let stomp = look.items.iter().find_map(|i| Stomp::load(content, i));
                npcs.push(Npc { stomp, spares, spawn, look, gear, far, traits, part, said: HashMap::new(), health: None, dormant, pool });
            }
            Err(why) => skipped(why),
        }
    }
    let hero = player.and_then(|spawn| {
        let (names, anims) = animations(content, Kind::Human, &[ANIMATIONS, &gestures(content, &npcs)].concat());
        // Les neuf premières sont indispensables.
        let anims = (names.iter().take(9).eq(ANIMATIONS.iter().take(9))).then_some(anims);
        match (anims, look(content, &assets, &Kits::new(), &spawn, colors_xml)) {
            (Some(anims), Ok(look)) => Some(Hero { spawn, placed: in_level, anims, names, assets, look, kits }),
            _ => {
                skipped("joueur (fiche ou animations)".to_string());
                None
            }
        }
    });
    (npcs, hero)
}

/// Forme de collision : contour fermé en pixels et sa couleur.
pub struct Outline {
    pub points: Vec<(f32, f32)>,
    pub color: [f32; 4],
}

impl Outline {
    /// Points locaux (en unités du monde) tournés puis placés en `position` (pixels).
    pub fn new(local: impl IntoIterator<Item = (f32, f32)>, position: (f32, f32), rotation: f32, color: [f32; 4]) -> Self {
        let (s, c) = rotation.sin_cos();
        let points = local
            .into_iter()
            .map(|(x, y)| (position.0 + (x * c - y * s) * UNIT, position.1 + (x * s + y * c) * UNIT))
            .collect();
        Outline { points, color }
    }

    pub fn rectangle(w: f32, h: f32) -> [(f32, f32); 4] {
        [(-w / 2.0, -h / 2.0), (w / 2.0, -h / 2.0), (w / 2.0, h / 2.0), (-w / 2.0, h / 2.0)]
    }

    pub fn ellipse(rx: f32, ry: f32) -> impl Iterator<Item = (f32, f32)> {
        (0..32).map(move |i| {
            let (s, c) = (i as f32 * std::f32::consts::TAU / 32.0).sin_cos();
            (rx * c, ry * s)
        })
    }

    /// Un trait d'épaisseur `width` pixels par côté, avec la texture blanche `image`.
    pub fn outline(&self, image: usize, width: f32) -> impl Iterator<Item = Fixed> + '_ {
        let n = self.points.len();
        (0..n).filter_map(move |i| {
            let (a, b) = (self.points[i], self.points[(i + 1) % n]);
            let length = (b.0 - a.0).hypot(b.1 - a.1);
            if length == 0.0 {
                return None;
            }
            let (nx, ny) = ((a.1 - b.1) / length * width / 2.0, (b.0 - a.0) / length * width / 2.0);
            let corner = |p: (f32, f32), side: f32| ((p.0 + nx * side, p.1 + ny * side), (0.5, 0.5));
            Some(Fixed {
                image,
                corners: [corner(a, -1.0), corner(b, -1.0), corner(a, 1.0), corner(b, 1.0)],
                color: self.color,
                mode: Mode::Plain,
                under: false,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rectangle_place_en_pixels() {
        let shape = Outline::new(Outline::rectangle(2.0, 4.0), (100.0, 0.0), 0.0, [1.0; 4]);
        assert_eq!(shape.points[0], (100.0 - UNIT, -2.0 * UNIT));
        assert_eq!(shape.outline(0, 2.0).count(), 4);
    }
}
