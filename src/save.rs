//! Parties enregistrées : ce que le joueur garde, l'état des niveaux, et leur fichier texte (SavedGame).
//! Une ligne par fait, champs séparés par des tabulations ; « fin » clôt le fichier.
use crate::inventory::{Inventory, Pack, Ware};
use crate::memory::{Left, Memory, Person};
use crate::physics::Vec2;
use crate::story::Saga;
use crate::trade::{Offer, Purse};
use std::collections::{BTreeSet, HashMap};
use std::error::Error;
use std::fmt::{Display, Write};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use std::str::FromStr;

const HEADER: &str = "apotheon-rust\t1";
/// QuickSaveNumber et AutoSaveNumber : trois fichiers de chaque sorte, à tour de rôle.
const SLOTS: u32 = 3;

/// Ce que le joueur garde d'un niveau à l'autre. `health` : None pour une santé pleine.
#[derive(Clone, Default, Debug)]
pub struct Keep {
    pub bag: Inventory,
    pub health: Option<f32>,
    pub purse: Purse,
    /// Secondes d'effet qui restent aux fioles.
    pub potions: [f32; 3],
    /// Points d'armure ; None pour une armure entière.
    pub armor: Option<f32>,
    /// État des niveaux déjà visités, par nom en minuscules.
    pub levels: HashMap<String, Memory>,
    /// L'histoire : déclencheurs et objectifs.
    pub saga: Saga,
    /// Les dieux viennent de l'emporter jusqu'ici (WasDivineRiseMap). Ne s'enregistre pas.
    pub risen: bool,
    /// Passages au Léthé (LetheAttempts) ; non enregistré.
    pub lethe: u32,
    /// Ce qu'Apollon a confisqué : classe et solidités (SpecialSavedObjects).
    pub seized: Vec<(String, Vec<f32>)>,
    /// LastGuardPay : secondes où aucun garde ne demande d'amende.
    pub amnesty: f32,
}

impl Keep {
    /// Met ces objets dans le sac : « classe » ou « classe:nombre ».
    pub fn fill(&mut self, content: &Path, items: &[String]) {
        for item in items {
            let (classfile, number) = item.split_once(':').unwrap_or((item, "1"));
            match (Ware::load(content, classfile), number.parse::<usize>()) {
                (Some((ware, _)), Ok(number)) => self.bag.add(ware, number),
                _ => eprintln!("{item} ne se porte pas"),
            }
        }
    }
}

/// Une partie, à l'instant où elle est enregistrée.
#[derive(Clone, Debug)]
pub struct Save {
    pub level: String,
    /// Centre du joueur, en unités.
    pub position: Vec2,
    pub facing_left: bool,
    pub crouched: bool,
    pub keep: Keep,
}

/// Ajoute une ligne : un mot puis ses champs.
fn line(out: &mut String, word: &str, fields: &[&dyn Display]) {
    out.push_str(word);
    for field in fields {
        _ = write!(out, "\t{field}");
    }
    out.push('\n');
}

