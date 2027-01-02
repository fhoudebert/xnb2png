//! Transforme une pose en triangles texturés, sans dépendre de l'API graphique.
use crate::anim::{Animation, Bone, Pose};
use crate::skin::Skin;
use crate::{tdict, xnb};
use std::collections::HashMap;
use std::error::Error;
use std::fs;
use std::path::Path;

/// Où trouver une pièce : image, rectangle dans cette image et point de rotation.
pub struct Sprite {
    pub image: usize,
    pub rect: [f32; 4],
    pub origin: (f32, f32),
}

pub struct Assets {
    /// images[0] est l'atlas ; les suivantes sont les textures hors dictionnaire.
    pub images: Vec<xnb::Texture>,
    pub sprites: HashMap<String, Sprite>,
}

impl Assets {
    /// `extra` : entrées du dictionnaire à charger en plus (pièces d'équipement).
    pub fn load(
        anims: &[&Animation],
        extra: &[String],
        dictionary: &Path,
        textures_dir: &Path,
    ) -> Result<Self, Box<dyn Error>> {
        let dict = tdict::read(&fs::read(dictionary)?)?;
        let atlas_path = dictionary.with_file_name(format!("{}.xnb", dict.atlas));
        let atlas = fs::read(&atlas_path).map_err(|e| format!("atlas illisible : {} ({e})", atlas_path.display()))?;
        let mut images = vec![xnb::read_texture(&atlas)?];
        let mut sprites = HashMap::new();
        for r in anims.iter().flat_map(|a| &a.textures) {
            if sprites.contains_key(&r.name) {
                continue;
            }
            let sprite = if r.in_dictionary {
                let b = dict.entries.get(&r.name).ok_or_else(|| format!("absente du dictionnaire : {}", r.name))?;
                Sprite { image: 0, rect: b.rect.map(|v| v as f32), origin: b.origin }
            } else {
                let Ok(data) = fs::read(textures_dir.join(format!("{}.xnb", r.name))) else {
                    eprintln!("texture absente : {}", r.name);
                    continue;
                };
                let tex = xnb::read_texture(&data)?;
                let rect = [0.0, 0.0, tex.width as f32, tex.height as f32];
                let origin = ((tex.width / 2) as f32, (tex.height / 2) as f32);
                images.push(tex);
                Sprite { image: images.len() - 1, rect, origin }
            };
            sprites.insert(r.name.clone(), sprite);
        }
        for name in extra {
            if let Some(b) = dict.entries.get(name) {
                let sprite = Sprite { image: 0, rect: b.rect.map(|v| v as f32), origin: b.origin };
                sprites.insert(name.clone(), sprite);
            }
        }
        Ok(Assets { images, sprites })
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub position: [f32; 2],
    pub uv: [f32; 2],
    /// Couleur multipliée à la texture, comme le paramètre de SpriteBatch.
    pub color: [f32; 4],
    /// Valeur de Mode : quel shader du jeu reproduire.
    pub mode: u32,
}

#[derive(Clone, Copy)]
pub enum Mode {
    /// CharacterShader : la couleur du personnage remplace le vert.
    Character = 0,
    /// GameObjectShader : la couleur du sommet remplace le vert, le gris suit le niveau.
    Object = 1,
    /// SpriteBatch sans shader : texture multipliée par la couleur.
    Plain = 2,
    /// Halo : color.rgb est sa couleur, color.a l'exposant appliqué à la texture.
    Light = 3,
    /// HudShader : les gris prennent la couleur du niveau, éclaircie trois fois.
    Hud = 4,
}

pub struct View {
    /// Taille de la cible en pixels.
    pub size: (f32, f32),
    pub zoom: f32,
    /// Personnage tourné vers la gauche : miroir autour de sa racine.
    pub facing_left: bool,
}

/// Une animation évaluée : image clé et pose de chaque os dans le repère du personnage.
pub struct Frame<'a> {
    pub anim: &'a Animation,
    pub k: usize,
    pub poses: Vec<Pose>,
}

/// Un os à dessiner : nom de sa texture, os (pour les drapeaux) et pose.
pub type Item<'a> = (&'a str, &'a Bone, Pose);

