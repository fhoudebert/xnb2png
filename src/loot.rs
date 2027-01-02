//! Butin : ce que lâchent caisses, vases et adversaires (OFunc.ItemDrop, Settings/ItemDrops.xml).
use crate::actors::{self, Fixed};
use crate::character::find;
use crate::equipment::{self, Gear};
use crate::inventory::{self, Inventory, Ware};
use crate::level::UNIT;
use crate::memory::Left;
use crate::objects;
use crate::physics::{support, Solid, Vec2, GRAVITY, STEP};
use crate::trade::Offer;
use crate::xnb::Texture;
use roxmltree::Document;
use std::collections::HashMap;
use std::fs;
use std::path::Path;

/// Force de ItemDrop (1000 x masse, pendant un pas), par axe.
const TOSS: f32 = 1000.0 * STEP;
/// Avant ce délai, une pièce ne se ramasse pas : on la voit jaillir.
const SETTLE: f32 = 0.35;
const NECTAR: &str = "Consumables/PotionHealth";
const INCENSE: &str = "Ingredients/ing-incense";

/// Ce qu'apporte un objet ramassé.
#[derive(Clone, Debug)]
pub enum Gain {
    Coins(i32),
    /// UseOnPickup : nourriture avalée sur-le-champ.
    Meal(f32),
    /// Morceau d'armure : il répare celle que l'on porte.
    Mend(f32),
    Ware(Ware, usize),
}

impl Gain {
    /// Et si le simple contact suffit (PickupOnTouch).
    pub fn load(content: &Path, classfile: &str) -> Option<(Gain, bool)> {
        let class = objects::load_class(content, &inventory::path(classfile))?;
        let gain = match (class.number("CoinAmount"), class.number("HealthAmount").filter(|_| class.flag("UseOnPickup"))) {
            (Some(n), _) if n > 0.0 => Gain::Coins(n as i32),
            (_, Some(heal)) if heal > 0.0 => Gain::Meal(heal),
            _ if class.flag("UseOnPickup") && class.number("ArmorAmount").is_some_and(|n| n > 0.0) => Gain::Mend(class.number("ArmorAmount")?),
            _ => {
                let (ware, count) = Ware::load(content, classfile)?;
                Gain::Ware(ware, count)
            }
        };
        Some((gain, class.flag("PickupOnTouch")))
    }

    pub fn accepted(&self, bag: &Inventory) -> bool {
        match self {
            Gain::Ware(ware, _) => bag.accepts(ware),
            _ => true,
        }
    }
}

struct Pick {
    objects: Vec<String>,
    /// IsNotTriggered « Village » : exclu des niveaux du village.
    not_village: bool,
    if_no_health: bool,
}

struct Table {
    chance: f32,
    picks: Vec<Pick>,
}

/// Settings/ItemDrops.xml.
#[derive(Default)]
pub struct Tables {
    tables: HashMap<String, Table>,
    /// RandomLockboxItems et RandomLockboxItems2.
    lockbox: [Vec<String>; 2],
}

impl Tables {
    pub fn parse(xml: &str) -> Option<Tables> {
        let doc = Document::parse(xml.trim_start_matches('\u{feff}')).ok()?;
        let root = doc.root_element();
        let child = |node: roxmltree::Node<'_, '_>, tag: &str| node.children().find(|n| n.has_tag_name(tag)).and_then(|n| n.text()).map(|t| t.trim().to_string());
        let strings = |node: Option<roxmltree::Node<'_, '_>>| -> Vec<String> {
            node.into_iter().flat_map(|n| n.children()).filter(|n| n.has_tag_name("string")).filter_map(|n| n.text()).map(|t| inventory::path(t.trim())).collect()
        };
        let list = |tag: &str| strings(root.children().find(|n| n.has_tag_name(tag)));
        let mut tables = HashMap::new();
        for c in root.descendants().filter(|n| n.has_tag_name("DropCollection")) {
            if child(c, "Multiplayer").as_deref() == Some("true") {
                continue;
            }
            let picks = c.descendants().filter(|n| n.has_tag_name("ItemDrop")).map(|d| Pick {
                objects: strings(d.children().find(|n| n.has_tag_name("Objects"))),
                // « Village !x » : permis une fois la quête x faite ; on la tient pour faite.
                not_village: child(d, "IsNotTriggered").as_deref() == Some("Village"),
                if_no_health: child(d, "IfNoHealthPotions").as_deref() == Some("true"),
            });
            let chance = child(c, "DropPercentage").and_then(|t| t.parse().ok()).unwrap_or(1.0);
            tables.insert(child(c, "Name")?, Table { chance, picks: picks.collect() });
        }
        Some(Tables { tables, lockbox: [list("RandomLockboxItems"), list("RandomLockboxItems2")] })
    }