/// Clés dans l'ordre, pour que deux parties semblables donnent des fichiers semblables.
fn sorted<'a, K: Ord + 'a>(keys: impl Iterator<Item = &'a K>) -> Vec<&'a K> {
    let mut keys: Vec<&K> = keys.collect();
    keys.sort();
    keys
}

/// Une ligne par ensemble, sauf s'il est vide.
fn words<T: Display>(out: &mut String, word: &str, set: &BTreeSet<T>) {
    if !set.is_empty() {
        line(out, word, &set.iter().map(|t| t as &dyn Display).collect::<Vec<_>>());
    }
}

fn option<T: Display>(value: &Option<T>) -> String {
    value.as_ref().map_or_else(|| "-".to_string(), T::to_string)
}

impl Save {
    pub fn write(&self) -> String {
        let (mut text, keep) = (format!("{HEADER}\n"), &self.keep);
        let out = &mut text;
        line(out, "niveau", &[&self.level]);
        line(out, "joueur", &[&self.position.0, &self.position.1, &self.facing_left, &self.crouched]);
        line(out, "sante", &[&option(&keep.health), &option(&keep.armor)]);
        let [a, b, c] = &keep.potions;
        line(out, "fioles", &[a, b, c]);
        line(out, "pieces", &[&keep.purse.coins]);
        line(out, "amende", &[&keep.amnesty]);
        for recipe in &keep.purse.recipes {
            line(out, "recette", &[recipe]);
        }
        let pack = keep.bag.pack();
        for (classfile, strengths) in &pack.stacks {
            let fields: Vec<&dyn Display> = std::iter::once(classfile as &dyn Display).chain(strengths.iter().map(|s| s as &dyn Display)).collect();
            line(out, "objet", &fields);
        }
        for (classfile, strengths) in &keep.seized {
            let fields: Vec<&dyn Display> = std::iter::once(classfile as &dyn Display).chain(strengths.iter().map(|s| s as &dyn Display)).collect();
            line(out, "saisi", &fields);
        }
        line(out, "mains", &[&pack.weapon, &pack.shield, &pack.melee]);
        for worn in &pack.worn {
            line(out, "habit", &[worn]);
        }
        words(out, "histoire", &keep.saga.world);
        for (word, ids) in [("objectifs", &keep.saga.found), ("accomplis", &keep.saga.done), ("acheves", &keep.saga.finished)] {
            words(out, word, ids);
        }
        for name in sorted(keep.levels.keys()) {
            write_memory(out, name, &keep.levels[name]);
        }
        text.push_str("fin\n");
        text
    }

    /// Relit une partie ; `load` donne la fiche d'un objet d'après sa classe.
    pub fn read(text: &str, load: impl Fn(&str) -> Option<Ware>) -> Result<Save, String> {
        let mut lines = text.lines().enumerate();
        if lines.next().map(|(_, l)| l) != Some(HEADER) {
            return Err("ce n'est pas une partie, ou pas de cette version".to_string());
        }
        let keep = Keep { purse: Purse { coins: 0, recipes: vec![] }, ..Keep::default() };
        let mut save = Save { level: String::new(), position: (0.0, 0.0), facing_left: false, crouched: false, keep };
        let (mut pack, mut current, mut ended) = (Pack::default(), String::new(), false);
        for (i, text) in lines {
            let mut fields = Fields(text.split('\t'));
            let word = fields.text().unwrap_or_default();
            if word == "fin" {
                ended = true;
                break;
            }
            save.read_line(&word, &mut fields, &mut pack, &mut current).ok_or_else(|| format!("ligne {} illisible : {text}", i + 1))?;
        }
        if !ended || save.level.is_empty() {
            return Err("fichier incomplet".to_string());
        }
        save.keep.bag = Inventory::unpack(&pack, load);
        Ok(save)
    }

    fn read_line(&mut self, word: &str, f: &mut Fields, pack: &mut Pack, current: &mut String) -> Option<()> {
        let keep = &mut self.keep;
        match word {
            "niveau" => self.level = f.text()?,
            "joueur" => (self.position, self.facing_left, self.crouched) = ((f.next()?, f.next()?), f.next()?, f.next()?),
            "sante" => (keep.health, keep.armor) = (f.option()?, f.option()?),
            "fioles" => keep.potions = [f.next()?, f.next()?, f.next()?],
            "pieces" => keep.purse.coins = f.next()?,
            "amende" => keep.amnesty = f.next()?,
            "recette" => keep.purse.recipes.push(f.text()?),
            "objet" => pack.stacks.push((f.text()?, f.rest()?)),
            "saisi" => keep.seized.push((f.text()?, f.rest()?)),
            "mains" => (pack.weapon, pack.shield, pack.melee) = (f.text()?, f.text()?, f.text()?),
            "habit" => pack.worn.push(f.text()?),
            "histoire" => keep.saga.world.extend(f.rest::<String>()?),
            "objectifs" => keep.saga.found.extend(f.rest::<i32>()?),
            "accomplis" => keep.saga.done.extend(f.rest::<i32>()?),
            "acheves" => keep.saga.finished.extend(f.rest::<i32>()?),
            "memoire" => {
                *current = f.text()?;
                keep.levels.insert(current.clone(), Memory { staying: f.next()?, ..Memory::default() });
            }
            _ => read_memory(keep.levels.get_mut(current)?, word, f)?,
        }
        Some(())
    }
}

fn write_memory(out: &mut String, name: &str, memory: &Memory) {
    line(out, "memoire", &[&name, &memory.staying]);
    for (word, set) in [("disparus", &memory.removed), ("ouvertes", &memory.opened), ("crochetes", &memory.unlocked)] {
        let fields: Vec<&dyn Display> = sorted(set.iter()).into_iter().map(|id| id as &dyn Display).collect();
        if !fields.is_empty() {
            line(out, word, &fields);
        }
    }
    words(out, "declenches", &memory.triggers);
    if let Some((name, keeps)) = &memory.music {
        line(out, "musique", &[name, keeps]);
    }
    for (word, set) in [("sceau", &memory.sealed), ("levier", &memory.pulled), ("lampe", &memory.lit)] {
        for id in sorted(set.keys()) {
            line(out, word, &[id, &set[id]]);
        }
    }
    for id in sorted(memory.moved.keys()) {
        let (on, x, y, angle) = &memory.moved[id];
        line(out, "mobile", &[id, on, x, y, angle]);
    }
    for key in sorted(memory.said.keys()) {
        line(out, "parole", &[&key.0, &key.1, &memory.said[key]]);
    }
    for id in sorted(memory.chests.keys()) {
        let fields: Vec<&dyn Display> = std::iter::once(id as &dyn Display).chain(memory.chests[id].iter().map(|c| c as &dyn Display)).collect();
        line(out, "coffre", &fields);
    }
    for id in sorted(memory.sunk.keys()) {
        line(out, "descendue", &[id, &memory.sunk[id]]);
    }
    for id in sorted(memory.people.keys()) {
        let p = &memory.people[id];
        line(out, "personne", &[id, &p.health, &p.position.0, &p.position.1, &p.facing_left, &p.up]);
    }
    for l in &memory.left {
        line(out, "pose", &[&l.classfile, &l.position.0, &l.position.1, &option(&l.strength), &l.rotation, &l.resting, &l.armed]);
    }
    for id in sorted(memory.stocks.keys()) {
        // Un étal vidé compte aussi.
        line(out, "etal", &[id]);
        for o in &memory.stocks[id] {
            line(out, "article", &[id, &o.classfile, &option(&o.amount), &o.recipe]);
        }
    }
}

fn read_memory(memory: &mut Memory, word: &str, f: &mut Fields) -> Option<()> {
    match word {
        "disparus" => memory.removed.extend(f.rest::<i32>()?),
        "ouvertes" => memory.opened.extend(f.rest::<i32>()?),
        "crochetes" => memory.unlocked.extend(f.rest::<i32>()?),
        "declenches" => memory.triggers.extend(f.rest::<String>()?),
        "musique" => memory.music = Some((f.text()?, f.next()?)),
        "sceau" => _ = memory.sealed.insert(f.next()?, f.next()?),
        "levier" => _ = memory.pulled.insert(f.next()?, f.next()?),
        "lampe" => _ = memory.lit.insert(f.next()?, f.next()?),
        "mobile" => _ = memory.moved.insert(f.next()?, (f.next()?, f.next()?, f.next()?, f.next()?)),
        "parole" => _ = memory.said.insert((f.next()?, f.next()?), f.next()?),
        "coffre" => _ = memory.chests.insert(f.next()?, f.rest()?),
        "descendue" => _ = memory.sunk.insert(f.next()?, f.next()?),
        "personne" => {
            let id = f.next()?;
            memory.people.insert(id, Person { health: f.next()?, position: (f.next()?, f.next()?), facing_left: f.next()?, up: f.next()? });
        }
        "pose" => memory.left.push(Left { classfile: f.text()?, position: (f.next()?, f.next()?), strength: f.option()?, rotation: f.next()?, resting: f.next()?, armed: f.next().unwrap_or(false) }),
        "etal" => _ = memory.stocks.insert(f.next()?, vec![]),
        "article" => {
            let id: i32 = f.next()?;
            memory.stocks.get_mut(&id)?.push(Offer { classfile: f.text()?, amount: f.option()?, recipe: f.next()? });
        }
        _ => return None,
    }
    Some(())
}

/// Champs d'une ligne, lus dans l'ordre ; None dès que l'un manque ou ne se lit pas.
struct Fields<'a>(std::str::Split<'a, char>);

