//! Classes de Content/GameObjects et règles de OFunc.ObjectSetupDrawing / DrawGameObject.
use crate::character::find;
use roxmltree::Document;
use std::collections::HashMap;
use std::fs;
use std::path::Path;

/// Champs d'une classe, héritage BaseFile appliqué. Les vecteurs sont notés « Champ.X ».
#[derive(Default)]
pub struct Class {
    fields: HashMap<String, String>,
    pub random_textures: Vec<String>,
    /// ItemDrop : ce qu'il lâche toujours en se brisant.
    pub drops: Vec<String>,
    /// NeededIngredients : nom et nombre.
    pub needs: Vec<(String, usize)>,
}

impl Class {
    pub fn text(&self, name: &str) -> Option<&str> {
        self.fields.get(name).map(String::as_str)
    }
    /// A-t-elle un champ composé de ce nom ?
    pub fn has(&self, name: &str) -> bool {
        self.fields.keys().any(|k| k.strip_prefix(name).is_some_and(|rest| rest.starts_with('.')))
    }
    pub fn flag(&self, name: &str) -> bool {
        self.text(name) == Some("true")
    }
    pub fn number(&self, name: &str) -> Option<f32> {
        self.text(name)?.parse().ok()
    }
    pub fn kind(&self) -> &str {
        self.text("Type").unwrap_or("")
    }

    /// Ajoute les champs d'un XML sans écraser ceux déjà définis (ceux de l'enfant).
    fn merge(&mut self, xml: &str) -> Result<(), roxmltree::Error> {
        let doc = Document::parse(xml.trim_start_matches('\u{feff}'))?;
        let inherit_textures = self.random_textures.is_empty();
        let (inherit_drops, inherit_needs) = (self.drops.is_empty(), self.needs.is_empty());
        for node in doc.root_element().children().filter(|n| n.is_element()) {
            let name = node.tag_name().name();
            if name == "RandomTextures" {
                if inherit_textures {
                    self.random_textures = node.children().filter_map(|c| c.text()).map(str::trim).filter(|t| !t.is_empty()).map(str::to_string).collect();
                }
                continue;
            }
            if name == "ItemDrop" {
                if inherit_drops {
                    self.drops = node.children().filter_map(|c| c.text()).map(str::trim).filter(|t| !t.is_empty()).map(str::to_string).collect();
                }
                continue;
            }
            if name == "NeededIngredients" {
                let field = |n: roxmltree::Node, tag: &str| n.children().find(|c| c.has_tag_name(tag)).and_then(|c| c.text()).map(|t| t.trim().to_string());
                if inherit_needs {
                    let list = node.children().filter(|n| n.is_element());
                    self.needs = list.filter_map(|n| Some((field(n, "Classfile")?, field(n, "Number").and_then(|t| t.parse().ok()).unwrap_or(1)))).collect();
                }
                continue;
            }
            for part in node.children().filter(|n| n.is_element()) {
                for leaf in part.children().filter(|n| n.is_element()) {
                    if let Some(value) = leaf.text() {
                        let key = format!("{name}.{}.{}", part.tag_name().name(), leaf.tag_name().name());
                        self.fields.entry(key).or_insert_with(|| value.trim().to_string());
                    }
                }
                if let Some(value) = part.text() {
                    self.fields.entry(format!("{name}.{}", part.tag_name().name())).or_insert_with(|| value.trim().to_string());
                }
            }
            if let Some(value) = node.text().map(str::trim).filter(|t| !t.is_empty()) {
                self.fields.entry(name.to_string()).or_insert_with(|| value.to_string());
            }
        }
        Ok(())
    }
}

pub fn load_class(content: &Path, classfile: &str) -> Option<Class> {
    let mut class = Class::default();
    let mut next = Some(classfile.to_string());
    for _ in 0..16 {
        let Some(current) = next.take() else { return Some(class) };
        let path = find(content, &format!("GameObjects/{current}.xml"))?;
        let xml = fs::read_to_string(path).ok()?;
        class.merge(&xml).ok()?;
        let doc = Document::parse(xml.trim_start_matches('\u{feff}')).ok()?;
        next = doc.root_element().children().find(|n| n.has_tag_name("BaseFile")).and_then(|n| n.text()).map(str::to_string);
    }
    None
}

