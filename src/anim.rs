//! Animations Demina (format relevé dans DeminaRuntime.dll).
use crate::xnb::{self, bad, Reader};
use std::io;

pub struct Animation {
    pub frame_rate: i32,
    /// -1 : l'animation ne boucle pas.
    pub loop_frame: i32,
    pub textures: Vec<TextureRef>,
    pub keyframes: Vec<Keyframe>,
}

pub struct TextureRef {
    pub name: String,
    /// Chemin du dictionnaire (ou de la texture), relatif à l'animation.
    pub source: String,
    pub in_dictionary: bool,
}

pub struct Keyframe {
    pub frame: i32,
    pub bones: Vec<Bone>,
    pub trigger: String,
    pub flip_v: bool,
    pub flip_h: bool,
}

pub struct Bone {
    pub name: String,
    pub hidden: bool,
    pub parent: i32,
    pub texture: i32,
    pub x: f32,
    pub y: f32,
    pub rotation: f32,
    pub flip_h: bool,
    pub flip_v: bool,
}

pub fn read(file: &[u8]) -> io::Result<Animation> {
    let (readers, body) = xnb::open(file)?;
    if !readers.first().is_some_and(|n| n.starts_with("Demina.AnimationReader")) {
        return Err(bad("pas une animation"));
    }
    let mut r = Reader { data: &body };
    r.varint()?; // identifiant de type de l'objet principal
    let _version = r.string()?;
    let frame_rate = r.i32()?;
    let loop_frame = r.i32()?;
    let mut textures = Vec::new();
    for _ in 0..r.i32()? {
        let in_dictionary = r.bool()?;
        let source = r.string()?;
        let mut name = r.string()?;
        // Comme DeminaRuntime : seuls les noms hors dictionnaire sont nettoyés.
        if !in_dictionary {
            name = name.replace("Default\\", "").replace(".png", "");
        }
        textures.push(TextureRef { name, source, in_dictionary });
    }
    r.varint()?; // type Keyframe[]
    let mut keyframes = Vec::new();
    for _ in 0..r.i32()? {
        r.varint()?; // type Keyframe
        let frame = r.i32()?;
        let mut bones = Vec::new();
        for _ in 0..r.i32()? {
            let name = r.string()?;
            if r.bool()? {
                r.bytes(16)?; // os physique : échelle et décalage, inutiles au dessin
            }
            let hidden = r.bool()?;
            let parent = r.i32()?;
            let texture = r.i32()?;
            let (x, y, rotation) = (r.f32()?, r.f32()?, r.f32()?);
            r.bytes(8)?; // échelle de l'os, non utilisée par DrawBone
            let (flip_h, flip_v) = (r.bool()?, r.bool()?);
            bones.push(Bone { name, hidden, parent, texture, x, y, rotation, flip_h, flip_v });
        }
        let trigger = r.string()?;
        let (flip_v, flip_h) = (r.bool()?, r.bool()?);
        keyframes.push(Keyframe { frame, bones, trigger, flip_v, flip_h });
    }
    if !r.data.is_empty() {
        return Err(bad(format!("{} octet(s) non lus", r.data.len())));
    }
    let n = keyframes.first().map_or(0, |k| k.bones.len());
    if n == 0 || frame_rate <= 0 || keyframes.iter().any(|k| k.bones.len() != n) {
        return Err(bad("animation vide ou incohérente"));
    }
    // L'interpolation associe les os par indice : leur ordre doit être stable.
    let same = |k: &Keyframe| k.bones.iter().zip(&keyframes[0].bones).all(|(a, b)| a.name == b.name);
    if !keyframes.iter().all(same) {
        return Err(bad("ordre des os variable entre images clés"));
    }
    Ok(Animation { frame_rate, loop_frame, textures, keyframes })
}

/// Position et rotation d'un os, dans le repère du personnage.
#[derive(Clone, Copy)]
pub struct Pose {
    pub x: f32,
    pub y: f32,
    pub rotation: f32,
}

/// CharacterClassProperties.HipOffset des humains, en pixels.
pub const HUMAN_HIP_OFFSET: (f32, f32) = (0.0, 10.0);

impl Animation {
    /// AnimationPlayer.AddAnimation : décale l'os des hanches, donc tout le corps.
    pub fn offset_hips(&mut self, (x, y): (f32, f32)) {
        for key in &mut self.keyframes {
            for bone in key.bones.iter_mut().filter(|b| b.name == "hips" || b.name == "base1") {
                bone.x += x;
                bone.y += y;
            }
        }
    }

    fn time(&self, frame: i32) -> f32 {
        frame as f32 / self.frame_rate as f32
    }

    pub fn duration(&self) -> f32 {
        if self.loop_frame >= 0 {
            self.time(self.loop_frame)
        } else {
            self.time(self.keyframes.last().unwrap().frame)
        }
    }

    /// Pose à l'instant t dans le repère du personnage, avec l'indice de l'image clé.
    pub fn pose(&self, t: f32) -> (usize, Vec<Pose>) {
        let (k, local) = self.local_pose(t);
        (k, self.world(k, &local))
    }

    /// Valeurs locales (relatives au parent) à l'instant t, par interpolation linéaire.
    pub fn local_pose(&self, t: f32) -> (usize, Vec<Pose>) {
        let k = self.keyframes.iter().rposition(|k| self.time(k.frame) <= t).unwrap_or(0);
        let a = &self.keyframes[k];
        let (b, span) = match self.keyframes.get(k + 1) {
            Some(b) => (b, self.time(b.frame) - self.time(a.frame)),
            None if self.loop_frame >= 0 => {
                (&self.keyframes[0], self.duration() - self.time(a.frame))
            }
            None => (a, 0.0),
        };
        let u = if span > 0.0 { ((t - self.time(a.frame)) / span).clamp(0.0, 1.0) } else { 0.0 };
        let lerp = |p: f32, q: f32| p + (q - p) * u;
        let local: Vec<Pose> = a
            .bones
            .iter()
            .zip(&b.bones)
            .map(|(p, q)| Pose {
                x: lerp(p.x, q.x),
                y: lerp(p.y, q.y),
                rotation: lerp(p.rotation, q.rotation),
            })
            .collect();
        (k, local)
    }

    /// Applique la hiérarchie des os de l'image clé k à des valeurs locales.
    pub fn world(&self, k: usize, local: &[Pose]) -> Vec<Pose> {
        let a = &self.keyframes[k];
        (0..local.len())
            .map(|i| {
                let mut p = local[i];
                let mut parent = a.bones[i].parent;
                let mut depth = 0;
                // Remonte la chaîne des parents (bornée contre les cycles).
                while parent >= 0 && (parent as usize) < local.len() && depth < local.len() {
                    let q = local[parent as usize];
                    let (s, c) = q.rotation.sin_cos();
                    p = Pose {
                        x: q.x + p.x * c - p.y * s,
                        y: q.y + p.x * s + p.y * c,
                        rotation: p.rotation + q.rotation,
                    };
                    parent = a.bones[parent as usize].parent;
                    depth += 1;
                }
                p
            })
            .collect()
    }
}
