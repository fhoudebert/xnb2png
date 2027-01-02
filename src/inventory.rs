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
    /// Ingrédients et crochets : ils ne se prennent pas en main.
    Misc,
    Shield,
    /// Pièces d'armure : toutes celles possédées protègent, une par partie du corps se voit.
    Armor,
    /// Leçons du maître d'armes.
    Skill,
}

/// UpgradeType : famille d'armes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Skill {
    Axe,
    Blade,
    Bow,
    Club,
    Spear,
}

impl Skill {
    pub fn read(class: &Class) -> Option<Skill> {
        Some(match class.text("UpgradeType")? {
            "AXE" => Skill::Axe,
            "BLADE" => Skill::Blade,
            "BOW" => Skill::Bow,
            "CLUB" => Skill::Club,
            "SPEAR" => Skill::Spear,
            _ => return None,
        })
    }
}

/// WeaponUpgrades : maîtrise d'une famille d'armes.
#[derive(Clone, PartialEq, Debug)]
pub struct Lesson {
    pub skill: Skill,
    pub level: u32,
    /// Part de dégâts et de vitesse de charge en plus.
    pub damage: f32,
    pub charge: f32,
}

impl Lesson {
    fn read(class: &Class) -> Option<Lesson> {
        let n = |name: &str| class.number(name).unwrap_or(0.0);
        let level = n("UpgradeLevel") as u32;
        let skill = Skill::read(class).filter(|_| class.kind() == "SYMBOL" && level > 0)?;
        Some(Lesson { skill, level, damage: n("Upgrade_Damage"), charge: n("Upgrade_ChargeMultiply") })
    }
}

/// ArmorType, dans l'ordre où l'habillage s'applique.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    Head,
    Torso,
    Arms,
    Legs,
}

/// Pièce d'armure.
#[derive(Clone, PartialEq, Debug)]
pub struct Plate {
    pub part: Part,
    /// ArmorLevel ; 0 : pièce rare, hors de la progression des marchands.
    pub level: u32,
    /// ArmorStatBoost.
    pub boost: f32,
}

impl Plate {
    fn read(class: &Class) -> Option<Plate> {
        let part = match class.text("ArmorType")? {
            "HEAD" => Part::Head,
            "TORSO" => Part::Torso,
            "ARMS" => Part::Arms,
            "LEGS" => Part::Legs,
            _ => return None,
        };
        Some(Plate { part, level: class.number("ArmorLevel").unwrap_or(0.0) as u32, boost: class.number("ArmorStatBoost").unwrap_or(0.0) })
    }
}

/// PotionType, pour les fioles dont l'effet est porté.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Potion {
    Power,
    Dexterity,
    Ward,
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
    /// Fiole à effet, et sa durée en secondes.
    pub potion: Option<(Potion, f32)>,
    /// ArmorAmount : ce que répare une trousse.
    pub mend: f32,
    pub plate: Option<Plate>,
    pub lesson: Option<Lesson>,
    /// KeyTag : le sceau qu'elle lève.
    pub key: Option<String>,
    /// Billet, lettre ou symbole : ce qu'en dit le carnet.
    pub note: Option<String>,
    /// RemoveFromInventoryOnTrigger : il quitte le sac à ce déclencheur.
    pub forfeit: Option<String>,
    /// CARRY_ITEM : on n'en porte qu'un, en main.
    pub carried: bool,
    /// Ce qu'on entend en le ramassant, en le prenant en main et en s'en servant.
    pub chime: String,
    pub draw: String,
    pub sip: Option<String>,
}

/// Un chemin de classe, toujours avec des « / » simples.
pub fn path(classfile: &str) -> String {
    classfile.replace('\\', "/").replace("//", "/")
}

/// Vrai pour les objets du niveau que l'on peut mettre dans l'inventaire.
pub fn collectable(class: &Class) -> bool {
    match class.kind() {
        "KEY" => class.text("KeyTag").is_some() && class.text("HudTextureName").is_some(),
        "BUNDLE" => class.text("AmmoClassfile").is_some(),
        // Les symboles des dieux se gardent ; leurs pouvoirs ne sont pas portés.
        "NOTE" | "SYMBOL" => class.text("HudTextureName").is_some(),
        // Les rochers des trappes ne se prennent pas.
        "CARRY_ITEM" => class.text("HudTextureName").is_some() && !class.flag("NoMousePickup"),
        "WEAPON" | "SHIELD" | "LAMP" | "PICKUPITEM" | "LOCKPICK" => tab(class).is_some() && class.text("HudTextureName").is_some() && !class.flag("UseOnPickup"),
        _ => false,
    }
}

