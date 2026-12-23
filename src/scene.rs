//! Transforme une pose en triangles texturés, sans dépendre de l'API graphique.
use crate::anim::{Animation, Pose};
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
        let mut images = vec![xnb::read_texture(&fs::read(atlas_path)?)?];
        let mut sprites = HashMap::new();
        for r in anims.iter().flat_map(|a| &a.textures) {
            if sprites.contains_key(&r.name) {
                continue;
            }
            let sprite = if r.in_dictionary {
                let b = dict.entries.get(&r.name).ok_or_else(|| format!("absente du dictionnaire : {}", r.name))?;
                Sprite { image: 0, rect: b.rect.map(|v| v as f32), origin: b.origin }
            } else {
                let data = fs::read(textures_dir.join(format!("{}.xnb", r.name)))?;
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
}

pub struct View {
    /// Taille de la cible en pixels.
    pub size: (f32, f32),
    pub zoom: f32,
    /// Personnage tourné vers la gauche : miroir autour de sa racine.
    pub facing_left: bool,
}

/// Six sommets par os visible, dans l'ordre de dessin, avec l'indice de l'image.
/// `k` et `poses` viennent de `Animation::pose` ou de `Player::update` puis `world`.
pub fn build(anim: &Animation, k: usize, poses: &[Pose], assets: &Assets, skin: &Skin, view: &View) -> Vec<(usize, [Vertex; 6])> {
    let mut quads = Vec::new();
    for (bone, &Pose { x, y, rotation }) in anim.keyframes[k].bones.iter().zip(poses) {
        let Some(name) = usize::try_from(bone.texture).ok().and_then(|i| anim.textures.get(i)).map(|r| &r.name) else {
            continue;
        };
        let name = skin.get(name).unwrap_or(name);
        // Jupes non remplacées (factices) : ignorées, comme dans DrawBone.
        if bone.hidden || name == "skirt-top" || name == "skirt-bottom" {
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
            }
        };
        let (a, b, d, e) = (corner(0.0, 0.0), corner(w, 0.0), corner(0.0, h), corner(w, h));
        quads.push((sprite.image, [a, b, d, d, b, e]));
    }
    quads
}
