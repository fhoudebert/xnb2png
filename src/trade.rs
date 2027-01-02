//! Boutiques, vente et fabrication (UpdateItemBuy et DrawItemInfo d'ApotheonGame.cs, CraftScreen.cs).
use crate::character::find;
use crate::inventory::{self, Inventory, Plate, Skill, Ware};
use crate::langue::phrase;
use crate::objects::{self, Class};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

/// Objets vendus ou fabriqués dans le jeu, mais dont l'effet n'est pas encore porté.
const UNPORTED: [&str; 7] = [
    "Weapons/rare-summon-wolf", "Weapons/rare-summon-hawk", "Weapons/rare-summon-avenger", "Consumables/PotionSunlight", "Consumables/PotionInvisible",
    "Consumables/PotionFly", "Consumables/DionysusWine",
];
/// Recettes visibles à la fois (CraftScreen).
const ROWS: usize = 10;
/// AIDialog : neuf objets au plus proposés à la vente.
const SALES: usize = 9;

pub fn unported(classfile: &str) -> bool {
    UNPORTED.iter().any(|u| u.eq_ignore_ascii_case(classfile))
}

/// Tout ce qu'une boutique doit savoir d'une classe d'objet.
#[derive(Clone, Debug)]
pub struct Article {
    /// Ce qui entre dans l'inventaire, et en quel nombre : un fagot donne cinq flèches.
    pub ware: Ware,
    pub count: usize,
    pub name: String,
    pub plural: String,
    pub icon: String,
    pub recipe_icon: String,
    pub price: i32,
    pub recipe_price: i32,
    /// Ce qu'en donne un marchand ; None s'il n'en veut pas.
    pub resale: Option<i32>,
    /// Classe et nombre de chaque ingrédient.
    pub needs: Vec<(String, usize)>,
    /// Texte de DrawItemInfo : description, puis une ligne par qualité, phrase et valeurs.
    pub info: String,
    pub facts: Vec<Fact>,
    /// Famille d'armes, dont la maîtrise s'affiche à côté des dégâts.
    pub skill: Option<Skill>,
    pub unported: bool,
}

impl Article {
    fn load(content: &Path, classfile: &str) -> Option<Article> {
        let classfile = inventory::path(classfile);
        let class = objects::load_class(content, &classfile)?;
        let (ware, count) = Ware::load(content, &classfile)?;
        let ammo = class.text("AmmoClassfile").and_then(|c| objects::load_class(content, &inventory::path(c)));
        let n = |name: &str| class.number(name).unwrap_or(0.0) as i32;
        let price = match &ware.plate {
            Some(plate) if n("Price") == 0 => plate_price(plate),
            _ if n("Price") == 0 => ware.lesson.as_ref().map_or(0, |l| lesson_price(l.level)),
            _ => n("Price"),
        };
        // Classes.cs : une recette sans prix vaut deux fois l'objet.
        let recipe_price = if n("RecipePrice") > 0 { n("RecipePrice") } else { price * 2 };
        let resale = (price >= 3 && ware.plate.is_none() && ware.lesson.is_none() && !class.flag("NoSell") && !class.flag("NoWeapon")).then(|| if n("SellPrice") > 0 { n("SellPrice") } else { price / 2 });
        let name = class.text("Displayname").unwrap_or(&classfile).to_string();
        let icon = class.text("HudTextureName").unwrap_or("").to_string();
        Some(Article {
            skill: Skill::read(ammo.as_ref().unwrap_or(&class)).filter(|_| ware.lesson.is_none()),
            facts: facts(ammo.as_ref().unwrap_or(&class)),
            info: class.text("ItemInfo").unwrap_or("").replace("\\n", "\n"),
            plural: class.text("DisplaynamePlural").map_or_else(|| format!("{name}s"), str::to_string),
            name,
            recipe_icon: class.text("HudTextureNameRecipe").map_or_else(|| icon.clone(), str::to_string),
            icon,
            price,
            recipe_price,
            resale,
            needs: class.needs.iter().map(|(name, n)| (format!("Ingredients/{name}"), *n)).collect(),
            unported: unported(&classfile),
            ware,
            count,
        })
    }
}

