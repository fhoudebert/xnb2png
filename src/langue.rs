//! La langue des textes affichés. Le code et les fichiers du jeu parlent anglais ; `tr` et
//! `phrase` donnent le français au moment d'écrire, si bien qu'on change de langue en pleine partie.
//! Les voix restent anglaises.
//!
//! Un texte du jeu est reconnu à son empreinte : sa traduction est dans `langue/fr.txt`, l'original
//! n'est nulle part dans ce dépôt. Un texte inconnu s'affiche tel quel.
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Langue {
    English,
    French,
}

static FRENCH: AtomicBool = AtomicBool::new(false);

/// Textes du jeu : une empreinte, une espace, le français.
const GAME: &str = include_str!("langue/fr.txt");

/// Textes écrits dans le code. « {} » : une valeur, dans le même ordre ; « E  » : la touche d'action.
const PHRASES: &[(&str, &str)] = &[
    // Info-bulles.
    ("E  Unlock", "E  Déverrouiller"),
    ("E  Pick Lock", "E  Crocheter"),
    ("E  Use", "E  Utiliser"),
    ("E  Open", "E  Ouvrir"),
    ("E  Take {}", "E  Prendre : {}"),
    ("E  Switch On", "E  Actionner"),
    ("E  Switch Off", "E  Relâcher"),
    ("E  Use Compass", "E  Consulter la boussole"),
    ("E  Read", "E  Lire"),
    ("E  Trade", "E  Commercer"),
    ("E  Talk", "E  Parler"),
    ("E  Ride", "E  Monter en selle"),
    ("E  Up", "E  Monter"),
    ("E  Down", "E  Descendre"),
    ("E  Enter {}", "E  Entrer : {}"),
    ("E  Use Censer", "E  Allumer l'encensoir"),
    ("{} required", "Il faut : {}"),
    ("Sealed", "Scellé"),
    ("Locked", "Fermé à clé"),
    // Messages.
    ("{} -1", "{} : -1"),
    ("Door is sealed", "La porte est scellée"),
    ("No lockpicks in inventory", "Vous n'avez pas de crochet"),
    ("Empty", "Vide"),
    ("Nothing to buy", "Rien à acheter"),
    ("Max 4 spawned followers", "Pas plus de 4 compagnons invoqués"),
    ("Can't spawn here", "Impossible d'invoquer ici"),
    ("You have recovered your items", "Vous avez retrouvé vos affaires"),
    ("Use bone dust to spawn soldiers", "La poudre d'os invoque des soldats"),
    ("Remember the animals that are carved on the wall. Proceed through the one that is missing", "Retenez les animaux gravés sur le mur. Passez par celui qui manque"),
    ("The End", "Fin"),
    ("Game Saved", "Partie enregistrée"),
    ("Cannot save when in combat", "Impossible d'enregistrer pendant un combat"),
    ("Cannot save during a dialog", "Impossible d'enregistrer pendant un dialogue"),
    ("Cannot save here", "Impossible d'enregistrer ici"),
    ("Game not saved: {}", "Partie non écrite : {}"),
    ("no folder", "aucun dossier"),
    ("No saved game", "Aucune partie à reprendre"),
    ("{} speaks to you (text missing)", "{} vous parle (texte absent)"),
    ("The journal is empty: no note, no objective", "Carnet vide : ni billet, ni objectif"),
    ("No armour to wear", "Aucune pièce d'armure"),
    ("{}: effect not ported yet", "{} : effet pas encore porté"),
    ("(effect not ported yet)", "(effet pas encore porté)"),
    // Objectifs et conseils.
    ("Press {} to craft useful items.", "{} : fabriquer des objets utiles."),
    ("Press {} to view objectives", "{} : voir les objectifs"),
    ("Craft Greek Fire to break open cracked wall", "Fabriquez du feu grégeois pour briser le mur fissuré"),
    ("Objective Complete - {}", "Objectif accompli - {}"),
    ("New Objective - {}", "Nouvel objectif - {}"),
    ("New Objectives - {}", "Nouveaux objectifs - {}"),
    ("New Objective", "Nouvel objectif"),
    ("New Objectives", "Nouveaux objectifs"),
    // Listes.
    ("Crafting", "Fabrication"),
    ("Armor", "Armures"),
    ("Journal", "Carnet"),
    ("Chest", "Coffre"),
    ("Up, Down: choose   Enter: buy   Tab: sell   Esc: close", "Haut, Bas : choisir   Entrée : acheter   Tab : vendre   Échap : fermer"),
    ("Up, Down: choose   Enter: sell   Tab: buy   Esc: close", "Haut, Bas : choisir   Entrée : vendre   Tab : acheter   Échap : fermer"),
    ("Up, Down: choose   Enter: craft   Esc: close", "Haut, Bas : choisir   Entrée : fabriquer   Échap : fermer"),
    ("Up, Down: choose   Enter: show this piece   Esc: close", "Haut, Bas : choisir   Entrée : montrer cette pièce   Échap : fermer"),
    ("Up, Down: choose   Enter: accept   Esc: close", "Haut, Bas : choisir   Entrée : accepter   Échap : fermer"),
    ("Up, Down: choose   Esc: close", "Haut, Bas : choisir   Échap : fermer"),
    ("Up, Down: choose   Enter: take   Esc: close", "Haut, Bas : choisir   Entrée : prendre   Échap : fermer"),
    ("Cross: choose   A: buy   LB: sell   B: close", "Croix : choisir   A : acheter   LB : vendre   B : fermer"),
    ("Cross: choose   A: sell   LB: buy   B: close", "Croix : choisir   A : vendre   LB : acheter   B : fermer"),
    ("Cross: choose   A: craft   B: close", "Croix : choisir   A : fabriquer   B : fermer"),
    ("Cross: choose   A: show this piece   B: close", "Croix : choisir   A : montrer cette pièce   B : fermer"),
    ("Cross: choose   A: accept   B: close", "Croix : choisir   A : accepter   B : fermer"),
    ("Cross: choose   B: close", "Croix : choisir   B : fermer"),
    ("Cross: choose   A: take   B: close", "Croix : choisir   A : prendre   B : fermer"),
    // Boutiques et fiches.
    ("+{} coins", "+{} pièces"),
    ("Max {} {}", "Au plus {} {}"),
    ("You do not have the ingredients to craft {}", "Il vous manque des ingrédients pour : {}"),
    ("Crafted {}", "Fabriqué : {}"),
    ("{} coins needed to buy {}", "Il faut {} pièces pour acheter : {}"),
    ("{} Recipe", "Recette : {}"),
    ("New Recipe - {}", "Nouvelle recette - {}"),
    ("Upgrade to {}", "Passer à : {}"),
    ("Ingredients: {}", "Ingrédients : {}"),
    ("Cost: {}", "Prix : {}"),
    ("Sell Price: {}", "Revente : {}"),
    ("-Lasts for {} seconds.", "-Dure {} secondes."),
    ("-Repairs {} armour.", "-Répare {} points d'armure."),
    ("-Restores {} health.", "-Rend {} points de santé."),
    ("-{} damage", "-{} de dégâts"),
    ("-{} max", "-{} au plus"),
    ("-{} Level {}", "-{} niveau {}"),
    ("-Armour: +{}", "-Armure : +{}"),
    ("{} +{}% ({} Level {})", "{} +{} % ({} niveau {})"),
    ("Head", "Tête"),
    ("Torso", "Torse"),
    ("Arms", "Bras"),
    ("Legs", "Jambes"),
    ("Axe", "Hache"),
    ("Blade", "Lame"),
    ("Bow", "Arc"),
    ("Club", "Massue"),
    ("Spear", "Lance"),
    // Touches.
    ("Left Click", "Clic gauche"),
    ("Right Click", "Clic droit"),
    ("Middle Click", "Clic milieu"),
    ("Wheel Up", "Molette haut"),
    ("Wheel Down", "Molette bas"),
    ("Pad Up", "Croix haut"),
    ("Pad Down", "Croix bas"),
    ("Pad Left", "Croix gauche"),
    ("Pad Right", "Croix droite"),
    ("Space", "Espace"),
    ("Left Ctrl", "Ctrl gauche"),
    ("Right Ctrl", "Ctrl droite"),
    ("Left Shift", "Maj gauche"),
    ("Right Shift", "Maj droite"),
    ("Left Alt", "Alt gauche"),
    ("Right Alt", "Alt Gr"),
    ("Return", "Entrée"),
    ("Escape", "Échap"),
    ("Backspace", "Retour arrière"),
    ("Delete", "Suppr"),
    ("Up", "Haut"),
    ("Down", "Bas"),
    ("Left", "Gauche"),
    ("Right", "Droite"),
];