fn tab(class: &Class) -> Option<Tab> {
    // Une torche se tient comme un bouclier, sans protéger.
    if Cover::read(class).is_some() || class.kind() == "LAMP" {
        return Some(Tab::Shield);
    }
    match class.text("InventoryType")? {
        "WEAPON" => Some(Tab::Weapon),
        "ARROWS" => Some(Tab::Arrows),
        "BOMBS" => Some(Tab::Bombs),
        "ITEM" => Some(Tab::Item),
        "MISC" => Some(Tab::Misc),
        "SYMBOL" => Some(Lesson::read(class).map_or(Tab::Misc, |_| Tab::Skill)),
        "ARMOR" => Plate::read(class).map(|_| Tab::Armor),
        _ => None,
    }
}

/// Items.cs : le bruit de ce qu'on ramasse.
fn chime(class: &Class) -> &str {
    match class.kind() {
        _ if class.text("PickupSound").is_some_and(|s| !s.is_empty()) => class.text("PickupSound").unwrap_or_default(),
        "SYMBOL" => "UI_PickUp_DivineItem",
        "SHIELD" => "Pickup_Weapon_Large",
        "WEAPON" if class.text("SoundClass") == Some("Bow") => "Pickup_Weapon_Arrow",
        "WEAPON" if class.number("Height").unwrap_or(1.0) > 3.0 => "Pickup_Weapon_Long",
        "WEAPON" if class.number("MaxDamage").unwrap_or(0.0) > 15.0 => "Pickup_Weapon_Large",
        "WEAPON" | "BUNDLE" => "Pickup_Weapon_Small",
        _ => "Item_Small_Pickup",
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
            potion: potion(&class),
            mend: class.number("ArmorAmount").unwrap_or(0.0),
            plate: Plate::read(&class),
            lesson: Lesson::read(&class),
            key: class.text("KeyTag").map(str::to_string),
            note: class.text("ItemInfo").filter(|_| class.kind() == "NOTE" || (class.kind() == "SYMBOL" && Lesson::read(&class).is_none())).map(str::to_string),
            forfeit: class.text("RemoveFromInventoryOnTrigger").map(str::to_string),
            carried: class.kind() == "CARRY_ITEM" || class.flag("DropOnSwitch"),
            chime: chime(&class).to_string(),
            draw: class.text("SoundClass").map(|s| format!("Combat_Weapon_{s}_Draw")).unwrap_or_default(),
            sip: class.text("UseSound").filter(|s| !s.is_empty()).map(str::to_string),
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
            potion: None,
            mend: 0.0,
            plate: None,
            lesson: None,
            key: None,
            note: None,
            forfeit: None,
            carried: false,
            chime: String::new(),
            draw: String::new(),
            sip: None,
        }
    }

    #[cfg(test)]
    pub fn simple(name: &str, tab: Tab, max: usize) -> Ware {
        Ware { classfile: name.into(), name: name.into(), plural: format!("{name}s"), max, hands: false, ..Ware::fists(tab) }
    }
}

fn potion(class: &Class) -> Option<(Potion, f32)> {
    let kind = match class.text("PotionType")? {
        "POWER" => Potion::Power,
        "DEXTERITY" => Potion::Dexterity,
        "FULLSHIELD" => Potion::Ward,
        _ => return None,
    };
    Some((kind, class.number("PotionTime")?))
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
    /// Ce qui est en main : arme, munition ou bombe.
    weapon: usize,
    shield: usize,
    /// Dernière arme de corps à corps tenue, à reprendre ensuite.
    melee: String,
    /// Classes des pièces d'armure visibles (CurrentArmor), une par partie du corps.
    worn: [Option<String>; 4],
}

/// Un inventaire réduit aux noms de classe, pour l'enregistrer.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Pack {
    /// Classe et solidité de chaque exemplaire, sans les poings.
    pub stacks: Vec<(String, Vec<f32>)>,
    /// Classes en main ; vides : les poings.
    pub weapon: String,
    pub shield: String,
    pub melee: String,
    pub worn: Vec<String>,
}

impl Default for Inventory {
    fn default() -> Self {
        let fists = |tab| Stack { ware: Ware::fists(tab), strengths: vec![0.0] };
        Inventory { stacks: vec![fists(Tab::Weapon), fists(Tab::Shield)], weapon: 0, shield: 1, melee: String::new(), worn: Default::default() }
    }
}

impl Inventory {
    pub fn weapon(&self) -> &Stack {
        &self.stacks[self.weapon]
    }

    pub fn shield(&self) -> &Stack {
        &self.stacks[self.shield]
    }

