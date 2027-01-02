//! Ce qu'un niveau garde d'une visite à l'autre (Engine.SaveLevel et SavedLevel), par identifiant d'entité.
use crate::actors::Npc;
use crate::level::UNIT;
use crate::physics::Vec2;
use crate::trade::Offer;
use std::collections::{BTreeSet, HashMap, HashSet};

/// Objet laissé par terre : classe, place et, pour une arme entamée, solidité.
#[derive(Clone, PartialEq, Debug)]
pub struct Left {
    pub classfile: String,
    pub position: Vec2,
    pub strength: Option<f32>,
    pub rotation: f32,
    /// Posé, ou planté dans un mur ; faux s'il tombait encore.
    pub resting: bool,
    /// Piège du joueur, encore tendu.
    pub armed: bool,
}

/// Personnage vivant quand on est parti.
#[derive(Clone, PartialEq, Debug)]
pub struct Person {
    pub health: f32,
    /// Centre, en unités du monde.
    pub position: Vec2,
    pub facing_left: bool,
    /// Il s'est levé, ou a bougé.
    pub up: bool,
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Memory {
    /// TriggeredMusic, si l'on reste ou si elle doit attendre le joueur (TriggeredMusicKeepOnReturn), et ce dernier point.
    pub music: Option<(String, bool)>,
    /// Pris sans quitter le niveau, par une sauvegarde : les marchands gardent alors leur état.
    pub staying: bool,
    /// RemovedEntities : murs et caisses brisés, objets ramassés, morts.
    pub removed: HashSet<i32>,
    /// Portes battantes ouvertes.
    pub opened: HashSet<i32>,
    /// Serrures crochetées.
    pub unlocked: HashSet<i32>,
    /// Ce qui reste dans les coffres ouverts.
    pub chests: HashMap<i32, Vec<String>>,
    /// De combien chaque caisse est descendue, en unités.
    pub sunk: HashMap<i32, f32>,
    pub people: HashMap<i32, Person>,
    pub left: Vec<Left>,
    /// Étals entamés, par marchand.
    pub stocks: HashMap<i32, Vec<Offer>>,
    /// LevelTriggers.
    pub triggers: BTreeSet<String>,
    /// Portes et passages que l'histoire a scellés ou descellés.
    pub sealed: HashMap<i32, bool>,
    /// Leviers et cibles actionnés, ou remis en place.
    pub pulled: HashMap<i32, bool>,
    /// Lampes allumées ou éteintes.
    pub lit: HashMap<i32, bool>,
    /// Mobiles : en marche, position et angle.
    pub moved: HashMap<i32, (bool, f32, f32, f32)>,
    /// Dialogues tenus : personnage, UseClass et nombre.
    pub said: HashMap<(i32, i32), u32>,
}

impl Memory {
    /// Retire les morts et replace les autres. Les personnages à Respawn reviennent toujours comme
    /// au premier jour ; les marchands (ResetOnReEnter), dès que l'on a quitté le niveau.
    pub fn settle(&self, npcs: &mut Vec<Npc>) {
        npcs.retain(|n| n.returns(self.staying) || !self.removed.contains(&n.spawn.id));
        for npc in npcs.iter_mut().filter(|n| !n.returns(self.staying)) {
            npc.said = self.said.iter().filter(|(k, _)| k.0 == npc.spawn.id).map(|(k, n)| (k.1, *n)).collect();
            let Some(person) = self.people.get(&npc.spawn.id) else { continue };
            npc.health = Some(person.health);
            npc.dormant = false;
            npc.spawn.position = (person.position.0 * UNIT, person.position.1 * UNIT);
            npc.spawn.facing_left = person.facing_left;
            if person.up {
                npc.spawn.state = "UP".to_string();
            }
        }
    }
}
