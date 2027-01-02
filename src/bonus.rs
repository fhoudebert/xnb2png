//! Nos scènes à nous, dans le dossier Bonus : scenes.txt en donne la liste. Le dossier a la forme de Content (Characters,
//! GameObjects, Levels, Brushes...), et `find` y regarde d'abord.
use crate::character::overlaid;
use std::fs;

/// L'emplacement de leurs parties, après ceux de l'histoire.
pub const SLOT: u32 = 4;

/// Une scène : son niveau, son titre dans les deux langues, et ce que le joueur emporte.
#[derive(Clone, PartialEq, Debug)]
pub struct Scene {
    pub level: String,
    pub title: String,
    pub items: Vec<String>,
}

/// Une ligne par scène : « niveau ; English | français ; objet objet:nombre ».
fn read(text: &str) -> Vec<Scene> {
    let scene = |line: &str| {
        let mut parts = line.split(';').map(str::trim);
        let (level, title) = (parts.next().filter(|l| !l.is_empty())?, parts.next()?);
        Some(Scene { level: level.to_string(), title: title.to_string(), items: parts.next().unwrap_or("").split_whitespace().map(str::to_string).collect() })
    };
    text.lines().filter(|l| !l.starts_with('#')).filter_map(scene).collect()
}

pub fn scenes() -> Vec<Scene> {
    overlaid().and_then(|b| fs::read_to_string(b.join("scenes.txt")).ok()).map_or_else(Vec::new, |t| read(&t))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn liste_des_scenes() {
        let all = read("# commentaire\n\ntroie ; Troy | Troie ; Weapons/doru Items/x:3\nautre ; Titre\n");
        assert_eq!((all.len(), all[0].level.as_str(), all[0].items[1].as_str(), all[1].items.len()), (2, "troie", "Items/x:3", 0));
    }
}