impl Langue {
    pub fn read(word: &str) -> Option<Langue> {
        match word {
            "en" => Some(Langue::English),
            "fr" => Some(Langue::French),
            _ => None,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Langue::English => "en",
            Langue::French => "fr",
        }
    }

    /// Celle du bureau : la première variable remplie l'emporte, comme pour tout programme.
    pub fn of_system() -> Langue {
        let told = ["LC_ALL", "LC_MESSAGES", "LANG"].iter().filter_map(|v| std::env::var(v).ok()).find(|v| !v.is_empty());
        if told.is_some_and(|t| t.starts_with("fr")) { Langue::French } else { Langue::English }
    }

    pub fn other(self) -> Langue {
        if self == Langue::French { Langue::English } else { Langue::French }
    }

    pub fn speak(self) {
        FRENCH.store(self == Langue::French, Ordering::Relaxed);
    }

    pub fn now() -> Langue {
        if FRENCH.load(Ordering::Relaxed) { Langue::French } else { Langue::English }
    }
}

/// FNV-1a de ses mots : les blancs et les retours à la ligne des fichiers ne comptent pas.
fn mark(text: &str) -> u64 {
    let step = |hash: u64, byte: u8| (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
    text.split_whitespace().enumerate().fold(0xcbf2_9ce4_8422_2325, |hash, (i, word)| {
        let hash = if i > 0 { step(hash, b' ') } else { hash };
        word.bytes().fold(hash, step)
    })
}

fn french(text: &str) -> Option<&'static str> {
    static TABLE: OnceLock<HashMap<u64, &'static str>> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        let game = GAME.lines().filter(|l| !l.starts_with('#')).filter_map(|l| {
            let (mark, text) = l.split_once(' ')?;
            Some((u64::from_str_radix(mark, 16).ok()?, text))
        });
        game.chain(PHRASES.iter().map(|(en, fr)| (mark(en), *fr))).collect()
    });
    table.get(&mark(text)).copied()
}