    pub fn load(content: &Path) -> Tables {
        find(content, "Settings/ItemDrops.xml").and_then(|p| fs::read_to_string(p).ok()).and_then(|xml| Tables::parse(&xml)).unwrap_or_default()
    }

    fn all(&self, name: &str) -> impl Iterator<Item = &String> {
        self.tables.get(name).into_iter().flat_map(|t| &t.picks).flat_map(|p| &p.objects)
    }

    /// OFunc.ItemDrop : un tirage. Sans nectar ni encens, on avance jusqu'à un lot qui en donne.
    fn draw(&self, name: &str, rate: f32, village: bool, needy: bool, dice: &mut Dice) -> &[String] {
        let Some(table) = self.tables.get(name).filter(|t| !t.picks.is_empty()) else { return &[] };
        // ItemSpawnTypeDropRate, s'il est défini, remplace DropPercentage.
        if dice.roll() >= if rate < 1.0 { rate } else { table.chance } {
            return &[];
        }
        let start = dice.below(table.picks.len());
        let open: Vec<&Pick> = (0..table.picks.len()).map(|i| &table.picks[(start + i) % table.picks.len()]).filter(|p| !(village && p.not_village)).collect();
        let chosen = open.iter().find(|p| needy && p.if_no_health).or_else(|| if needy { open.last() } else { open.first() });
        chosen.map_or(&[], |p| &p.objects)
    }
}

/// Tirages (xorshift) : rejouables quand la graine est fixée.
pub struct Dice(u64);

impl Dice {
    pub fn new(seed: u64) -> Self {
        Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    /// De 0 inclus à 1 exclu.
    pub fn roll(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1_u64 << 24) as f32
    }

    pub fn below(&mut self, n: usize) -> usize {
        ((self.roll() * n as f32) as usize).min(n.saturating_sub(1))
    }

    fn spread(&mut self) -> f32 {
        self.roll() * 2.0 - 1.0
    }
}

/// Ce qui vient d'être brisé ou tué, et ce qu'il peut lâcher.
#[derive(Clone, Default, Debug)]
pub struct Spill {
    pub at: Vec2,
    /// ItemSpawnType et ItemSpawnTypeDropRate.
    pub table: Option<String>,
    pub rate: f32,
    /// Contenu fixé par le niveau : il remplace le tirage.
    pub contents: Vec<String>,
    /// Lâché dans tous les cas (ItemDrop de la classe, arme du mort).
    pub always: Vec<String>,
}

/// Hauteur au-dessus du sol d'où l'on peut encore atteindre un symbole suspendu.
const HANG: f32 = 14.0;

struct Kind {
    name: String,
    gain: Gain,
    touch: bool,
    /// Static : un symbole divin reste suspendu où il paraît, si le sol est assez proche.
    hangs: bool,
    image: Gear,
    color: [f32; 4],
}

struct Drop {
    kind: String,
    position: Vec2,
    velocity: Vec2,
    rotation: f32,
    resting: bool,
    age: f32,
    /// Solidité d'une arme déjà entamée.
    strength: Option<f32>,
}

pub struct Loot {
    tables: Tables,
    kinds: HashMap<String, Kind>,
    drops: Vec<Drop>,
    dice: Dice,
    village: bool,
}

impl Loot {
    /// `spills` : tout ce qui peut lâcher quelque chose dans ce niveau ; les images sont lues d'avance.
    pub fn load(content: &Path, level: &str, spills: &[Spill], color: [f32; 4], textures: &mut Vec<Texture>, seed: u64) -> Loot {
        let tables = Tables::load(content);
        let mut kinds = HashMap::new();
        let drawn = spills.iter().filter_map(|s| s.table.as_ref()).flat_map(|t| tables.all(t));
        for name in spills.iter().flat_map(|s| s.contents.iter().chain(&s.always)).chain(drawn) {
            let name = inventory::path(name);
            if kinds.contains_key(&name) {
                continue;
            }
            // Ce qui ne se ramasse pas encore n'est pas lâché.
            let Some((gain, touch)) = Gain::load(content, &name) else { continue };
            let Some(class) = objects::load_class(content, &name) else { continue };
            let texture = class.text("OutOfHandTexture").or(class.text("Texture"));
            let Some(image) = texture.and_then(|t| equipment::gear(content, t, textures)) else { continue };
            let color = if class.kind() == "WEAPON" || class.kind() == "SHIELD" { color } else { [1.0; 4] };
            kinds.insert(name.clone(), Kind { name: class.text("Displayname").unwrap_or(&name).to_string(), gain, touch, hangs: class.kind() == "SYMBOL" && class.flag("Static"), image, color });
        }
        Loot { tables, kinds, drops: vec![], dice: Dice::new(seed), village: level.to_lowercase().starts_with("village") }
    }

