//! Personnages d'un niveau (apparence, équipement, pose) et formes de collision.
use crate::anim::{self, Animation};
use crate::combat::{Moves, Stance};
use crate::equipment::{Equipment, Gear, Slot};
use crate::scene::{self, Frame};
use crate::character::{self, find, player_color, Traits};
use crate::level::UNIT;
use crate::loot::Spill;
use crate::trade::{self, Line, Offer};
use crate::objects::{self, dotnet_random};
use crate::scene::Mode;
use crate::xnb::{self, Texture};
use crate::{skin, tdict};
use std::collections::HashMap;
use std::error::Error;
use std::fs;
use std::path::Path;

/// Quadrilatère déjà placé : coins (position, uv) dans l'ordre haut-gauche, haut-droit,
/// bas-gauche, bas-droit.
pub struct Fixed {
    pub image: usize,
    pub corners: [((f32, f32), (f32, f32)); 4],
    pub color: [f32; 4],
    pub mode: Mode,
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
    /// StartingObjects : ce que le niveau lui donne.
    pub items: Vec<String>,
    /// Respawn : mort, il revient.
    pub respawn: bool,
}

/// Couleur verte d'origine des textures : la remplacer par elle-même ne change rien.
const ART_GREEN: [f32; 3] = [64.0 / 255.0, 87.0 / 255.0, 53.0 / 255.0];

pub struct Human {
    atlas_size: (f32, f32),
    straight: Animation,
    dict: tdict::TextureDictionary,
    image: usize,
}

fn human_assets(content: &Path, textures: &mut Vec<Texture>) -> Result<Human, Box<dyn Error>> {
    let folder = ["Animation/Human", "Animations/Human", "Human"]
        .iter()
        .find_map(|f| find(content, f))
        .ok_or("animations humaines introuvables dans Content")?;
    let animation = |name: &str| -> Result<Animation, Box<dyn Error>> {
        let path = find(&folder, name).ok_or_else(|| format!("introuvable : {name}"))?;
        let mut a = anim::read(&fs::read(path)?)?;
        a.offset_hips(anim::HUMAN_HIP_OFFSET);
        Ok(a)
    };
    let path = find(content, "tdict_packed_human_dict.xnb").ok_or("tdict_packed_human_dict.xnb introuvable")?;
    let dict = tdict::read(&fs::read(path)?)?;
    let atlas = find(content, &format!("{}.xnb", dict.atlas)).ok_or("atlas des personnages introuvable")?;
    let image = textures.len();
    let atlas = xnb::read_texture(&fs::read(atlas)?)?;
    let atlas_size = (atlas.width as f32, atlas.height as f32);
    textures.push(atlas);
    Ok(Human { atlas_size, straight: animation("straight.xnb")?, dict, image })
}

/// Apparence d'un personnage.
pub struct Look {
    replacements: skin::Skin,
    color: [f32; 4],
    scale: f32,
    /// Boutique : nom et marchandises ; vide pour les autres.
    pub name: String,
    pub sells: Vec<Offer>,
    /// Armurier ou maître d'armes : ce qu'il fait progresser, et le niveau le plus haut qu'il vend.
    pub teaches: Option<(Line, u32)>,
    /// ResetOnReEnter.
    resets: bool,
    habit: Option<String>,
    items: Vec<String>,
    traits: Traits,
}

