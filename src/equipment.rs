//! Arme et bouclier tenus (AnimationPlayer.WeaponTexture / ShieldTexture).
use crate::character::find;
use crate::combat::{Cover, Guard, Moves, Weapon};
use crate::objects;
use crate::shots::Ammo;
use crate::skin::Skin;
use crate::xnb::{self, Texture};
use std::fs;
use std::path::Path;

/// Texture d'un objet tenu, dessinée à sa taille et centrée sur l'os.
#[derive(Clone, Copy, Debug)]
pub struct Gear {
    pub image: usize,
    pub size: (f32, f32),
}

#[derive(Clone, Default)]
pub struct Equipment {
    pub weapon: Option<Gear>,
    /// AnimationClass de l'arme : suffixe des animations (« spear »), vide pour une épée.
    pub style: String,
    pub shield: Option<Gear>,
    /// Vue de profil, pour les os dont la texture est « shield-b ».
    pub shield_side: Option<Gear>,
    /// Ce que l'arme inflige ; les poings par défaut.
    pub arms: Weapon,
    pub guard: Option<Guard>,
    /// Torche tenue de l'autre main : portée de sa lumière.
    pub lamp: Option<f32>,
    /// Ce que l'arme devient une fois lancée, et son image.
    pub missile: Option<(Ammo, Gear)>,
    /// Fiole ou outil tenu en main : attaquer s'en sert.
    pub tool: bool,
    /// ThrowOnUse : attaquer le pose au sol, à cette image de l'animation (UseFrame).
    pub places: Option<usize>,
    /// Armure : textures qui passent devant celles de l'apparence.
    pub skin: Skin,
    /// Classe de l'arme, que lâche un adversaire tué.
    pub classfile: String,
    /// Porté à bout de bras.
    pub carried: bool,
}

/// Ce qu'est un objet ramassable.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Slot {
    Weapon,
    Shield,
    Lamp,
    /// Arcs, javelots, frondes, bombes.
    Ranged,
    /// Fioles et trousses.
    Tool,
}

pub fn slot(kind: &str, ai: &str, style: &str) -> Option<Slot> {
    match kind {
        "SHIELD" => Some(Slot::Shield),
        "LAMP" => Some(Slot::Lamp),
        "WEAPON" if ai == "THROW" || matches!(style, "bow" | "javelin" | "sling") => Some(Slot::Ranged),
        "WEAPON" => Some(Slot::Weapon),
        // Rochers et jarres : on les porte à bout de bras, et on les jette.
        "CARRY_ITEM" => Some(Slot::Weapon),
        "PICKUPITEM" => Some(Slot::Tool),
        _ => None,
    }
}

pub fn gear(content: &Path, texture: &str, textures: &mut Vec<Texture>) -> Option<Gear> {
    let relative = format!("GameObjects/{}.xnb", texture.replace('\\', "/").replace("//", "/"));
    let t = xnb::read_texture(&fs::read(find(content, &relative)?).ok()?).ok()?;
    let size = (t.width as f32, t.height as f32);
    textures.push(t);
    Some(Gear { image: textures.len() - 1, size })
}

impl Equipment {
    /// Animation de repos avec cette arme.
    pub fn idle(&self, moves: Moves) -> Option<usize> {
        moves.styled("idle", &self.style)
    }

    /// Suffixe des animations de frappe.
    pub fn moveset(&self) -> &str {
        if self.arms.hands { "hands" } else { &self.style }
    }

    pub fn drop_shield(&mut self) {
        (self.shield, self.shield_side, self.guard) = (None, None, None);
    }

    /// Équipe l'objet de classe `classfile`. Les textures sont ajoutées à `textures`.
    pub fn equip(&mut self, content: &Path, classfile: &str, textures: &mut Vec<Texture>) -> Result<Slot, String> {
        let class = objects::load_class(content, &classfile.replace('\\', "/")).ok_or_else(|| format!("classe introuvable : {classfile}"))?;
        let style = class.text("AnimationClass").unwrap_or("");
        let slot = slot(class.kind(), class.text("WeaponAIType").unwrap_or(""), style).ok_or_else(|| format!("{classfile} ne se porte pas"))?;
        let texture = class.text("Texture").ok_or_else(|| format!("{classfile} n'a pas de texture"))?;
        let mut load = |name: &str| gear(content, name, textures);
        match slot {
            Slot::Weapon => {
                self.weapon = Some(load(texture).ok_or_else(|| format!("texture introuvable : {texture}"))?);
                self.style = style.to_string();
                self.arms = Weapon::read(&class);
                self.carried = class.kind() == "CARRY_ITEM";
            }
            Slot::Shield => {
                self.shield = Some(load(texture).ok_or_else(|| format!("texture introuvable : {texture}"))?);
                self.shield_side = load(&format!("{texture}-b"));
                let full = class.number("Strength").unwrap_or(0.0);
                self.guard = Cover::read(&class).map(|cover| Guard { cover, strength: full, full, mirror: class.flag("MirrorShield") });
            }
            Slot::Lamp => {
                (self.shield, self.shield_side) = (load(texture), None);
                self.lamp = class.number("LightInfo.Range").or(Some(25.0));
            }
            Slot::Tool => (self.weapon, self.tool) = (load(texture), true),
            // Arme à distance : la munition dans une main, ShieldTexture (l'arc) dans l'autre.
            Slot::Ranged => {
                self.weapon = load(texture);
                self.style = style.to_string();
                self.arms = Weapon::read(&class);
                if let Some(bow) = class.text("ShieldTexture") {
                    self.shield = load(bow);
                    (self.shield_side, self.guard) = (None, None);
                }
            }
        }
        if matches!(slot, Slot::Weapon | Slot::Ranged) {
            self.classfile = class.text("DropItemClass").unwrap_or(classfile).to_string();
        }
        if !matches!(slot, Slot::Shield | Slot::Lamp) && self.arms.throwable {
            let out = class.text("OutOfHandTexture").or_else(|| class.text("ProjectileTexture")).and_then(load).or(self.weapon);
            let mut ammo = Ammo::read(&class, classfile);
            ammo.closed = self.weapon;
            if class.flag("ThrowOnUse") {
                // Loups, faucons et squelettes ne sont pas portés : ni posés, ni lancés.
                self.places = ammo.trap.map(|_| class.number("UseFrame").unwrap_or(0.0) as usize);
                (self.tool, self.arms.throwable) = (ammo.trap.is_none(), ammo.trap.is_some());
            }
            self.missile = out.map(|image| (ammo, image));
        }
        Ok(slot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emplacements() {
        assert_eq!(slot("SHIELD", "", ""), Some(Slot::Shield));
        assert_eq!(slot("WEAPON", "MELEETHROW", "spear"), Some(Slot::Weapon));
        assert_eq!(slot("WEAPON", "THROW", "bow"), Some(Slot::Ranged));
        assert_eq!(slot("DOOR", "", ""), None);
    }
}