    /// Répand ce que donne `spill`.
    pub fn spill(&mut self, spill: &Spill, bag: &Inventory) {
        let needy = bag.count(NECTAR) == 0 && bag.count(INCENSE) < 2;
        let mut names = spill.always.clone();
        match &spill.table {
            _ if !spill.contents.is_empty() => names.extend(spill.contents.iter().cloned()),
            Some(table) => names.extend(self.tables.draw(table, spill.rate, self.village, needy, &mut self.dice).iter().cloned()),
            None => {}
        }
        for name in names.iter().map(|n| inventory::path(n)).filter(|n| self.kinds.contains_key(n)) {
            let velocity = (self.dice.spread() * TOSS, self.dice.spread() * TOSS - 4.0);
            self.drops.push(Drop { kind: name, position: spill.at, velocity, rotation: 0.0, resting: false, age: 0.0, strength: None });
        }
    }

    /// Repose ce qu'on avait laissé.
    pub fn restore(&mut self, left: &[Left]) {
        for l in left.iter().filter(|l| !l.armed && self.kinds.contains_key(&l.classfile)) {
            self.drops.push(Drop { kind: l.classfile.clone(), position: l.position, velocity: (0.0, 0.0), rotation: l.rotation, resting: l.resting, age: SETTLE, strength: l.strength });
        }
    }

    pub fn left(&self) -> impl Iterator<Item = Left> + '_ {
        self.drops.iter().map(|d| Left { classfile: d.kind.clone(), position: d.position, strength: d.strength, rotation: d.rotation, resting: d.resting, armed: false })
    }

    /// Contenu d'un coffre que le niveau laisse au hasard (LockboxInteract).
    /// `armors` : les prochaines pièces d'armure, une fois sur deux au village près, où il n'y a que cela.
    pub fn lockbox(&mut self, armors: &[Offer]) -> Vec<String> {
        let (village, dice) = (self.village, &mut self.dice);
        let plate = (!armors.is_empty() && (village || dice.roll() < 0.5)).then(|| armors[dice.below(armors.len())].classfile.clone());
        if village {
            return plate.into_iter().collect();
        }
        let drawn = self.tables.lockbox.iter().filter(|l| !l.is_empty()).map(|l| l[dice.below(l.len())].clone());
        plate.into_iter().chain(drawn).collect()
    }

    /// Un pas : chute, puis ramassage de ce que touche le joueur (centre et taille de son corps).
    pub fn update(&mut self, solids: &[Solid], player: Option<(Vec2, Vec2)>) -> Vec<Gain> {
        let kinds = &self.kinds;
        for d in &mut self.drops {
            d.age += STEP;
            let half = kinds[&d.kind].thickness() / 2.0;
            if kinds[&d.kind].hangs && !d.resting && support(solids, d.position.0, d.position.1, d.position.1 + HANG).is_some() {
                d.velocity = (0.0, 0.0);
                continue;
            }
            if d.resting {
                // Posé sur un sol qui bouge, il le suit.
                let under = (d.position.0, d.position.1 + half + 0.2);
                if let Some(s) = solids.iter().find(|s| s.motion != (0.0, 0.0) && s.shape.contains(under)) {
                    d.position = (d.position.0 + s.motion.0, d.position.1 + s.motion.1);
                }
                continue;
            }
            d.velocity.1 += GRAVITY * STEP;
            let (dx, dy) = (d.velocity.0 * STEP, d.velocity.1 * STEP);
            let ahead = (d.position.0 + dx, d.position.1);
            if solids.iter().any(|s| s.opaque() && s.shape.crossed(d.position, ahead)) {
                d.velocity.0 *= -0.3;
            } else {
                d.position.0 += dx;
            }
            d.rotation += d.velocity.0 * 0.15 * STEP;
            let feet = d.position.1 + half;
            if dy < 0.0 {
                let above = (d.position.0, d.position.1 + dy);
                if solids.iter().any(|s| s.opaque() && s.shape.crossed(d.position, above)) {
                    d.velocity.1 = 0.0;
                } else {
                    d.position.1 += dy;
                }
            } else if let Some(floor) = support(solids, d.position.0, d.position.1, feet + dy) {
                d.position.1 = floor - half;
                // Un petit rebond, puis il se couche.
                d.resting = d.velocity.1 < 12.0;
                d.velocity = (d.velocity.0 * 0.5, -d.velocity.1 * 0.3);
                if d.resting {
                    d.rotation = if kinds[&d.kind].long() { std::f32::consts::FRAC_PI_2 } else { 0.0 };
                }
            } else {
                d.position.1 += dy;
            }
        }
        let mut gains = Vec::new();
        self.drops.retain(|d| {
            let kind = &kinds[&d.kind];
            let taken = kind.touch && d.age > SETTLE && player.is_some_and(|(at, size)| within(d.position, at, size, 0.5));
            if taken {
                gains.push(kind.gain.clone());
            }
            // Tombé hors du niveau.
            !taken && d.velocity.1 < 300.0
        });
        gains
    }

    pub fn draw(&self) -> Vec<Fixed> {
        self.drops.iter().map(|d| {
            let kind = &self.kinds[&d.kind];
            actors::sprite(kind.image, (d.position.0 * UNIT, d.position.1 * UNIT), d.rotation, kind.color)
        }).collect()
    }

    fn reach(&self, player: Vec2, size: Vec2, bag: &Inventory) -> Option<usize> {
        self.drops.iter().position(|d| within(d.position, player, size, 1.0) && self.kinds[&d.kind].gain.accepted(bag))
    }

    /// Ce que la touche d'action prendrait : nom et point au-dessus (pixels).
    pub fn within(&self, player: Vec2, size: Vec2, bag: &Inventory) -> Option<(String, (f32, f32))> {
        let d = &self.drops[self.reach(player, size, bag)?];
        let kind = &self.kinds[&d.kind];
        Some((kind.name.clone(), (d.position.0 * UNIT, (d.position.1 - kind.thickness() / 2.0) * UNIT)))
    }

    pub fn take(&mut self, player: Vec2, size: Vec2, bag: &Inventory) -> Option<(String, Gain, Option<f32>)> {
        let d = self.drops.remove(self.reach(player, size, bag)?);
        let kind = &self.kinds[&d.kind];
        Some((kind.name.clone(), kind.gain.clone(), d.strength))
    }
}

