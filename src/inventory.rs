//! Inventaire du joueur : ce qui se ramasse, s'use et se choisit (InventoryFunc.cs).
use crate::combat::Cover;
use crate::objects::{self, Class};
use std::path::Path;

/// InventoryType, dans l'ordre des cases de l'écran.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Tab {
    Weapon,
    Arrows,
    Bombs,
    Item,
    Shield,
}

/// Une sorte d'objet.
#[derive(Clone, Debug)]
pub struct Ware {
    pub classfile: String,
    pub name: String,
    pub plural: String,
    /// Icône dans packed_UI_dict.
    pub icon: String,
    pub tab: Tab,
    pub max: usize,
    /// Solidité à neuf ; 0 : ne s'use pas.
    pub strength: f32,
    weight: i32,
    pub hands: bool,
    pub heal: f32,
    pub cover: Option<Cover>,
}

/// Un chemin de classe, toujours avec des « / » simples.
fn path(classfile: &str) -> String {
    classfile.replace('\\', "/").replace("//", "/")
}

/// Vrai pour les objets du niveau que l'on peut mettre dans l'inventaire.
pub fn collectable(class: &Class) -> bool {
    match class.kind() {
        "BUNDLE" => class.text("AmmoClassfile").is_some(),
        "WEAPON" | "SHIELD" | "PICKUPITEM" => tab(class).is_some() && class.text("HudTextureName").is_some() && !class.flag("UseOnPickup"),
        _ => false,
    }
}

fn tab(class: &Class) -> Option<Tab> {
    if Cover::read(class).is_some() {
        return Some(Tab::Shield);
    }
    match class.text("InventoryType")? {
        "WEAPON" => Some(Tab::Weapon),
        "ARROWS" => Some(Tab::Arrows),
        "BOMBS" => Some(Tab::Bombs),
        "ITEM" => Some(Tab::Item),
        _ => None,
    }
}

impl Ware {
    /// La sorte d'objet obtenue en ramassant `classfile`, et combien : un fagot donne des flèches.
    pub fn load(content: &Path, classfile: &str) -> Option<(Ware, usize)> {
        let classfile = path(classfile);
        let class = objects::load_class(content, &classfile)?;
        if !collectable(&class) {
            return None;
        }
        if class.kind() == "BUNDLE" {
            let count = class.number("AmmoAmount").unwrap_or(1.0) as usize;
            let (ware, _) = Ware::load(content, class.text("AmmoClassfile")?)?;
            return Some((ware, count));
        }
        if let Some(base) = class.text("BaseFile").filter(|_| class.flag("PickupBaseFile")) {
            return Ware::load(content, base);
        }
        let name = class.text("Displayname").unwrap_or(&classfile).to_string();
        let ware = Ware {
            plural: class.text("DisplaynamePlural").map_or_else(|| format!("{name}s"), str::to_string),
            name,
            icon: class.text("HudTextureName")?.to_string(),
            tab: tab(&class)?,
            max: class.number("MaxInventory").map_or(1, |n| n as usize),
            strength: class.number("Strength").unwrap_or(0.0),
            weight: class.number("InventoryWeight").unwrap_or(0.0) as i32,
            hands: false,
            heal: class.number("HealthAmount").unwrap_or(0.0),
            cover: Cover::read(&class),
            classfile,
        };
        Some((ware, 1))
    }

    fn fists(tab: Tab) -> Ware {
        Ware {
            classfile: String::new(),
            name: "Fists".to_string(),
            plural: "Fists".to_string(),
            icon: "inv-fist".to_string(),
            tab,
            max: 1,
            strength: 0.0,
            weight: 0,
            hands: true,
            heal: 0.0,
            cover: None,
        }
    }
}

/// Des exemplaires d'une même sorte, avec la solidité de chacun. Le premier est celui qui sert.
#[derive(Clone, Debug)]
pub struct Stack {
    pub ware: Ware,
    pub strengths: Vec<f32>,
}

impl Stack {
    pub fn count(&self) -> usize {
        self.strengths.len()
    }

    /// Part de solidité restante, de 0 à 1.
    pub fn wholeness(&self) -> f32 {
        if self.ware.strength > 0.0 { (self.strengths[0] / self.ware.strength).clamp(0.0, 1.0) } else { 1.0 }
    }
}