/// Os remplacés par la seconde animation (BlendType.TORSO dans AddAnimation).
fn is_blend(name: &str) -> bool {
    ["bicep", "forearm", "hand", "head", "neck", "shield", "torso", "spear", "weapon"]
        .iter()
        .any(|part| name.contains(part))
}

fn item<'a>(frame: &Frame<'a>, i: usize) -> Option<Item<'a>> {
    let anim = frame.anim;
    let bone = &anim.keyframes[frame.k].bones[i];
    let texture = anim.textures.get(usize::try_from(bone.texture).ok()?)?;
    Some((texture.name.as_str(), bone, frame.poses[i]))
}

/// Ordre de dessin d'AnimationPlayer.Draw (les os en plus HasExtraBlendBones sont ignorés).
pub fn compose<'a>(main: &Frame<'a>, blend: Option<&Frame<'a>>) -> Vec<Item<'a>> {
    let bones = &main.anim.keyframes[main.k].bones;
    let over = blend.map(|b| (b, &b.anim.keyframes[b.k].bones));
    let mut items = Vec::new();
    // Les ailes tiennent au torse : quand un geste le remplace, elles le suivent.
    let torso = |f: &Frame| f.anim.keyframes[f.k].bones.iter().position(|b| b.name == "torso").map(|i| f.poses[i]);
    let moved = blend.and_then(|b| Some((torso(main)?, torso(b)?)));
    let follow = |pose: Pose| moved.map_or(pose, |(from, to)| {
        let turn = to.rotation - from.rotation;
        let ((s, c), (x, y)) = (turn.sin_cos(), (pose.x - from.x, pose.y - from.y));
        Pose { x: to.x + x * c - y * s, y: to.y + x * s + y * c, rotation: pose.rotation + turn }
    });
    for (i, bone) in bones.iter().enumerate() {
        if bone.hidden {
            continue;
        }
        let replacement = over
            .filter(|_| is_blend(&bone.name))
            .and_then(|(b, list)| list.iter().position(|o| o.name == bone.name).map(|j| (b, j)));
        match replacement {
            Some((b, j)) => items.extend(item(b, j)),
            None if bone.name.starts_with("wing") => items.extend(item(main, i).map(|(name, bone, pose)| (name, bone, follow(pose)))),
            None => items.extend(item(main, i)),
        }
    }
    if let Some((b, list)) = over {
        items.extend((bones.len()..list.len()).filter_map(|j| item(b, j)));
    }
    items
}

/// Six sommets par os, dans l'ordre de dessin, avec l'indice de l'image.
pub fn build(items: &[Item], assets: &Assets, skin: &Skin, view: &View) -> Vec<(usize, [Vertex; 6])> {
    let mut quads = Vec::new();
    for &(name, bone, Pose { x, y, rotation }) in items {
        let name = skin.get(name).map_or(name, String::as_str);
        // Jupes non remplacées (factices) : ignorées, comme dans DrawBone.
        if name == "skirt-top" || name == "skirt-bottom" {
            continue;
        }
        let Some(sprite) = assets.sprites.get(name) else { continue };
        let image = &assets.images[sprite.image];
        let [rx, ry, w, h] = sprite.rect;
        let (s, c) = rotation.sin_cos();
        let corner = |cx: f32, cy: f32| {
            let (lx, ly) = (cx - sprite.origin.0, cy - sprite.origin.1);
            let mut px = x + lx * c - ly * s;
            let py = y + lx * s + ly * c;
            if view.facing_left {
                px = -px;
            }
            let tx = if bone.flip_h { w - cx } else { cx };
            let ty = if bone.flip_v { h - cy } else { cy };
            Vertex {
                // Coordonnées normalisées : origine au centre, y vers le haut.
                position: [px * view.zoom * 2.0 / view.size.0, -py * view.zoom * 2.0 / view.size.1],
                uv: [(rx + tx) / image.width as f32, (ry + ty) / image.height as f32],
                color: [1.0; 4],
                mode: Mode::Character as u32,
            }
        };
        let (a, b, d, e) = (corner(0.0, 0.0), corner(w, 0.0), corner(0.0, h), corner(w, h));
        quads.push((sprite.image, [a, b, d, d, b, e]));
    }
    quads
}