impl Kind {
    /// Lance, épée, arc : l'image est debout, l'objet se couche.
    fn long(&self) -> bool {
        self.image.size.1 > self.image.size.0 * 2.0
    }

    /// Hauteur une fois posé, en unités.
    fn thickness(&self) -> f32 {
        (if self.long() { self.image.size.0 } else { self.image.size.1 }) / UNIT
    }
}

fn within(at: Vec2, player: Vec2, size: Vec2, margin: f32) -> bool {
    (at.0 - player.0).abs() < size.0 / 2.0 + margin && (at.1 - player.1).abs() < size.1 / 2.0 + margin
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = "<S><RandomLockboxItems><string>a\\b</string></RandomLockboxItems><C>
        <DropCollection><Name>N</Name><DropPercentage>1</DropPercentage><Drops>
          <ItemDrop><IsNotTriggered>Village</IsNotTriggered><Objects><string>x\\epee</string></Objects></ItemDrop>
          <ItemDrop><Objects><string>x\\encens</string></Objects><IfNoHealthPotions>true</IfNoHealthPotions></ItemDrop>
          <ItemDrop><Objects><string>x\\or</string><string>x\\or</string></Objects></ItemDrop></Drops></DropCollection>
        <DropCollection><Name>N</Name><Multiplayer>true</Multiplayer><Drops/></DropCollection></C></S>";

    #[test]
    fn tirage() {
        let t = Tables::parse(XML).unwrap();
        let mut dice = Dice::new(1);
        assert_eq!(t.lockbox[0], ["a/b"]);
        for _ in 0..50 {
            assert_eq!(t.draw("N", 1.0, false, true, &mut dice), ["x/encens"]);
            assert_ne!(t.draw("N", 1.0, true, false, &mut dice), ["x/epee"]);
            assert!(t.draw("N", 0.0, false, false, &mut dice).is_empty());
        }
        let all: std::collections::HashSet<String> = (0..50).filter_map(|_| t.draw("N", 1.0, false, false, &mut dice).first().cloned()).collect();
        assert_eq!(all.len(), 3);
    }
}
