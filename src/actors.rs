//! Personnages immobiles d'un niveau et formes de collision, en coordonnées du monde.
use crate::anim::{self, Animation, Pose};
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
    /// Largeur et hauteur du corps, en unités du monde.
    pub size: (f32, f32),
}

/// Couleur verte d'origine des textures : la remplacer par elle-même ne change rien.
const ART_GREEN: [f32; 3] = [64.0 / 255.0, 87.0 / 255.0, 53.0 / 255.0];

struct Human {
    atlas_size: (f32, f32),
    stand: Animation,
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
    Ok(Human { atlas_size, stand: animation("base-stand.xnb")?, straight: animation("straight.xnb")?, dict, image })
}

/// Apparence d'un personnage.
struct Look {
    replacements: skin::Skin,
    color: [f32; 4],
    scale: f32,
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
    Ok(Look { replacements, color: [r, g, b, 1.0], scale: sheet.scale })
}

/// Dessine une pose, sans arme ni bouclier.
fn draw(assets: &Human, look: &Look, animation: &Animation, k: usize, poses: &[Pose], position: (f32, f32), facing_left: bool) -> Vec<Fixed> {
    let (atlas_w, atlas_h) = assets.atlas_size;
    let mirror = if facing_left { -1.0 } else { 1.0 };
    let mut out = Vec::new();
    for (bone, pose) in animation.keyframes[k].bones.iter().zip(poses) {
        let Some(texture) = usize::try_from(bone.texture).ok().and_then(|i| animation.textures.get(i)) else {
            continue;
        };
        let name = look.replacements.get(&texture.name).unwrap_or(&texture.name);
        if bone.hidden || matches!(name.as_str(), "skirt-top" | "skirt-bottom") || bone.name.contains("weapon") || bone.name.contains("shield") {
            continue;
        }
        let Some(entry) = assets.dict.entries.get(name) else { continue };
        let [rx, ry, w, h] = entry.rect.map(|v| v as f32);
        let (s, c) = pose.rotation.sin_cos();
        let corner = |cx: f32, cy: f32| {
            let (lx, ly) = (cx - entry.origin.0, cy - entry.origin.1);
            let x = (pose.x + lx * c - ly * s) * look.scale * mirror;
            let y = (pose.y + lx * s + ly * c) * look.scale;
            let u = if bone.flip_h { w - cx } else { cx };
            let v = if bone.flip_v { h - cy } else { cy };
            ((position.0 + x, position.1 + y), ((rx + u) / atlas_w, (ry + v) / atlas_h))
        };
        out.push(Fixed {
            image: assets.image,
            corners: [corner(0.0, 0.0), corner(w, 0.0), corner(0.0, h), corner(w, h)],
            color: look.color,
            mode: Mode::Object,
        });
    }
    out
}

const HERO_ANIMATIONS: [&str; 9] =
    ["base-stand", "walk", "run", "jump-up", "jump-down", "climb", "climb-idle", "crouch-idle", "crouch-walk"];

/// Le personnage « Player » du niveau, avec de quoi l'animer.
pub struct Hero {
    pub spawn: Placed,
    /// Faux si le niveau n'enregistre pas de joueur : il n'apparaît qu'en y entrant.
    pub placed: bool,
    /// Dans l'ordre de HERO_ANIMATIONS.
    pub anims: Vec<Animation>,
    assets: Human,
    look: Look,
}

impl Hero {
    pub fn draw(&self, animation: &Animation, k: usize, poses: &[Pose], position: (f32, f32), facing_left: bool) -> Vec<Fixed> {
        draw(&self.assets, &self.look, animation, k, poses, position, facing_left)
    }

    /// Debout à sa position enregistrée.
    pub fn standing(&self) -> Vec<Fixed> {
        let (k, poses) = self.anims[0].pose(0.0);
        self.draw(&self.anims[0], k, &poses, self.spawn.position, self.spawn.facing_left)
    }
}

/// Les humains du niveau : le joueur à part, les autres debout.
pub fn humans(
    content: &Path,
    mut placed: Vec<Placed>,
    colors_xml: &str,
    textures: &mut Vec<Texture>,
    skipped: &mut impl FnMut(String),
) -> (Vec<Fixed>, Option<Hero>) {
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
        Some(Placed { class: "Player".to_string(), id: 0, position: (0.0, 0.0), facing_left: false, skinfile: None, size: (3.5, 7.25) })
    });
    let (k, poses) = assets.stand.pose(0.0);
    let mut others = Vec::new();
    for actor in &placed {
        match look(content, &assets, actor, colors_xml) {
            Ok(look) => others.extend(draw(&assets, &look, &assets.stand, k, &poses, actor.position, actor.facing_left)),
            Err(why) => skipped(why),
        }
    }
    let hero = player.and_then(|spawn| {
        let anims = HERO_ANIMATIONS
            .iter()
            .map(|n| {
                let folder = ["Animation/Human", "Animations/Human", "Human"].iter().find_map(|f| find(content, f))?;
                let mut a = anim::read(&fs::read(find(&folder, &format!("{n}.xnb"))?).ok()?).ok()?;
                a.offset_hips(anim::HUMAN_HIP_OFFSET);
                Some(a)
            })
            .collect::<Option<Vec<_>>>();
        match (anims, look(content, &assets, &spawn, colors_xml)) {
            (Some(anims), Ok(look)) => Some(Hero { spawn, placed: in_level, anims, assets, look }),
            _ => {
                skipped("joueur (fiche ou animations)".to_string());
                None
            }
        }
    });
    (others, hero)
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