/// État d'un objet tel que l'enregistre le niveau.
pub struct State {
    pub locked: bool,
    pub sealed: bool,
    pub on: bool,
    pub on_editor_set: bool,
    pub used_saved: bool,
    pub empty: bool,
}

/// Nom de la couleur qui remplace le vert (plan GAME). None : blanc.
pub fn state_color<'a>(class: &'a Class, state: &State) -> Option<&'a str> {
    // Au chargement, aucun objet n'a de propriétaire.
    let on = state.on || (class.flag("StartOn") && !state.on_editor_set);
    let projectile = class.flag("CharacterStickOnTouch") && on;
    Some(match class.kind() {
        "SPIKES" => "Red",
        "SHIELD" => "Green",
        "ELEVATOR" | "DOOR" | "ACHERON_DOOR" | "LOCKBOX" | "COMPASS" | "LEVELDOOR" | "SAMELEVELDOOR" => {
            if state.locked {
                "Red"
            } else if state.sealed {
                "Orange"
            } else if class.kind() == "LOCKBOX" && state.used_saved && state.empty {
                "Black"
            } else {
                "Green"
            }
        }
        "MOON_FOUNTAIN" => if on { "Red" } else { "Green" },
        "SWITCH" | "WEIGHTSWITCH" | "CONCH" | "QUAKESTONE" | "TARGETSWITCH" => {
            if state.sealed { "Orange" } else { "Green" }
        }
        "WEAPON" if class.flag("CharacterStickOnTouch") => if projectile { "Red" } else { "Black" },
        "WEAPON" if class.number("RemoveOnCharacterHitDistance").is_some_and(|d| d > 0.0) => {
            if state.on_editor_set { "Red" } else { "Black" }
        }
        "WEAPON" => "Green",
        _ => return class.text("Color"),
    })
}

/// Premier tirage de `new Random(seed).Next(count)` (.NET), pour MiscFunc.RandomElement.
pub fn dotnet_random(seed: i32, count: usize) -> usize {
    const BIG: i32 = i32::MAX;
    let mut table = [0_i32; 56];
    let mut mj = 161803398 - seed.checked_abs().unwrap_or(BIG);
    table[55] = mj;
    let mut mk = 1_i32;
    for i in 1..55 {
        let ii = 21 * i % 55;
        table[ii] = mk;
        mk = mj.wrapping_sub(mk);
        if mk < 0 {
            mk = mk.wrapping_add(BIG);
        }
        mj = table[ii];
    }
    for _ in 1..5 {
        for i in 1..56 {
            table[i] = table[i].wrapping_sub(table[1 + (i + 30) % 55]);
            if table[i] < 0 {
                table[i] = table[i].wrapping_add(BIG);
            }
        }
    }
    let mut sample = table[1].wrapping_sub(table[22]);
    if sample == BIG {
        sample -= 1;
    }
    if sample < 0 {
        sample = sample.wrapping_add(BIG);
    }
    (f64::from(sample) * (1.0 / f64::from(BIG)) * count as f64) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suite_dotnet() {
        // Premières valeurs connues : new Random(0).NextDouble() et new Random(42).
        assert_eq!(dotnet_random(0, 100), 72);
        assert_eq!(dotnet_random(42, 100), 66);
    }

    #[test]
    fn heritage_et_couleur_d_etat() {
        let mut class = Class::default();
        class.merge("<G><Texture>a</Texture></G>").unwrap();
        class.merge("<G><Texture>b</Texture><Type>DOOR</Type><TextureOffset><X>3</X></TextureOffset></G>").unwrap();
        assert_eq!((class.text("Texture"), class.number("TextureOffset.X")), (Some("a"), Some(3.0)));
        let state = State { locked: true, sealed: false, on: false, on_editor_set: false, used_saved: false, empty: true };
        assert_eq!(state_color(&class, &state), Some("Red"));
    }
}