/// Les piles sont triées par case puis par poids ; les poings ouvrent armes et boucliers.
#[derive(Clone, Debug)]
pub struct Inventory {
    pub stacks: Vec<Stack>,
    weapon: usize,
    shield: usize,
}

impl Default for Inventory {
    fn default() -> Self {
        let fists = |tab| Stack { ware: Ware::fists(tab), strengths: vec![0.0] };
        Inventory { stacks: vec![fists(Tab::Weapon), fists(Tab::Shield)], weapon: 0, shield: 1 }
    }
}

impl Inventory {
    pub fn weapon(&self) -> &Stack {
        &self.stacks[self.weapon]
    }

    pub fn shield(&self) -> &Stack {
        &self.stacks[self.shield]
    }

    /// Piles d'une case, et le rang de celle qui est choisie.
    pub fn tab(&self, tab: Tab) -> (Vec<&Stack>, usize) {
        let list: Vec<(usize, &Stack)> = self.stacks.iter().enumerate().filter(|(_, s)| s.ware.tab == tab).collect();
        let at = list.iter().position(|(i, _)| *i == self.weapon || *i == self.shield).unwrap_or(0);
        (list.into_iter().map(|(_, s)| s).collect(), at)
    }

    fn find(&self, classfile: &str) -> Option<usize> {
        self.stacks.iter().position(|s| s.ware.classfile.eq_ignore_ascii_case(classfile))
    }

    /// CheckPickup : reste-t-il de la place pour un exemplaire neuf ?
    pub fn accepts(&self, ware: &Ware) -> bool {
        if ware.tab == Tab::Shield {
            // Inutile si un bouclier porté est au moins aussi grand et solide.
            return !self.stacks.iter().any(|s| s.ware.cover >= ware.cover && s.ware.cover.is_some() && s.strengths[0] >= ware.strength);
        }
        self.find(&ware.classfile).is_none_or(|i| {
            let s = &self.stacks[i];
            s.count() < ware.max || s.strengths.iter().any(|&v| v < ware.strength)
        })
    }

    /// Ajoute `count` exemplaires neufs ; au-delà du maximum, ils remplacent les plus usés.
    pub fn add(&mut self, ware: Ware, count: usize) {
        let (weapon, shield) = (self.weapon().ware.classfile.clone(), self.shield().ware.classfile.clone());
        let i = self.find(&ware.classfile).unwrap_or_else(|| {
            self.stacks.push(Stack { ware: ware.clone(), strengths: vec![] });
            self.stacks.len() - 1
        });
        let stack = &mut self.stacks[i];
        for _ in 0..count.max(1) {
            if stack.count() < ware.max.max(1) {
                stack.strengths.push(ware.strength);
            } else if let Some(worn) = stack.strengths.iter_mut().min_by(|a, b| a.total_cmp(b)) {
                *worn = worn.max(ware.strength);
            }
        }
        self.stacks.sort_by(|a, b| {
            let key = |s: &Stack| (s.ware.tab, !s.ware.hands, s.ware.weight);
            key(a).cmp(&key(b)).then_with(|| a.ware.name.cmp(&b.ware.name))
        });
        // À mains nues, on prend aussitôt en main ce que l'on ramasse. Un meilleur bouclier aussi.
        let armed = !weapon.is_empty();
        self.weapon = self.locate(if armed || ware.tab != Tab::Weapon { &weapon } else { &ware.classfile }, Tab::Weapon);
        self.shield = self.locate(if ware.tab == Tab::Shield { &ware.classfile } else { &shield }, Tab::Shield);
    }

    fn locate(&self, classfile: &str, tab: Tab) -> usize {
        self.stacks.iter().position(|s| s.ware.tab == tab && s.ware.classfile == classfile).unwrap_or_else(|| self.fists(tab))
    }

    fn fists(&self, tab: Tab) -> usize {
        self.stacks.iter().position(|s| s.ware.tab == tab && s.ware.hands).unwrap_or(0)
    }

    /// Passe à l'arme ou au bouclier suivant ; faux s'il n'y a rien d'autre.
    pub fn cycle(&mut self, tab: Tab) -> bool {
        let list: Vec<usize> = (0..self.stacks.len()).filter(|&i| self.stacks[i].ware.tab == tab).collect();
        let current = if tab == Tab::Shield { &mut self.shield } else { &mut self.weapon };
        let at = list.iter().position(|i| i == current).unwrap_or(0);
        let next = list[(at + 1) % list.len()];
        let changed = next != *current;
        *current = next;
        changed
    }

