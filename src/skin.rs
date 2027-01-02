//! Fiches d'apparence (Content/Skins/<dossier>/*.xml), comme AnimationPlayer.LoadSkinTextures.
use crate::anim::Animation;
use crate::tdict::TextureDictionary;
use std::collections::HashMap;

/// Pièce d'origine -> entrée du dictionnaire qui la remplace.
pub type Skin = HashMap<String, String>;

/// Extrait les couples (Name, Texture) du XML produit par XmlSerializer.
pub fn parse(xml: &str) -> Vec<(String, String)> {
    let field = |block: &str, tag: &str| {
        let (_, rest) = block.split_once(&format!("<{tag}>"))?;
        rest.split_once('<').map(|(value, _)| value.to_string())
    };
    xml.split("<BoneReplace>")
        .skip(1)
        .filter_map(|b| Some((field(b, "Name")?, field(b, "Texture")?)))
        .collect()
}

/// Ce qui distingue un torse aux ailes repliées.
pub const FOLDED: &str = "-wings";

/// Habillage d'un animal : chaque pièce, et ses autres vues (-b de trois quarts ou gueule ouverte, -front, -c).
pub fn beast(pairs: &[(String, String)], dict: &TextureDictionary) -> Skin {
    let mut skin = Skin::new();
    for (name, texture) in pairs.iter().filter(|(n, t)| n != t && n != "hips" && !t.contains("null")) {
        for side in ["", "-b", "-front", "-c"] {
            let to = format!("{texture}{side}");
            if dict.entries.contains_key(&to) {
                skin.insert(format!("{name}{side}"), to);
            }
        }
    }
    skin
}

/// Règles de LoadSkinTextures pour BoneSetupType.HUMAN.
/// `straight` est l'animation de référence qui liste les pièces remplaçables.
/// `winged` (WingedTextures) : le torse qui porte des ailes repliées, s'il existe.
pub fn human(pairs: &[(String, String)], straight: &Animation, dict: &TextureDictionary, winged: bool) -> Skin {
    let mut skin = Skin::new();
    let mut replace = |name: String, texture: String| {
        // Une entrée absente du dictionnaire est ignorée : la pièce d'origine reste.
        if dict.entries.contains_key(&texture) {
            skin.insert(name, texture);
        }
    };
    for (name, texture) in pairs {
        if texture.contains("null")
            || texture == name
            || matches!(name.as_str(), "hips" | "shield" | "weapon")
            || !straight.textures.iter().any(|t| t.in_dictionary && &t.name == name)
        {
            continue;
        }
        let folded = format!("{texture}{FOLDED}");
        let texture = if winged && name == "torso" && dict.entries.contains_key(&folded) { &folded } else { texture };
        replace(name.clone(), texture.clone());
        if name == "torso" || name == "toes" {
            replace(format!("{name}-b"), format!("{texture}-b"));
        }
    }
    skin
}