fn look(content: &Path, assets: &Human, actor: &Placed, colors_xml: &str) -> Result<Look, String> {
    let characters = find(content, "Characters");
    let sheet = match characters.as_deref().map(|dir| character::load(dir, &actor.class)) {
        Some(Ok(sheet)) if sheet.kind == "HUMAN" => sheet,
        Some(Ok(sheet)) => return Err(format!("personnage de type {}", sheet.kind)),
        _ => return Err(format!("fiche de personnage {}", actor.class)),
    };
    // Le jeu tire l'apparence au hasard ; ici elle dépend de l'identifiant, donc stable.
    let file = actor.skinfile.clone().or_else(|| {
        (!sheet.skins.is_empty()).then(|| sheet.skins[dotnet_random(actor.id, sheet.skins.len())].clone())
    });
    let replacements = file
        .and_then(|f| find(content, &format!("Skins/Human/{f}.xml")))
        .and_then(|p| fs::read_to_string(p).ok())
        .map(|xml| skin::human(&skin::parse(&xml), &assets.straight, &assets.dict))
        .unwrap_or_default();
    let [r, g, b] = player_color(colors_xml, &sheet.color).map_or(ART_GREEN, |c| c.map(|v| f32::from(v) / 255.0));
    // Ce que donne le niveau passe d'abord ; les tirages aussi dépendent de l'identifiant.
    let drawn = sheet.choices.iter().enumerate().map(|(i, list)| list[dotnet_random(actor.id.wrapping_add(i as i32 + 1), list.len())].clone());
    let items = actor.items.iter().cloned().chain(sheet.items).chain(drawn).filter(|n| !n.is_empty()).collect();
    Ok(Look { replacements, color: [r, g, b, 1.0], scale: sheet.scale, name: sheet.name, sells: sheet.sells, teaches: sheet.teaches, resets: sheet.resets, habit: sheet.habit, items, traits: sheet.traits })
}

/// Habillage de chaque pièce d'armure (ArmorSkin), par classe.
pub fn armor_skins(content: &Path, assets: &Human) -> HashMap<String, skin::Skin> {
    let skin = |name: &str| {
        let file = objects::load_class(content, name)?.text("ArmorSkin")?.to_string();
        let xml = fs::read_to_string(find(content, &format!("Skins/Armor/{file}.xml"))?).ok()?;
        Some(skin::human(&skin::parse(&xml), &assets.straight, &assets.dict))
    };
    trade::classes(content, "Armor").into_iter().filter_map(|name| Some((name.clone(), skin(&name)?))).collect()
}

/// Dessine une pose (et le haut du corps superposé) avec l'équipement, comme DrawBone.
pub fn draw(assets: &Human, look: &Look, gear: &Equipment, stance: &Stance, position: (f32, f32), facing_left: bool, alpha: f32) -> Vec<Fixed> {
    let (atlas_w, atlas_h) = assets.atlas_size;
    let mirror = if facing_left { -1.0 } else { 1.0 };
    let mut out = Vec::new();
    for (texture, bone, pose) in scene::compose(&stance.main, stance.blend.as_ref()) {
        let name = gear.skin.get(texture).or_else(|| look.replacements.get(texture)).map_or(texture, String::as_str);
        if matches!(name, "skirt-top" | "skirt-bottom") {
            continue;
        }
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
                (assets.image, e.rect.map(|v| v as f32), e.origin, (atlas_w, atlas_h), look.scale)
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
    Fixed { image: gear.image, corners: [corner(0.0, 0.0), corner(1.0, 0.0), corner(0.0, 1.0), corner(1.0, 1.0)], color, mode: Mode::Object }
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
            size: (w * scale / UNIT, h * scale / UNIT),
            scale,
            mirrored: facing_left,
        })
    };
    scene::compose(&stance.main, stance.blend.as_ref()).into_iter().filter_map(place).collect()
}

/// Animations du joueur et des personnages ; celles qui manquent sont ignorées.
const ANIMATIONS: [&str; 70] = [
    "base-stand", "walk", "run", "jump-up", "jump-down", "climb", "climb-idle", "crouch-idle", "crouch-walk",
    "idle", "idle-spear", "walk-spear", "torso-shield-block", "torso-shield-bash", "torso-meleethrust-charge",
    "torso-meleethrust-release", "torso-meleethrust-release-spear", "torso-meleethrust-charge-spear", "sprint",
    "onchair_idle", "sitting_idle", "prone-back-idle",
    "torso-throw-charge", "torso-throw-release", "torso-throw-charge-bow", "torso-throw-release-bow",
    "torso-throw-charge-spear", "torso-throw-release-spear", "torso-throw-charge-javelin", "torso-throw-release-javelin",
    "torso-throw-charge-knife", "torso-throw-release-knife", "torso-throw-charge-sling", "torso-throw-release-sling",
    "idle-bow", "walk-bow", "run-bow", "sprint-bow", "crouch-idle-bow", "crouch-walk-bow", "jump-up-bow", "jump-down-bow",
    "idle-sling", "walk-sling",
    "walkback", "runback", "runback-bow", "runback-hands", "jumpback-up", "jumpback-down", "walkback-combat",
    "merchant-idle-apothecary", "merchant-idle-hammer", "merchant-idle-weaponpose", "merchant-idle-weaponsharpen",
    "torso-blockstun", "torso-item-drink", "torso-item-repair", "torso-onfire", "place-trap", "death-quick01", "death-quick02",
    "torso-meleeup-charge", "torso-meleeup-release", "torso-meleeup-charge-hands", "torso-meleeup-release-hands",
    "torso-meleedown-charge", "torso-meleedown-release", "torso-meleedown-charge-hands", "torso-meleedown-release-hands",
];

