//! Lieux d'où des personnages apparaissent, hors de vue, tant que le joueur est dans les parages (SpawnerUpdate).
//! Ils sortent d'une réserve chargée avec le niveau, et y retournent une fois loin ou morts.
use crate::character::{find, without_comments};
use crate::errands::says;
use crate::level::{child, number as value, text as word};
use crate::loot::Dice;
use crate::physics::{Vec2, STEP};
use crate::story::Gate;
use crate::waypoints::distance;
use roxmltree::{Document, Node};
use std::fs;
use std::path::Path;

/// ViewDistance : au-delà, rien n'est affiché.
pub const VIEW: f32 = 55.0;
/// Autant de chaque sorte en réserve, au plus.
const STOCK: usize = 3;

/// SpawnerType.
#[derive(Clone, Default, Debug)]
pub struct Wave {
    gate: Gate,
    classes: Vec<String>,
    number: usize,
    extra: usize,
    most: usize,
    chance: f32,
    /// AIState et mot que chacun connaît en arrivant.
    mood: String,
    own: String,
    /// State : DEAD pour un squelette qui attend.
    state: String,
    /// NoOffscreenRemove.
    stays: bool,
    subs: Vec<Wave>,
}

pub struct Spawner {
    pub at: Vec2,
    width: f32,
    gate: Gate,
    waves: Vec<Wave>,
    chance: f32,
    delay: f32,
    /// Spawner_StopInCombat, Spawner_OnStart et Spawner_OnScreenReuse.
    peaceful: bool,
    at_once: bool,
    again: bool,
    view: f32,
    used: bool,
    rest: f32,
    /// Ceux qui en sont sortis.
    pub brood: Vec<usize>,
}

/// Un personnage à faire paraître : réserve, lieu, et s'il reste quand on s'éloigne.
pub struct Birth {
    pub pool: String,
    pub at: Vec2,
    pub stays: bool,
}

/// Nom d'une réserve : classe, humeur et mot propre.
fn pool(class: &str, wave: &Wave) -> String {
    format!("{class}|{}|{}|{}", wave.mood, wave.own, wave.state)
}

impl Wave {
    fn read(n: Node) -> Option<Wave> {
        let list = |name| child(n, name).into_iter().flat_map(|l| l.children()).filter(|c| c.is_element());
        let text = |name| word(n, name).map_or(String::new(), |t| t.trim().to_string());
        // Les objets (vases, plantes) ne sont pas portés.
        let things = says(n, "Spawner_Objects");
        Some(Wave {
            gate: Gate::read(n),
            classes: list("Spawner_Classes").filter(|_| !things).filter_map(|c| c.text()).map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect(),
            number: value(n, "Spawner_Number") as usize,
            extra: value(n, "Spawner_RandomNumber") as usize,
            most: value(n, "Spawner_MaxAmount") as usize,
            chance: word(n, "Probability").and_then(|t| t.trim().parse().ok()).unwrap_or(1.0),
            mood: word(n, "Spawner_AIState").map_or("STATIONARY".to_string(), |t| t.trim().to_string()),
            own: text("Spawner_Triggered"),
            state: word(n, "State").map_or("UP".to_string(), |t| t.trim().to_string()),
            stays: says(n, "NoOffscreenRemove") || says(n, "Spawner_NoOffscreenRemove"),
            subs: list("SubSpawners").filter_map(Wave::read).collect(),
        })
    }

    fn all(&self) -> Vec<&Wave> {
        std::iter::once(self).chain(self.subs.iter().flat_map(Wave::all)).collect()
    }
}

impl Spawner {
    /// `width` : sa largeur ; ils paraissent au hasard dessus.
    pub fn load(content: &Path, classfile: &str, at: Vec2, width: f32) -> Option<Spawner> {
        let path = find(content, &format!("GameObjects/{}.xml", classfile.replace("\\\\", "/").replace('\\', "/")))?;
        let xml = without_comments(&fs::read_to_string(path).ok()?);
        let doc = Document::parse(xml.trim_start_matches('\u{feff}')).ok()?;
        let root = doc.root_element();
        if word(root, "Type").map(str::trim) != Some("SPAWNER") {
            return None;
        }
        let waves: Vec<Wave> = child(root, "SpawnerTypes")?.children().filter(|c| c.is_element()).filter_map(Wave::read).collect();
        let number = |name, default| word(root, name).and_then(|t| t.trim().parse().ok()).unwrap_or(default);
        waves.iter().flat_map(Wave::all).any(|w| !w.classes.is_empty()).then(|| Spawner {
            at,
            width,
            gate: Gate::presence(root),
            waves,
            chance: number("Spawner_Probability", 1.0),
            delay: number("Spawner_RespawnDelay", 10.0),
            peaceful: says(root, "Spawner_StopInCombat"),
            at_once: says(root, "Spawner_OnStart"),
            again: says(root, "Spawner_OnScreenReuse"),
            view: number("OffScreenDistance", 0.0_f32).max(VIEW),
            used: false,
            rest: 0.0,
            brood: vec![],
        })
    }