/// Classes.cs : le prix d'une pièce d'armure vient de son niveau.
fn plate_price(plate: &Plate) -> i32 {
    let level = plate.level as f32;
    (if plate.level == 1 { plate.boost } else { level * level * plate.boost * 0.6 }) as i32
}

fn lesson_price(level: u32) -> i32 {
    [0, 75, 150, 300, 600].get(level as usize).copied().unwrap_or(600)
}

/// Une qualité : la phrase à trous, et ce qui les remplit.
pub type Fact = (&'static str, Vec<String>);
pub const DAMAGE: &str = "-{} damage";

/// Qualités de DrawItemInfo, dans le même ordre.
fn facts(class: &Class) -> Vec<Fact> {
    let n = |name: &str| class.number(name).unwrap_or(0.0);
    let mut out: Vec<Fact> = Vec::new();
    let mut tell = |pattern, value: f32| out.push((pattern, vec![value.to_string()]));
    if n("PotionTime") > 0.0 {
        tell("-Lasts for {} seconds.", n("PotionTime"));
    }
    if n("ArmorAmount") > 0.0 {
        tell("-Repairs {} armour.", n("ArmorAmount"));
    }
    if n("HealthAmount") > 0.0 {
        tell("-Restores {} health.", n("HealthAmount"));
    }
    if n("MaxDamage") > 1.0 {
        tell(DAMAGE, n("MaxDamage"));
    }
    let max = n("MaxInventory");
    if max > 1.0 && max < 99.0 {
        tell("-{} max", max);
    }
    if let (Some(part), true) = (class.text("ArmorType"), n("ArmorLevel") > 0.0) {
        out.push(("-{} Level {}", vec![format!("{}{}", &part[..1], part[1..].to_lowercase()), n("ArmorLevel").to_string()]));
    }
    if n("ArmorStatBoost") > 0.0 {
        out.push(("-Armour: +{}", vec![n("ArmorStatBoost").to_string()]));
    }
    out
}

/// Ce qui progresse par niveaux chez un marchand spécialisé.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Line {
    Armor,
    Skill,
}

impl Line {
    fn folder(self) -> &'static str {
        match self {
            Line::Armor => "Armor",
            Line::Skill => "WeaponUpgrades",
        }
    }
}

/// Classes d'un dossier de Content/GameObjects.
pub fn classes(content: &Path, folder: &str) -> Vec<String> {
    let files = find(content, &format!("GameObjects/{folder}")).and_then(|dir| fs::read_dir(dir).ok()).into_iter().flatten().flatten();
    files.map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "xml")).filter_map(|p| Some(format!("{folder}/{}", p.file_stem()?.to_str()?))).collect()
}

/// Articles déjà lus. None : la classe ne se porte pas (clés, symboles...).
#[derive(Default)]
pub struct Catalog {
    known: HashMap<String, Option<Article>>,
}

impl Catalog {
    /// Lit la classe et celles de ses ingrédients.
    pub fn learn(&mut self, content: &Path, classfile: &str) -> bool {
        let classfile = inventory::path(classfile);
        if !self.known.contains_key(&classfile) {
            let article = Article::load(content, &classfile);
            let needs: Vec<String> = article.iter().flat_map(|a| a.needs.iter().map(|n| n.0.clone())).collect();
            self.known.insert(classfile.clone(), article);
            for need in needs {
                self.learn(content, &need);
            }
        }
        self.get(&classfile).is_some()
    }

    /// Lit toutes les classes d'une progression.
    pub fn learn_line(&mut self, content: &Path, line: Line) {
        for name in classes(content, line.folder()) {
            self.learn(content, &name);
        }
    }