    pub fn pack(&self) -> Pack {
        Pack {
            stacks: self.stacks.iter().filter(|s| !s.ware.hands).map(|s| (s.ware.classfile.clone(), s.strengths.clone())).collect(),
            weapon: self.weapon().ware.classfile.clone(),
            shield: self.shield().ware.classfile.clone(),
            melee: self.melee.clone(),
            worn: self.worn().map(str::to_string).collect(),
        }
    }

    /// Refait l'inventaire ; un objet dont la fiche a disparu est laissé de côté.
    pub fn unpack(pack: &Pack, load: impl Fn(&str) -> Option<Ware>) -> Inventory {
        let mut bag = Inventory::default();
        let known = pack.stacks.iter().filter(|(_, strengths)| !strengths.is_empty());
        bag.stacks.extend(known.filter_map(|(c, strengths)| Some(Stack { ware: load(c)?, strengths: strengths.clone() })));
        bag.sort();
        let tab = bag.find(&pack.weapon).map_or(Tab::Weapon, |i| bag.stacks[i].ware.tab);
        bag.melee.clone_from(&pack.melee);
        (bag.weapon, bag.shield) = (bag.locate(&pack.weapon, tab), bag.locate(&pack.shield, Tab::Shield));
        for classfile in &pack.worn {
            bag.wear(classfile);
        }
        bag
    }

    fn sort(&mut self) {
        self.stacks.sort_by(|a, b| {
            let key = |s: &Stack| (s.ware.tab, !s.ware.hands, s.ware.weight);
            key(a).cmp(&key(b)).then_with(|| a.ware.name.cmp(&b.ware.name))
        });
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
        if ware.carried && self.carried().is_some() {
            return false;
        }
        self.find(&ware.classfile).is_none_or(|i| {
            let s = &self.stacks[i];
            s.count() < ware.max || s.strengths.iter().any(|&v| v < ware.strength)
        })
    }

    /// Le rocher ou la jarre qu'il porte.
    pub fn carried(&self) -> Option<&Ware> {
        self.stacks.iter().map(|s| &s.ware).find(|w| w.carried)
    }

    /// CheckForMaxInventory avant un achat ; un bouclier identique est refusé.
    pub fn has_room(&self, ware: &Ware) -> bool {
        self.accepts(ware) && self.find(&ware.classfile).is_none_or(|i| self.stacks[i].count() < ware.max.max(1))
    }

    pub fn count(&self, classfile: &str) -> usize {
        self.find(classfile).map_or(0, |i| self.stacks[i].count())
    }

    /// MaxArmor : la somme de toutes les pièces possédées, anciennes comprises.
    pub fn max_armor(&self) -> f32 {
        self.stacks.iter().filter_map(|s| s.ware.plate.as_ref()).map(|p| p.boost).fold(0.0, |a, b| a + b)
    }

    /// Maîtrise de cette famille d'armes.
    pub fn lesson(&self, skill: Skill) -> Option<&Lesson> {
        self.stacks.iter().filter_map(|s| s.ware.lesson.as_ref()).find(|l| l.skill == skill)
    }

    /// Plus haut niveau possédé pour cette partie du corps.
    pub fn armor_level(&self, part: Part) -> u32 {
        self.stacks.iter().filter_map(|s| s.ware.plate.as_ref()).filter(|p| p.part == part).map(|p| p.level).max().unwrap_or(0)
    }

    pub fn worn(&self) -> impl Iterator<Item = &str> {
        self.worn.iter().flatten().map(String::as_str)
    }

    /// Montre cette pièce plutôt qu'une autre ; la protection ne change pas.
    pub fn wear(&mut self, classfile: &str) {
        let part = self.find(classfile).and_then(|i| self.stacks[i].ware.plate.as_ref()).map(|p| p.part);
        if let Some(part) = part {
            self.worn[part as usize] = Some(classfile.to_string());
        }
    }

    /// La clé qui lève ce sceau : sa classe et son nom.
    pub fn key(&self, tag: &str) -> Option<(String, String)> {
        self.stacks.iter().find(|s| s.ware.key.as_deref() == Some(tag)).map(|s| (s.ware.classfile.clone(), s.ware.name.clone()))
    }

    /// Retire `n` exemplaires, vendus ou consommés.
    pub fn remove(&mut self, classfile: &str, n: usize) {
        for _ in 0..n {
            if let Some(i) = self.find(classfile) {
                self.lose(i);
            }
        }
    }