impl Fields<'_> {
    fn text(&mut self) -> Option<String> {
        self.0.next().map(str::to_string)
    }

    fn next<T: FromStr>(&mut self) -> Option<T> {
        self.0.next()?.parse().ok()
    }

    fn option<T: FromStr>(&mut self) -> Option<Option<T>> {
        match self.0.next()? {
            "-" => Some(None),
            field => field.parse().ok().map(Some),
        }
    }

    fn rest<T: FromStr>(&mut self) -> Option<Vec<T>> {
        self.0.by_ref().map(|t| t.parse().ok()).collect()
    }
}

/// Le dossier des parties.
#[derive(Clone)]
pub struct Shelf {
    dir: PathBuf,
}

/// Une partie rangée, sans l'ouvrir.
#[derive(Clone, PartialEq, Debug)]
pub struct Saved {
    pub path: PathBuf,
    /// auto1, rapide2, partie3...
    pub name: String,
    pub level: String,
    pub when: SystemTime,
}

impl Shelf {
    pub fn new(dir: PathBuf) -> Shelf {
        Shelf { dir }
    }

    /// $XDG_DATA_HOME/apotheon-rust, à l'écart des parties du jeu d'origine.
    pub fn home() -> Option<Shelf> {
        let set = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
        let data = set("XDG_DATA_HOME").or_else(|| Some(set("HOME")?.join(".local/share")))?;
        Some(Shelf::new(data.join("apotheon-rust")))
    }