/// Un personnage non joueur, avec son apparence et ce qu'il porte.
pub struct Npc {
    pub spawn: Placed,
    pub look: Look,
    pub gear: Equipment,
    /// Arme de jet, sortie quand le joueur est loin.
    pub far: Option<Equipment>,
    pub traits: Traits,
    /// Santé gardée d'une visite précédente.
    pub health: Option<f32>,
}

impl Npc {
    /// Le niveau ne retient rien de lui. `staying` : on ne l'a pas quitté.
    pub fn returns(&self, staying: bool) -> bool {
        self.spawn.respawn || (self.look.resets && !staying)
    }

    /// Ce qu'il peut lâcher en mourant, arme en main comprise.
    pub fn spill(&self) -> Spill {
        let arms = [Some(&self.gear), self.far.as_ref()].into_iter().flatten().map(|g| g.classfile.clone()).filter(|c| !c.is_empty());
        Spill { at: (0.0, 0.0), table: self.traits.loot.clone(), rate: self.traits.loot_rate, contents: vec![], always: arms.collect() }
    }

    pub fn color(&self) -> [f32; 4] {
        self.look.color
    }

    /// Animation de repos selon la posture, dans l'ordre de préférence.
    pub fn rest(&self) -> [String; 4] {
        let pose = match self.spawn.state.as_str() {
            "ONCHAIR" => "onchair_idle".to_string(),
            "SITTING" => "sitting_idle".to_string(),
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

/// Les humains du niveau : le joueur à part, les autres avec leur équipement.
pub fn humans(
    content: &Path,
    mut placed: Vec<Placed>,
    colors_xml: &str,
    textures: &mut Vec<Texture>,
    skipped: &mut impl FnMut(String),
) -> (Vec<Npc>, Option<Hero>) {
    let assets = match human_assets(content, textures) {
        Ok(a) => a,
        Err(e) => {
            skipped(format!("personnages ({e})"));
            return (vec![], None);
        }
    };
    let found = placed.iter().position(|p| p.class == "Player").map(|i| placed.remove(i));
    let in_level = found.is_some();
    let player = found.or_else(|| {
        Some(Placed { class: "Player".to_string(), id: 0, position: (0.0, 0.0), facing_left: false, skinfile: None, state: "UP".to_string(), size: (3.5, 7.25), items: vec![], respawn: false })
    });
    let mut npcs = Vec::new();
    for spawn in placed {
        match look(content, &assets, &spawn, colors_xml) {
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
                let traits = look.traits.clone();
                npcs.push(Npc { spawn, look, gear, far, traits, health: None });
            }
            Err(why) => skipped(why),
        }
    }
    let hero = player.and_then(|spawn| {
        let folder = ["Animation/Human", "Animations/Human", "Human"].iter().find_map(|f| find(content, f));
        let load = |n: &str| {
            let mut a = anim::read(&fs::read(find(folder.as_deref()?, &format!("{n}.xnb"))?).ok()?).ok()?;
            a.offset_hips(anim::HUMAN_HIP_OFFSET);
            Some(a)
        };
        let (names, anims): (Vec<&str>, Vec<Animation>) = ANIMATIONS.iter().filter_map(|&n| Some((n, load(n)?))).unzip();
        // Les neuf premières sont indispensables.
        let anims = (names.iter().take(9).eq(ANIMATIONS.iter().take(9))).then_some(anims);
        match (anims, look(content, &assets, &spawn, colors_xml)) {
            (Some(anims), Ok(look)) => Some(Hero { spawn, placed: in_level, anims, names, assets, look }),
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