    /// Ajoute `count` exemplaires neufs ; au-delà du maximum, ils remplacent les plus usés.
    pub fn add(&mut self, ware: Ware, count: usize) {
        let (weapon, shield) = (self.weapon().ware.classfile.clone(), self.shield().ware.classfile.clone());
        let held = self.current();
        if let Some(plate) = &ware.plate {
            self.worn[plate.part as usize] = Some(ware.classfile.clone());
        }
        // Une leçon remplace la précédente.
        if let Some(old) = ware.lesson.as_ref().and_then(|l| self.stacks.iter().position(|s| s.ware.lesson.as_ref().is_some_and(|o| o.skill == l.skill))) {
            self.lose(old);
        }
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
        self.sort();
        // À mains nues, on prend aussitôt en main ce que l'on ramasse. Un meilleur bouclier aussi.
        let takes = ware.carried || (weapon.is_empty() && ware.tab == Tab::Weapon);
        if takes && !ware.carried {
            self.melee.clone_from(&ware.classfile);
        }
        self.weapon = if takes { self.locate(&ware.classfile, ware.tab) } else { self.locate(&weapon, held) };
        self.shield = self.locate(if ware.tab == Tab::Shield { &ware.classfile } else { &shield }, Tab::Shield);
    }

    fn locate(&self, classfile: &str, tab: Tab) -> usize {
        self.stacks.iter().position(|s| s.ware.tab == tab && s.ware.classfile == classfile).unwrap_or_else(|| self.fists(tab))
    }

    fn fists(&self, tab: Tab) -> usize {
        self.stacks.iter().position(|s| s.ware.tab == tab && s.ware.hands).unwrap_or(0)
    }

    /// Case de l'objet en main.
    pub fn current(&self) -> Tab {
        self.weapon().ware.tab
    }

    /// Pile à montrer dans une case : celle en main, sinon la dernière arme ou la première pile.
    pub fn shown(&self, tab: Tab) -> Option<&Stack> {
        if self.current() == tab {
            return Some(self.weapon());
        }
        let first = || self.stacks.iter().find(|s| s.ware.tab == tab);
        if tab == Tab::Weapon { Some(&self.stacks[self.locate(&self.melee, tab)]) } else { first() }
    }

    /// NextInventoryType : la case voisine de celle qu'on a en main, sans les vides.
    pub fn beside(&self, back: bool) -> Option<Tab> {
        const TABS: [Tab; 4] = [Tab::Weapon, Tab::Arrows, Tab::Bombs, Tab::Item];
        let at = TABS.iter().position(|t| *t == self.current())?;
        (1..4).map(|i| TABS[(at + if back { 4 - i } else { i }) % 4]).find(|t| self.shown(*t).is_some())
    }

    /// Prend en main cette case ; si elle l'est déjà, passe à la pile suivante.
    /// Faux s'il n'y a rien d'autre.
    pub fn cycle(&mut self, tab: Tab, back: bool) -> bool {
        if tab != Tab::Shield && self.current() != tab {
            let wanted = self.shown(tab).map(|s| s.ware.classfile.clone());
            let Some(wanted) = wanted else { return false };
            self.weapon = self.locate(&wanted, tab);
            return true;
        }
        let changed = self.next(tab, back);
        if tab == Tab::Weapon {
            self.melee.clone_from(&self.stacks[self.weapon].ware.classfile);
        }
        changed
    }

    fn next(&mut self, tab: Tab, back: bool) -> bool {
        let list: Vec<usize> = (0..self.stacks.len()).filter(|&i| self.stacks[i].ware.tab == tab).collect();
        let current = if tab == Tab::Shield { &mut self.shield } else { &mut self.weapon };
        let at = list.iter().position(|i| i == current).unwrap_or(0);
        let next = list[(at + if back { list.len() - 1 } else { 1 }) % list.len()];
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
        let (in_hand, carried) = (i == self.weapon, self.stacks[i].ware.carried);
        self.stacks.remove(i);
        let shift = |at: usize| if at > i { at - 1 } else { at };
        (self.weapon, self.shield) = (shift(self.weapon), shift(self.shield));
        // La plus lourde qui reste, à défaut les poings ; plus de flèches : on reprend son arme.
        let best = |tab| self.stacks.iter().rposition(|s| s.ware.tab == tab);
        if tab == Tab::Shield {
            self.shield = best(tab).unwrap_or(0);
        } else if in_hand {
            self.weapon = match best(tab) {
                Some(other) if !carried => other,
                _ => self.locate(&self.melee, Tab::Weapon),
            };
        }
        true
    }

    /// L'objet en main est lancé : il quitte l'inventaire.
    pub fn throw_weapon(&mut self) {
        if !self.weapon().ware.hands {
            self.lose(self.weapon);
        }
    }