/// Ce texte dans la langue du joueur ; tel quel s'il n'a pas de traduction.
/// Les textes de nos scènes portent les deux langues : « anglais | français ».
pub fn tr(text: &str) -> &str {
    if let Some((english, french)) = text.split_once(" | ") {
        return if Langue::now() == Langue::French { french } else { english }.trim();
    }
    if Langue::now() == Langue::English {
        return text;
    }
    french(text).unwrap_or(text)
}

/// Une phrase à trous : chaque « {} » reçoit sa valeur, elle-même traduite.
pub fn phrase(pattern: &str, values: &[&str]) -> String {
    fill(tr(pattern), values.iter().map(|v| tr(v)))
}

fn fill<'a>(pattern: &str, mut values: impl Iterator<Item = &'a str>) -> String {
    let mut parts = pattern.split("{}");
    let mut out = parts.next().unwrap_or("").to_string();
    for part in parts {
        out += values.next().unwrap_or("");
        out += part;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // La langue vaut pour tout le programme : les essais, qui se font ensemble, n'y touchent pas.
    #[test]
    fn empreintes_et_phrases() {
        assert_eq!(mark(" Blast\n  Jar "), mark("Blast Jar"));
        assert_ne!(mark("Blast Jar"), mark("BlastJar"));
        assert_eq!((french("Blast Jar"), french("Inconnu au bataillon")), (Some("Jarre explosive"), None));
        assert_eq!(fill(french("{} coins needed to buy {}").unwrap(), ["12", "Vin"].into_iter()), "Il faut 12 pièces pour acheter : Vin");
        assert_eq!((tr("Locked"), phrase("Max {} {}", &["3", "Knives"])), ("Locked", "Max 3 Knives".to_string()));
    }

    /// Chaque ligne se lit, aucune empreinte ne sert deux fois, et rien ne manque à une phrase.
    #[test]
    fn table_saine() {
        let lines: Vec<&str> = GAME.lines().filter(|l| !l.is_empty() && !l.starts_with('#')).collect();
        let marks: std::collections::HashSet<&str> = lines.iter().map(|l| l.split_once(' ').unwrap().0).collect();
        assert!(lines.len() > 1000 && marks.len() == lines.len());
        assert!(marks.iter().all(|m| m.len() == 16 && u64::from_str_radix(m, 16).is_ok()));
        let holes = |t: &str| t.matches("{}").count();
        for (en, fr) in PHRASES {
            assert_eq!((holes(en), en.starts_with("E  ")), (holes(fr), fr.starts_with("E  ")), "{en}");
        }
    }
}