    /// Use l'arme en main ; vrai si elle se brise (et qu'il faut se rééquiper).
    pub fn wear_weapon(&mut self, amount: f32) -> bool {
        let stack = &mut self.stacks[self.weapon];
        if stack.ware.strength <= 0.0 || amount <= 0.0 {
            return false;
        }
        stack.strengths[0] -= amount;
        stack.strengths[0] <= 0.0 && self.lose(self.weapon)
    }

    /// Note la solidité du bouclier après un coup paré ; vrai s'il se brise.
    pub fn set_shield(&mut self, strength: f32) -> bool {
        let stack = &mut self.stacks[self.shield];
        if stack.ware.hands {
            return false;
        }
        stack.strengths[0] = strength;
        strength <= 0.0 && self.lose(self.shield)
    }

    /// Retire le premier exemplaire d'une pile. La pile vide laisse place à une autre arme.
    fn lose(&mut self, i: usize) -> bool {
        self.stacks[i].strengths.remove(0);
        if self.stacks[i].count() > 0 {
            return true;
        }
        let tab = self.stacks[i].ware.tab;
        self.stacks.remove(i);
        let shift = |at: usize| if at > i { at - 1 } else { at };
        (self.weapon, self.shield) = (shift(self.weapon), shift(self.shield));
        // La plus lourde qui reste, à défaut les poings.
        let best = self.stacks.iter().rposition(|s| s.ware.tab == tab).unwrap_or(0);
        match tab {
            Tab::Weapon => self.weapon = best,
            Tab::Shield => self.shield = best,
            _ => {}
        }
        true
    }

    /// Le nectar de soin, s'il en reste : rang de la pile et points rendus.
    pub fn nectar(&self) -> Option<(usize, f32)> {
        self.stacks.iter().enumerate().find(|(_, s)| s.ware.tab == Tab::Item && s.ware.heal > 0.0).map(|(i, s)| (i, s.ware.heal))
    }

    pub fn spend(&mut self, i: usize) {
        self.lose(i);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ware(name: &str, tab: Tab, max: usize, strength: f32, weight: i32) -> Ware {
        let cover = (tab == Tab::Shield).then_some(Cover::Medium);
        Ware { classfile: name.into(), name: name.into(), plural: format!("{name}s"), tab, max, strength, weight, hands: false, cover, ..Ware::fists(tab) }
    }

    #[test]
    fn ramasser_puis_user() {
        let mut bag = Inventory::default();
        bag.add(ware("epee", Tab::Weapon, 1, 2.0, 7), 1);
        assert_eq!(bag.weapon().ware.name, "epee");
        // La deuxième arme ne remplace pas celle en main.
        bag.add(ware("lance", Tab::Weapon, 5, 10.0, 8), 1);
        assert_eq!(bag.weapon().ware.name, "epee");
        assert!(!bag.wear_weapon(1.0) && bag.wear_weapon(1.0));
        assert_eq!(bag.weapon().ware.name, "lance");
        assert!(bag.cycle(Tab::Weapon) && bag.weapon().ware.hands);
        // Les poings ne s'usent pas.
        assert!(!bag.wear_weapon(100.0));
    }

    #[test]
    fn places_limitees() {
        let mut bag = Inventory::default();
        let arrows = ware("fleche", Tab::Arrows, 10, 0.0, 1);
        bag.add(arrows.clone(), 5);
        assert!(bag.accepts(&arrows) && bag.weapon().ware.hands);
        bag.add(arrows.clone(), 50);
        assert!(!bag.accepts(&arrows));
        assert_eq!(bag.tab(Tab::Arrows).0[0].count(), 10);
    }

    #[test]
    fn bouclier() {
        let mut bag = Inventory::default();
        let shield = ware("hoplon", Tab::Shield, 1, 45.0, 0);
        bag.add(shield.clone(), 1);
        assert!(!bag.accepts(&shield) && bag.shield().ware.name == "hoplon");
        assert!(!bag.set_shield(10.0));
        // Abîmé, il peut être remplacé par un neuf.
        assert!(bag.accepts(&shield) && (bag.shield().wholeness() - 10.0 / 45.0).abs() < 1e-5);
        assert!(bag.set_shield(0.0) && bag.shield().ware.hands);
    }
}