    /// GetArmorList et RefreshWeaponUpgradeBuy : pour chaque partie du corps ou famille d'armes,
    /// la prochaine étape, jusqu'au niveau `most`.
    pub fn next(&self, line: Line, bag: &Inventory, most: u32) -> Vec<Offer> {
        // (article, branche, niveau, niveau déjà atteint)
        let step = |a: &'_ Article| match line {
            Line::Armor => a.ware.plate.as_ref().map(|p| (p.part as usize, p.level, bag.armor_level(p.part))),
            Line::Skill => a.ware.lesson.as_ref().map(|l| (l.skill as usize, l.level, bag.lesson(l.skill).map_or(0, |o| o.level))),
        };
        let steps = self.known.values().flatten().filter_map(|a| Some((a, step(a)?)));
        let open: Vec<(&Article, usize, u32)> = steps.filter(|(_, (_, level, had))| level > had && *level <= most).map(|(a, (branch, level, _))| (a, branch, level)).collect();
        let mut next: Vec<&(&Article, usize, u32)> = open.iter().filter(|(_, b, l)| !open.iter().any(|(_, c, m)| c == b && m < l)).collect();
        next.sort_by_key(|(_, branch, _)| *branch);
        next.into_iter().map(|(a, ..)| Offer { classfile: a.ware.classfile.clone(), amount: Some(1), recipe: false }).collect()
    }

    pub fn get(&self, classfile: &str) -> Option<&Article> {
        self.known.get(classfile)?.as_ref()
    }
}

/// ItemBuy : ce que propose un marchand. `amount` None : stock illimité.
#[derive(Clone, PartialEq, Debug)]
pub struct Offer {
    pub classfile: String,
    pub amount: Option<usize>,
    pub recipe: bool,
}

/// Ce que le joueur garde en plus de son sac.
#[derive(Clone, Debug)]
pub struct Purse {
    pub coins: i32,
    /// FoundRecipes, dans l'ordre où elles ont été apprises.
    pub recipes: Vec<String>,
}

impl Default for Purse {
    /// Comme une partie commencée après le village : on sait faire le nectar.
    fn default() -> Self {
        Purse { coins: 0, recipes: vec!["Consumables/PotionHealth".to_string()] }
    }
}