    /// Réserves qu'il lui faut : nom, puis classe, humeur, mot propre, posture et nombre.
    pub fn stock(&self) -> Vec<(String, (String, String, String, String, usize))> {
        let waves = self.waves.iter().flat_map(Wave::all);
        waves.flat_map(|w| w.classes.iter().map(|c| {
            let most = if w.most > 0 { w.most } else { STOCK };
            (pool(c, w), (c.clone(), w.mood.clone(), w.own.clone(), w.state.clone(), most.min(STOCK)))
        })).collect()
    }

    /// Un pas. `first` : le niveau vient de s'ouvrir ; `alive` : combien de cette classe sont là.
    pub fn step(&mut self, hero: Vec2, first: bool, fighting: bool, dice: &mut Dice, holds: &impl Fn(&str) -> bool, alive: impl Fn(&str) -> usize) -> Vec<Birth> {
        let far = distance(self.at, hero);
        if !self.gate.open(holds) {
            return vec![];
        }
        if !self.at_once && ((first && !self.again && far < 30.0) || (fighting && self.peaceful)) || !self.brood.is_empty() {
            self.used = true;
            return vec![];
        }
        let hidden = far > self.view;
        if (hidden || self.again) && self.used {
            self.rest += STEP;
            if self.rest > self.delay {
                (self.used, self.rest) = (false, 0.0);
            }
            return vec![];
        }
        if hidden || self.used {
            return vec![];
        }
        self.used = true;
        let mut out = Vec::new();
        if dice.roll() < self.chance && !self.waves.is_empty() {
            let wave = &self.waves[dice.below(self.waves.len())];
            self.burst(wave, dice, holds, &alive, &mut out);
            if !wave.subs.is_empty() {
                self.burst(&wave.subs[dice.below(wave.subs.len())], dice, holds, &alive, &mut out);
            }
        }
        out
    }

    /// SpawnerTypeUse.
    fn burst(&self, wave: &Wave, dice: &mut Dice, holds: &impl Fn(&str) -> bool, alive: &impl Fn(&str) -> usize, out: &mut Vec<Birth>) {
        if wave.classes.is_empty() || !wave.gate.open(holds) || dice.roll() > wave.chance || (wave.most > 0 && wave.classes.iter().map(|c| alive(c)).sum::<usize>() >= wave.most) {
            return;
        }
        for _ in 0..wave.number + dice.below(wave.extra.max(1)) {
            let class = &wave.classes[dice.below(wave.classes.len())];
            out.push(Birth { pool: pool(class, wave), at: (self.at.0 + (dice.roll() - 0.5) * self.width, self.at.1), stays: wave.stays });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spawner() -> Spawner {
        let xml = "<S><SpawnerType><IsTriggered>guerre</IsTriggered><Spawner_Classes><string>a\\b</string></Spawner_Classes><Spawner_Number>2</Spawner_Number><Spawner_MaxAmount>2</Spawner_MaxAmount></SpawnerType></S>";
        let doc = Document::parse(xml).unwrap();
        let waves = doc.root_element().children().filter_map(Wave::read).collect();
        Spawner { at: (100.0, 0.0), width: 10.0, gate: Gate::default(), waves, chance: 1.0, delay: 1.0, peaceful: false, at_once: false, again: false, view: VIEW, used: false, rest: 0.0, brood: vec![] }
    }

    #[test]
    fn paraissent_en_approchant() {
        let (mut s, mut dice) = (spawner(), Dice::new(3));
        assert_eq!(s.stock(), [("a\\b|STATIONARY||UP".into(), ("a\\b".into(), "STATIONARY".into(), String::new(), "UP".into(), 2))]);
        let war = |w: &str| w == "guerre";
        // Trop loin, rien ; à portée, deux d'un coup, puis plus rien tant qu'on reste.
        assert!(s.step((0.0, 0.0), false, false, &mut dice, &war, |_| 0).is_empty());
        let born = s.step((60.0, 0.0), false, false, &mut dice, &war, |_| 0);
        assert!(born.len() == 2 && born.iter().all(|b| (b.at.0 - 100.0).abs() <= 5.0));
        assert!(s.step((60.0, 0.0), false, false, &mut dice, &war, |_| 0).is_empty());
        // Après s'être éloigné assez longtemps, il resservira ; pas s'ils sont déjà deux.
        for _ in 0..70 {
            s.step((0.0, 0.0), false, false, &mut dice, &war, |_| 0);
        }
        assert!(!s.used && s.step((60.0, 0.0), false, false, &mut dice, &war, |_| 2).is_empty());
    }
}