    /// Où elles sont rangées.
    pub fn place(&self) -> &Path {
        &self.dir
    }

    /// Emplacement de campagne : le premier est le dossier lui-même, pour les parties d'avant les emplacements.
    pub fn slot(&self, n: u32) -> Shelf {
        Shelf::new(if n <= 1 { self.dir.clone() } else { self.dir.join(format!("emplacement{n}")) })
    }

    /// Les parties, la plus récente d'abord.
    pub fn list(&self) -> Vec<Saved> {
        let files = fs::read_dir(&self.dir).into_iter().flatten().filter_map(Result::ok).map(|e| e.path());
        let read = |path: PathBuf| {
            let text = fs::read_to_string(&path).ok()?;
            let level = text.lines().take(4).find_map(|l| l.strip_prefix("niveau\t"))?.to_string();
            Some(Saved { name: path.file_stem()?.to_string_lossy().into_owned(), level, when: fs::metadata(&path).ok()?.modified().ok()?, path })
        };
        let mut list: Vec<Saved> = files.filter(|p| p.extension().is_some_and(|e| e == "txt")).filter_map(read).collect();
        list.sort_by_key(|s| std::cmp::Reverse(s.when));
        list
    }

    pub fn open(path: &Path, content: &Path) -> Result<Save, String> {
        let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
        Save::read(&text, |c| Ware::load(content, c).map(|w| w.0))
    }

    /// Un petit texte à part des parties : les réglages.
    pub fn note(&self, name: &str) -> Option<String> {
        fs::read_to_string(self.dir.join(name)).ok()
    }

