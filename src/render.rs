//! Rendu logiciel d'une pose (sert de référence avant le moteur graphique).
use crate::anim::{Animation, Pose};
use crate::xnb::Texture;
use std::collections::HashMap;

/// Une pièce prête à dessiner : son image et son point de rotation.
pub struct Sprite {
    pub image: Texture,
    pub origin: (f32, f32),
}

pub const SIZE: usize = 320;
const ORIGIN: (f32, f32) = (160.0, 160.0);
const BACKGROUND: [f32; 3] = [189.0, 150.0, 110.0];

/// Échantillonnage bilinéaire en alpha prémultiplié, transparent hors texture.
fn sample(t: &Texture, x: f32, y: f32) -> [f32; 4] {
    let (x, y) = (x - 0.5, y - 0.5);
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let mut out = [0.0; 4];
    for (dx, dy, w) in [
        (0, 0, (1.0 - fx) * (1.0 - fy)),
        (1, 0, fx * (1.0 - fy)),
        (0, 1, (1.0 - fx) * fy),
        (1, 1, fx * fy),
    ] {
        let (px, py) = (x0 as i64 + dx, y0 as i64 + dy);
        if px >= 0 && py >= 0 && px < i64::from(t.width) && py < i64::from(t.height) {
            let i = (py as usize * t.width as usize + px as usize) * 4;
            for c in 0..4 {
                out[c] += f32::from(t.rgba[i + c]) * w;
            }
        }
    }
    out
}

/// Renvoie une image RGB de SIZE x SIZE pixels.
pub fn render(anim: &Animation, t: f32, sprites: &HashMap<String, Sprite>) -> Vec<u8> {
    let (k, poses) = anim.pose(t);
    let key = &anim.keyframes[k];
    let mut img: Vec<[f32; 3]> = vec![BACKGROUND; SIZE * SIZE];
    // L'ordre de la liste des os est l'ordre de dessin.
    for (bone, &Pose { x, y, rotation }) in key.bones.iter().zip(&poses) {
        let Some(sprite) = usize::try_from(bone.texture)
            .ok()
            .and_then(|i| anim.textures.get(i))
            .and_then(|r| sprites.get(&r.name))
        else {
            continue;
        };
        // Sans équipement, les jupes sont des pastilles factices que DrawBone ignore.
        let name = &anim.textures[bone.texture as usize].name;
        if name == "skirt-top" || name == "skirt-bottom" {
            continue;
        }
        if bone.hidden {
            continue;
        }
        let tex = &sprite.image;
        let (ox, oy) = sprite.origin;
        let (w, h) = (tex.width as f32, tex.height as f32);
        let (s, c) = rotation.sin_cos();
        // Distance maximale entre l'origine et un coin, miroirs compris.
        let radius = ox.abs().max((w - ox).abs()).hypot(oy.abs().max((h - oy).abs())) + 1.0;
        let (cx, cy) = (ORIGIN.0 + x, ORIGIN.1 + y);
        let range = |v: f32| (v - radius).max(0.0) as usize..(v + radius).clamp(0.0, SIZE as f32) as usize;
        for py in range(cy) {
            for px in range(cx) {
                let (dx, dy) = (px as f32 + 0.5 - cx, py as f32 + 0.5 - cy);
                let mut u = dx * c + dy * s + ox;
                let mut v = -dx * s + dy * c + oy;
                if bone.flip_h {
                    u = w - u;
                }
                if bone.flip_v {
                    v = h - v;
                }
                let src = sample(tex, u, v);
                let keep = 1.0 - src[3] / 255.0;
                let dst = &mut img[py * SIZE + px];
                for i in 0..3 {
                    dst[i] = src[i] + dst[i] * keep;
                }
            }
        }
    }
    img.iter().flatten().map(|&v| v.round().clamp(0.0, 255.0) as u8).collect()
}
