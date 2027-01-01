//! Personnages immobiles d'un niveau et formes de collision, en coordonnées du monde.
use crate::anim::{self, Animation};
use crate::player::Player;
use crate::equipment::Equipment;
use crate::scene::{self, Frame};
use crate::character::{self, find, player_color};
use crate::level::UNIT;
use crate::objects::dotnet_random;
use crate::scene::Mode;
use crate::xnb::{self, Texture};
use crate::{skin, tdict};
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
}

/// Couleur verte d'origine des textures : la remplacer par elle-même ne change rien.
const ART_GREEN: [f32; 3] = [64.0 / 255.0, 87.0 / 255.0, 53.0 / 255.0];

struct Human {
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
struct Look {
    replacements: skin::Skin,
    color: [f32; 4],
    scale: f32,
    items: Vec<String>,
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
    Ok(Look { replacements, color: [r, g, b, 1.0], scale: sheet.scale, items: sheet.items })
}

/// Dessine une pose (et le haut du corps superposé) avec l'équipement, comme DrawBone.
fn draw(assets: &Human, look: &Look, gear: &Equipment, main: &Frame, blend: Option<&Frame>, position: (f32, f32), facing_left: bool) -> Vec<Fixed> {
    let (atlas_w, atlas_h) = assets.atlas_size;
    let mirror = if facing_left { -1.0 } else { 1.0 };
    let mut out = Vec::new();
    for (texture, bone, pose) in scene::compose(main, blend) {
        let name = look.replacements.get(texture).map_or(texture, String::as_str);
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
            color: look.color,
            mode: Mode::Object,
        });
    }
    out
}

/// Animations du joueur et des personnages ; celles qui manquent sont ignorées.
const ANIMATIONS: [&str; 22] = [
    "base-stand", "walk", "run", "jump-up", "jump-down", "climb", "climb-idle", "crouch-idle", "crouch-walk",
    "idle", "idle-spear", "walk-spear", "torso-shield-block", "torso-shield-bash", "torso-meleethrust-charge",
    "torso-meleethrust-release", "torso-meleethrust-release-spear", "torso-meleethrust-charge-spear", "sprint",
    "onchair_idle", "sitting_idle", "prone-back-idle",
];

/// Un personnage non joueur, avec son apparence et ce qu'il porte.
pub struct Npc {
    pub spawn: Placed,
    look: Look,
    gear: Equipment,
}

impl Npc {
    /// Animation de repos selon la posture, dans l'ordre de préférence.
    fn rest(&self) -> [String; 3] {
        let pose = match self.spawn.state.as_str() {
            "ONCHAIR" => "onchair_idle".to_string(),
            "SITTING" => "sitting_idle".to_string(),
            "DEAD" | "GROUND" => "prone-back-idle".to_string(),
            _ if !self.gear.style.is_empty() => format!("idle-{}", self.gear.style),
            _ => "idle".to_string(),
        };
        [pose, "idle".to_string(), "base-stand".to_string()]
    }
}

/// Les animations en cours des personnages d'un niveau.
pub struct Crowd<'a> {
    hero: &'a Hero,
    players: Vec<Player<'a>>,
}

impl<'a> Crowd<'a> {
    pub fn new(hero: &'a Hero, npcs: &[Npc]) -> Self {
        let players = npcs
            .iter()
            .enumerate()
            .map(|(i, npc)| {
                let start = npc.rest().iter().find_map(|n| hero.animation(n)).unwrap_or(0);
                let mut player = Player::new(&hero.anims, start);
                // Décalage : tous ne respirent pas en même temps.
                let duration = hero.anims[start].duration();
                if duration > 0.0 {
                    player.update((i as f32 * 0.37) % duration);
                }
                player
            })
            .collect();
        Crowd { hero, players }
    }

    /// Avance de dt secondes et dessine tout le monde. `npcs` : la liste donnée à `new`.
    pub fn draw(&mut self, dt: f32, npcs: &[Npc]) -> Vec<Fixed> {
        let mut out = Vec::new();
        for (player, npc) in self.players.iter_mut().zip(npcs) {
            let (anim, k, local) = player.update(dt);
            let frame = Frame { anim, k, poses: anim.world(k, &local) };
            out.extend(draw(&self.hero.assets, &npc.look, &npc.gear, &frame, None, npc.spawn.position, npc.spawn.facing_left));
        }
        out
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

    pub fn draw(&self, gear: &Equipment, main: &Frame, blend: Option<&Frame>, position: (f32, f32), facing_left: bool) -> Vec<Fixed> {
        draw(&self.assets, &self.look, gear, main, blend, position, facing_left)
    }

    /// Debout à sa position enregistrée.
    pub fn standing(&self, gear: &Equipment) -> Vec<Fixed> {
        let (k, poses) = self.anims[0].pose(0.0);
        self.draw(gear, &Frame { anim: &self.anims[0], k, poses }, None, self.spawn.position, self.spawn.facing_left)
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
        Some(Placed { class: "Player".to_string(), id: 0, position: (0.0, 0.0), facing_left: false, skinfile: None, state: "UP".to_string(), size: (3.5, 7.25) })
    });
    let mut npcs = Vec::new();
    for spawn in placed {
        match look(content, &assets, &spawn, colors_xml) {
            Ok(look) => {
                // La première arme et le premier bouclier de la fiche.
                let mut gear = Equipment::default();
                for item in &look.items {
                    let taken = gear.weapon.is_some() && gear.shield.is_some();
                    let mut one = Equipment::default();
                    match (!taken).then(|| one.equip(content, item, textures)) {
                        Some(Ok(_)) => {
                            if gear.weapon.is_none() {
                                gear.style = one.style;
                                gear.weapon = one.weapon;
                            }
                            if gear.shield.is_none() {
                                gear.shield = one.shield;
                                gear.shield_side = one.shield_side;
                            }
                        }
                        _ => {}
                    }
                }
                npcs.push(Npc { spawn, look, gear });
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