    pub fn write_note(&self, name: &str, text: &str) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        fs::write(self.dir.join(name), text)
    }

    /// Écrit la partie dans la case libre, sinon la plus ancienne. Une coupure en cours
    /// d'écriture laisse l'ancienne partie intacte.
    pub fn put(&self, kind: &str, save: &Save) -> io::Result<PathBuf> {
        fs::create_dir_all(&self.dir)?;
        let slots = (1..=SLOTS).map(|n| self.dir.join(format!("{kind}{n}.txt")));
        self.put_at(slots.min_by_key(|p| fs::metadata(p).and_then(|m| m.modified()).ok()).unwrap_or_default(), save)
    }

    /// Une partie que le joueur range lui-même sous ce numéro.
    pub fn keep(&self, n: u32, save: &Save) -> io::Result<PathBuf> {
        fs::create_dir_all(&self.dir)?;
        self.put_at(self.dir.join(format!("partie{n}.txt")), save)
    }

    fn put_at(&self, path: PathBuf, save: &Save) -> io::Result<PathBuf> {
        let draft = path.with_extension("tmp");
        fs::write(&draft, save.write())?;
        fs::File::open(&draft)?.sync_all()?;
        fs::rename(&draft, &path)?;
        // L'image de l'ancienne partie ne montre plus celle-ci.
        _ = fs::remove_file(path.with_extension("png"));
        Ok(path)
    }

    /// La partie la plus récente ; une partie abîmée est signalée, puis on essaie la précédente.
    pub fn latest(&self, content: &Path) -> Result<Save, Box<dyn Error>> {
        let files = fs::read_dir(&self.dir).into_iter().flatten().filter_map(Result::ok).map(|e| e.path());
        let mut files: Vec<_> = files.filter(|p| p.extension().is_some_and(|e| e == "txt")).filter_map(|p| Some((fs::metadata(&p).ok()?.modified().ok()?, p))).collect();
        files.sort();
        for (_, path) in files.iter().rev() {
            match Shelf::open(path, content) {
                Ok(save) => return Ok(save),
                Err(e) => eprintln!("{} : {e}", path.display()),
            }
        }
        Err(format!("aucune partie dans {}", self.dir.display()).into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::Tab;

    fn ware(classfile: &str) -> Option<Ware> {
        let tab = match classfile.split('/').next()? {
            "Arme" => Tab::Weapon,
            "Trait" => Tab::Arrows,
            _ => return None,
        };
        Some(Ware::simple(classfile, tab, 20))
    }

    fn sample() -> Save {
        let mut keep = Keep { health: Some(0.1 + 0.2), potions: [0.0, 12.5, 0.0], amnesty: 31.5, ..Keep::default() };
        keep.purse.coins = 42;
        keep.seized.push(("Arme/arc".into(), vec![12.0, 3.5]));
        keep.bag.add(ware("Arme/lance longue").unwrap(), 2);
        keep.bag.add(ware("Trait/fleche").unwrap(), 7);
        keep.bag.cycle(Tab::Arrows, false);
        let left = Left { classfile: "Arme/epee".into(), position: (1.5, -2.25), strength: Some(3.0), rotation: 0.3, resting: true, armed: true };
        let memory = Memory {
            staying: true,
            removed: [3, 1, 2].into(),
            chests: [(9, vec!["Arme/epee".to_string()]), (10, vec![])].into(),
            people: [(4, Person { health: 12.0, position: (-1.0, 8.0), facing_left: true, up: false })].into(),
            left: vec![Left { strength: None, resting: false, ..left.clone() }, left],
            stocks: [(5, vec![Offer { classfile: "Arme/epee".into(), amount: None, recipe: false }]), (6, vec![])].into(),
            triggers: ["porte".to_string(), "obj-agora".to_string()].into(),
            sealed: [(7, true), (8, false)].into(),
            pulled: [(9, true)].into(),
            lit: [(11, false)].into(),
            moved: [(12, (false, 1.5, -2.25, 0.125))].into(),
            said: [((4, 1), 2)].into(),
            ..Memory::default()
        };
        keep.saga = Saga { world: ["obj-forest".to_string()].into(), found: [5].into(), done: [15, 16].into(), finished: [1].into() };
        keep.levels.insert("agora".into(), memory);
        Save { level: "Agora".into(), position: (600.25, -315.1), facing_left: true, crouched: false, keep }
    }

    #[test]
    fn aller_retour() {
        let text = sample().write();
        let read = Save::read(&text, ware).unwrap();
        assert_eq!(read.write(), text);
        assert_eq!(read.keep.levels["agora"], sample().keep.levels["agora"]);
        assert_eq!(read.keep.saga, sample().keep.saga);
        // La flèche est en main ; la lance revient ensuite.
        assert_eq!((read.keep.bag.current(), read.keep.bag.weapon().count()), (Tab::Arrows, 7));
        assert_eq!(read.keep.bag.shown(Tab::Weapon).unwrap().ware.name, "Arme/lance longue");
        assert_eq!((read.keep.health, read.keep.armor), (Some(0.1 + 0.2), None));
    }

    #[test]
    fn fichier_abime() {
        let text = sample().write();
        // Coupé n'importe où, il est refusé.
        assert!((0..text.len() - 4).all(|n| Save::read(&text[..n], ware).is_err()));
        assert!(Save::read(&text.replace("600.25", "ici"), ware).is_err());
        // Un objet inconnu est laissé de côté.
        let odd = text.replace("objet\tTrait/fleche", "objet\tAutre/chose");
        assert!(Save::read(&odd, ware).unwrap().keep.bag.tab(Tab::Arrows).0.is_empty());
    }

    #[test]
    fn a_tour_de_role() {
        let dir = std::env::temp_dir().join(format!("apotheon-rust-test-{}", std::process::id()));
        let shelf = Shelf::new(dir.clone());
        let mut save = sample();
        let mut paths = vec![];
        for n in 0..4 {
            save.keep.purse.coins = n;
            paths.push(shelf.put("rapide", &save).unwrap());
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        // La quatrième remplace la première, et c'est elle qu'on reprend.
        assert!(paths[3] == paths[0] && paths[1] != paths[0]);
        assert_eq!(shelf.latest(Path::new("")).unwrap().keep.purse.coins, 3);
        // Un autre emplacement ne se mêle pas au premier ; les réglages ne sont pas une partie.
        let second = shelf.slot(2).keep(4, &save).unwrap();
        shelf.write_note("reglages.conf", "x").unwrap();
        let list = shelf.slot(1).list();
        assert_eq!((list.len(), &list[0].path, list[0].level.as_str()), (3, &paths[3], save.level.as_str()));
        assert_eq!(shelf.slot(2).list().into_iter().map(|s| (s.path, s.name)).collect::<Vec<_>>(), [(second, "partie4".to_string())]);
        fs::write(&paths[3], "abîmé").unwrap();
        assert_eq!(shelf.latest(Path::new("")).unwrap().keep.purse.coins, 2);
        fs::remove_dir_all(dir).unwrap();
    }
}