    /// Objet en main et sa solidité, None à mains nues.
    pub fn held(&self) -> Option<(Ware, f32)> {
        let s = self.weapon();
        (!s.ware.hands).then(|| (s.ware.clone(), s.strengths[0]))
    }

    /// Reprend une arme lancée, avec l'usure qu'elle a gardée.
    pub fn take_back(&mut self, ware: Ware, strength: f32) {
        let name = ware.classfile.clone();
        let full = ware.strength;
        self.add(ware, 1);
        if let Some(i) = self.find(&name) {
            if let Some(last) = self.stacks[i].strengths.iter_mut().rev().find(|s| **s == full) {
                *last = strength;
            }
        }
    }

    /// Prend en main ce qu'on vient de retrouver.
    pub fn wield(&mut self, classfile: &str) {
        if let Some(i) = self.find(classfile) {
            self.weapon = i;
            if self.stacks[i].ware.tab == Tab::Weapon {
                self.melee = classfile.to_string();
            }
        }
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
    fn lecons() {
        let lesson = |name: &str, skill, level| Ware { lesson: Some(Lesson { skill, level, damage: 0.1 * level as f32, charge: 0.0 }), ..ware(name, Tab::Skill, 1, 0.0, 0) };
        let mut bag = Inventory::default();
        bag.add(ware("epee", Tab::Weapon, 1, 2.0, 7), 1);
        for (name, skill, level) in [("lame1", Skill::Blade, 1), ("arc1", Skill::Bow, 1), ("lame2", Skill::Blade, 2)] {
            bag.add(lesson(name, skill, level), 1);
        }
        // La seconde leçon de lame remplace la première ; l'arme reste en main.
        assert_eq!((bag.lesson(Skill::Blade).unwrap().level, bag.lesson(Skill::Bow).unwrap().level), (2, 1));
        assert_eq!((bag.count("lame1"), bag.lesson(Skill::Axe).is_none(), bag.weapon().ware.name.as_str()), (0, true, "epee"));
    }

    #[test]
    fn armures() {
        let plate = |name: &str, part, level| Ware { plate: Some(Plate { part, level, boost: 10.0 }), ..ware(name, Tab::Armor, 1, 0.0, 0) };
        let mut bag = Inventory::default();
        bag.add(plate("tunique", Part::Torso, 1), 1);
        bag.add(plate("cuirasse", Part::Torso, 2), 1);
        bag.add(plate("casque", Part::Head, 1), 1);
        // Chaque pièce compte, la dernière se voit.
        assert_eq!((bag.max_armor(), bag.armor_level(Part::Torso), bag.armor_level(Part::Legs)), (30.0, 2, 0));
        assert_eq!(bag.worn().collect::<Vec<_>>(), ["casque", "cuirasse"]);
        bag.wear("tunique");
        assert_eq!(bag.worn().collect::<Vec<_>>(), ["casque", "tunique"]);
        assert!(!bag.accepts(&plate("casque", Part::Head, 1)) && bag.weapon().ware.hands);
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
        assert!(bag.cycle(Tab::Weapon, false) && bag.weapon().ware.hands);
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
    fn derniere_fleche() {
        let mut bag = Inventory::default();
        bag.add(ware("epee", Tab::Weapon, 1, 20.0, 7), 1);
        bag.add(ware("fleche", Tab::Arrows, 10, 1.0, 1), 2);
        assert!(!bag.cycle(Tab::Bombs, false) && bag.cycle(Tab::Arrows, false) && bag.current() == Tab::Arrows);
        assert_eq!(bag.shown(Tab::Weapon).unwrap().ware.name, "epee");
        bag.throw_weapon();
        assert_eq!(bag.weapon().count(), 1);
        bag.throw_weapon();
        // Plus de flèches : l'épée revient en main.
        assert_eq!(bag.weapon().ware.name, "epee");
        bag.take_back(ware("lance", Tab::Weapon, 5, 10.0, 8), 4.0);
        assert!(bag.cycle(Tab::Weapon, false) && bag.weapon().strengths == [4.0]);
    }

    #[test]
    fn rocher_a_bout_de_bras() {
        let mut bag = Inventory::default();
        bag.add(ware("epee", Tab::Weapon, 1, 10.0, 5), 1);
        let rock = Ware { carried: true, ..ware("rocher", Tab::Weapon, 1, 10.0, 100) };
        bag.add(rock.clone(), 1);
        // Il passe en main, et l'on n'en porte pas deux.
        assert!(bag.weapon().ware.name == "rocher" && !bag.accepts(&Ware { classfile: "jarre".into(), ..rock }));
        bag.throw_weapon();
        assert!(bag.weapon().ware.name == "epee" && bag.carried().is_none());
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