impl Purse {
    pub fn knows(&self, classfile: &str) -> bool {
        self.recipes.iter().any(|r| r.eq_ignore_ascii_case(classfile))
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Desk {
    Buy,
    Sell,
    Craft,
    /// Coffre ouvert : on prend sans payer.
    Chest,
    /// Pièces d'armure possédées : on choisit celles qui se voient.
    Wear,
    /// Cadeaux d'un personnage.
    Gift,
    /// Billets ramassés : on les relit.
    Journal,
    /// Stèle, de rang `owner` : on la lit, puis on la referme.
    Stele,
}

/// Liste ouverte à l'écran : le joueur y choisit au lieu de bouger.
pub struct Panel {
    pub desk: Desk,
    pub offers: Vec<Offer>,
    pub at: usize,
    /// Première ligne visible.
    pub top: usize,
    /// Marchand ou coffre concerné, pour lui rendre son stock.
    pub owner: usize,
    /// Dernière ligne achetée, qui s'éclaire un instant.
    pub flash: f32,
}

/// Issue d'un choix : le texte à montrer, et s'il a changé le sac.
pub struct Deal {
    pub text: String,
    pub done: bool,
}

fn refused(text: String) -> Deal {
    Deal { text, done: false }
}

impl Panel {
    pub fn new(desk: Desk, offers: Vec<Offer>, owner: usize) -> Self {
        Panel { desk, offers, at: 0, top: 0, owner, flash: 0.0 }
    }

    pub fn craft(purse: &Purse) -> Self {
        let offers = purse.recipes.iter().map(|r| Offer { classfile: r.clone(), amount: None, recipe: false }).collect();
        Panel::new(Desk::Craft, offers, 0)
    }

    /// Le carnet : billets et lettres.
    pub fn journal(bag: &Inventory) -> Self {
        let notes = bag.stacks.iter().filter(|s| s.ware.note.is_some());
        Panel::new(Desk::Journal, notes.map(|s| Offer { classfile: s.ware.classfile.clone(), amount: None, recipe: false }).collect(), 0)
    }

    pub fn wardrobe(bag: &Inventory) -> Self {
        let mut owned: Vec<(&Plate, &Ware)> = bag.stacks.iter().filter_map(|s| Some((s.ware.plate.as_ref()?, &s.ware))).collect();
        owned.sort_by_key(|(p, _)| (p.part as usize, p.level));
        Panel::new(Desk::Wear, owned.into_iter().map(|(_, w)| Offer { classfile: w.classfile.clone(), amount: None, recipe: false }).collect(), 0)
    }

    /// Ce que le joueur peut vendre, du plus cher au moins cher.
    pub fn sell(bag: &Inventory, catalog: &Catalog, owner: usize) -> Self {
        let sold = bag.stacks.iter().filter(|s| catalog.get(&s.ware.classfile).is_some_and(|a| a.resale.is_some()));
        let mut offers: Vec<Offer> = sold.take(SALES).map(|s| Offer { classfile: s.ware.classfile.clone(), amount: Some(s.count()), recipe: false }).collect();
        offers.sort_by_key(|o| -catalog.get(&o.classfile).map_or(0, |a| a.price));
        Panel::new(Desk::Sell, offers, owner)
    }

    pub fn rows(&self) -> std::ops::Range<usize> {
        self.top..(self.top + ROWS).min(self.offers.len())
    }

    pub fn select(&mut self, at: usize) {
        self.at = at.min(self.offers.len().saturating_sub(1));
        self.top = self.top.clamp((self.at + 1).saturating_sub(ROWS), self.at);
    }

    /// Ligne suivante ou précédente, en boucle.
    pub fn step(&mut self, by: i32) {
        if !self.offers.is_empty() {
            self.select((self.at as i32 + by).rem_euclid(self.offers.len() as i32) as usize);
        }
    }

    /// Prix affiché d'une ligne ; None quand rien ne se paie.
    pub fn price(&self, offer: &Offer, catalog: &Catalog) -> Option<i32> {
        let article = catalog.get(&offer.classfile)?;
        match self.desk {
            Desk::Buy if offer.recipe => Some(article.recipe_price),
            Desk::Buy => Some(article.price),
            Desk::Sell => article.resale,
            Desk::Craft | Desk::Chest | Desk::Gift | Desk::Wear | Desk::Journal | Desk::Stele => None,
        }
    }

    /// Cette ligne peut-elle être choisie ? Sinon elle est grisée.
    pub fn open(&self, offer: &Offer, catalog: &Catalog, bag: &Inventory, purse: &Purse) -> bool {
        let Some(article) = catalog.get(&offer.classfile) else { return false };
        match self.desk {
            Desk::Buy => !article.unported && self.price(offer, catalog).is_some_and(|p| p <= purse.coins),
            Desk::Craft => !article.unported && article.needs.iter().all(|(name, n)| bag.count(name) >= *n),
            Desk::Sell | Desk::Chest | Desk::Gift | Desk::Journal | Desk::Stele => true,
            Desk::Wear => bag.worn().any(|w| w == offer.classfile),
        }
    }

    /// Choisit la ligne courante : achat, vente, fabrication ou prise dans un coffre.
    pub fn choose(&mut self, catalog: &Catalog, bag: &mut Inventory, purse: &mut Purse) -> Option<Deal> {
        let offer = self.offers.get(self.at)?.clone();
        let article = catalog.get(&offer.classfile)?;
        let price = self.price(&offer, catalog).unwrap_or(0);
        if article.unported && !matches!(self.desk, Desk::Sell | Desk::Gift) {
            return Some(refused(phrase("{}: effect not ported yet", &[&article.name])));
        }
        if self.desk == Desk::Journal {
            return None;
        }
        if self.desk == Desk::Wear {
            bag.wear(&offer.classfile);
            return Some(Deal { text: article.name.clone(), done: true });
        }
        if self.desk != Desk::Sell && !offer.recipe && !bag.has_room(&article.ware) {
            return Some(refused(phrase("Max {} {}", &[&article.ware.max.max(1).to_string(), &article.ware.plural])));
        }
        let text = match self.desk {
            Desk::Wear | Desk::Journal | Desk::Stele => String::new(),
            Desk::Sell => {
                bag.remove(&offer.classfile, 1);
                purse.coins += price;
                phrase("+{} coins", &[&price.to_string()])
            }
            Desk::Craft => {
                if article.needs.iter().any(|(name, n)| bag.count(name) < *n) {
                    return Some(refused(phrase("You do not have the ingredients to craft {}", &[&article.name])));
                }
                for (name, n) in &article.needs {
                    bag.remove(name, *n);
                }
                bag.add(article.ware.clone(), article.count);
                phrase("Crafted {}", &[&article.name])
            }
            Desk::Buy if price > purse.coins => {
                let what = if offer.recipe { phrase("{} Recipe", &[&article.name]) } else { article.name.clone() };
                return Some(refused(phrase("{} coins needed to buy {}", &[&price.to_string(), &what])));
            }
            Desk::Buy | Desk::Chest | Desk::Gift => {
                purse.coins -= price;
                if offer.recipe {
                    if !purse.knows(&offer.classfile) {
                        purse.recipes.push(offer.classfile.clone());
                    }
                    phrase("New Recipe - {}", &[&article.name])
                } else {
                    bag.add(article.ware.clone(), article.count);
                    article.name.clone()
                }
            }
        };
        self.flash = 0.5;
        if let Some(amount) = &mut self.offers[self.at].amount {
            *amount -= 1;
            if *amount == 0 {
                self.offers.remove(self.at);
                self.flash = 0.0;
                self.select(self.at);
            }
        }
        Some(Deal { text, done: true })
    }
}

/// Ce que propose un marchand : sans les recettes déjà sues ni ce qui ne se porte pas.
pub fn stock(offers: &[Offer], catalog: &Catalog, purse: &Purse) -> Vec<Offer> {
    offers.iter().filter(|o| catalog.get(&o.classfile).is_some() && !(o.recipe && purse.knows(&o.classfile))).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::{Part, Tab};

    fn article(name: &str, tab: Tab, max: usize, price: i32, needs: &[(&str, usize)]) -> Article {
        let ware = Ware::simple(name, tab, max);
        Article {
            ware,
            count: 1,
            name: name.into(),
            plural: format!("{name}s"),
            icon: String::new(),
            recipe_icon: String::new(),
            price,
            recipe_price: price * 2,
            resale: (price >= 3).then_some(price / 2),
            needs: needs.iter().map(|(n, c)| (n.to_string(), *c)).collect(),
            info: String::new(),
            facts: vec![],
            skill: None,
            unported: false,
        }
    }

    fn catalog() -> Catalog {
        let known = [article("bombe", Tab::Bombs, 2, 30, &[("encens", 1), ("huile", 2)]), article("encens", Tab::Misc, 10, 0, &[]), article("huile", Tab::Misc, 10, 0, &[])];
        Catalog { known: known.into_iter().map(|a| (a.name.clone(), Some(a))).collect() }
    }

    fn offer(name: &str, amount: Option<usize>, recipe: bool) -> Offer {
        Offer { classfile: name.into(), amount, recipe }
    }

    #[test]
    fn achat_et_vente() {
        let (catalog, mut bag, mut purse) = (catalog(), Inventory::default(), Purse { coins: 130, recipes: vec![] });
        let mut shop = Panel::new(Desk::Buy, vec![offer("bombe", None, false), offer("bombe", Some(1), true)], 0);
        for left in [100, 70] {
            assert!(shop.choose(&catalog, &mut bag, &mut purse).unwrap().done);
            assert_eq!(purse.coins, left);
        }
        // Deux au plus : le troisième achat est refusé et ne coûte rien.
        assert!(!shop.choose(&catalog, &mut bag, &mut purse).unwrap().done);
        assert_eq!((purse.coins, bag.count("bombe")), (70, 2));
        shop.step(1);
        assert!(shop.choose(&catalog, &mut bag, &mut purse).unwrap().done);
        assert_eq!((purse.coins, purse.knows("bombe"), shop.offers.len()), (10, true, 1));
        assert!(stock(&[offer("bombe", Some(1), true)], &catalog, &purse).is_empty());

        let mut sale = Panel::sell(&bag, &catalog, 0);
        assert!(sale.choose(&catalog, &mut bag, &mut purse).unwrap().done && sale.choose(&catalog, &mut bag, &mut purse).unwrap().done);
        assert_eq!((purse.coins, bag.count("bombe"), sale.offers.len()), (40, 0, 0));
        assert!(sale.choose(&catalog, &mut bag, &mut purse).is_none());
    }

    #[test]
    fn fabrication() {
        let (catalog, mut bag) = (catalog(), Inventory::default());
        let mut purse = Purse { coins: 0, recipes: vec!["bombe".into()] };
        bag.add(Ware::simple("encens", Tab::Misc, 10), 2);
        bag.add(Ware::simple("huile", Tab::Misc, 10), 3);
        let mut bench = Panel::craft(&purse);
        assert!(bench.choose(&catalog, &mut bag, &mut purse).unwrap().done);
        assert_eq!((bag.count("bombe"), bag.count("encens"), bag.count("huile")), (1, 1, 1));
        // Il manque une huile : rien n'est consommé.
        assert!(!bench.choose(&catalog, &mut bag, &mut purse).unwrap().done);
        assert_eq!((bag.count("encens"), bag.count("huile")), (1, 1));
    }

    #[test]
    fn prochaines_armures() {
        let plate = |name: &str, part, level| {
            let mut a = article(name, Tab::Armor, 1, 0, &[]);
            a.ware.plate = Some(Plate { part, level, boost: 10.0 });
            (name.to_string(), Some(a))
        };
        let known = [plate("t1", Part::Torso, 1), plate("t2", Part::Torso, 2), plate("t5", Part::Torso, 5), plate("h1", Part::Head, 1), plate("rare", Part::Head, 0)];
        let (catalog, mut bag) = (Catalog { known: known.into_iter().collect() }, Inventory::default());
        let names = |bag: &Inventory| catalog.next(Line::Armor, bag, 4).into_iter().map(|o| o.classfile).collect::<Vec<_>>();
        assert_eq!(names(&bag), ["h1", "t1"]);
        for name in ["t1", "rare"] {
            bag.add(catalog.get(name).unwrap().ware.clone(), 1);
        }
        assert_eq!(names(&bag), ["h1", "t2"]);
        bag.add(catalog.get("t2").unwrap().ware.clone(), 1);
        // Le niveau 5 dépasse ce que vend ce marchand.
        assert_eq!(names(&bag), ["h1"]);
        assert_eq!([1, 2, 8].map(|level| plate_price(&Plate { part: Part::Torso, level, boost: 10.0 })), [10, 24, 384]);
    }

    #[test]
    fn liste_qui_defile() {
        let mut p = Panel::new(Desk::Craft, (0..12).map(|i| offer(&i.to_string(), None, false)).collect(), 0);
        p.step(-1);
        assert_eq!((p.at, p.rows()), (11, 2..12));
        p.step(1);
        assert_eq!((p.at, p.rows()), (0, 0..10));
    }
}
