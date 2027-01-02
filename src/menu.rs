//! Écran d'accueil et menu de pause (MenuScreen.cs, MenuEntry.cs et Start.MainMenu).
use crate::bonus;
use crate::font::{quad, Font};
use crate::combat::Difficulty;
use crate::hud::load_font;
use crate::langue::{tr, Langue};
use crate::keys::{self, Grip, Keys, Section, Verb};
use crate::noise;
use crate::save::{Saved, Shelf};
use crate::scene::{Mode, Vertex};
use crate::xnb::{self, Texture};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub type Quad = (usize, [Vertex; 6]);

/// Les images du menu se numérotent à part de celles du niveau.
pub const BASE: usize = 1 << 24;
/// L'image de la vidéo en cours.
pub const FILM: usize = BASE - 1;

/// Tous les mots du menu : une table par langue.
pub struct Words {
    resume: &'static str,
    go_on: &'static str,
    campaign: &'static str,
    options: &'static str,
    credits: &'static str,
    bonus: &'static str,
    quit: &'static str,
    load: &'static str,
    new: &'static str,
    save: &'static str,
    last: &'static str,
    home: &'static str,
    back: &'static str,
    yes: &'static str,
    no: &'static str,
    sure: &'static str,
    select: &'static str,
    slot: &'static str,
    /// La police des titres n'a pas de chiffres.
    numbers: [&'static str; 3],
    fresh: &'static str,
    reuse: &'static str,
    empty: &'static str,
    auto: &'static str,
    quick: &'static str,
    effects: &'static str,
    music: &'static str,
    voice: &'static str,
    subtitles: &'static str,
    controls: &'static str,
    /// Main, Movement, Inventory.
    sections: [&'static str; 3],
    mouse: &'static str,
    /// Positional, Directional.
    aims: [&'static str; 2],
    reset: &'static str,
    /// Dans l'ordre de keys::Verb.
    verbs: [&'static str; keys::COUNT],
    unbound: &'static str,
    size: &'static str,
    full: &'static str,
    apply: &'static str,
    sync: &'static str,
    hardness: &'static str,
    /// DifficultyToString, et ce que chacune change.
    grades: [&'static str; 3],
    notes: [&'static [&'static str]; 3],
    on: &'static str,
    off: &'static str,
    language: &'static str,
    /// Le nom de cette langue.
    tongue: &'static str,
    /// Entre un réglage et sa valeur.
    colon: &'static str,
    pub loading: &'static str,
    pub skip_intro: &'static str,
    pub skip_credits: &'static str,
    /// Le jeu est introuvable : ce qu'on demande, les deux boutons, et ce qu'on répond à un mauvais dossier.
    pub lost: &'static str,
    pub choose: &'static str,
    pub leave: &'static str,
    pub wrong: &'static str,
    /// Aucun sélecteur de dossier sur ce bureau.
    pub by_hand: &'static str,
    moments: [&'static str; 4],
    team: &'static [&'static str],
}

pub const ENGLISH: Words = Words {
    resume: "Resume",
    go_on: "Continue",
    campaign: "Campaign",
    options: "Options",
    credits: "Credits",
    bonus: "Bonus",
    quit: "Quit",
    load: "Load Game",
    new: "New Game",
    save: "Save Game",
    last: "Last Save",
    home: "Main Menu",
    back: "Back",
    yes: "Yes",
    no: "No",
    sure: "Are you sure?",
    select: "Select Slot",
    slot: "Slot",
    numbers: ["One", "Two", "Three"],
    fresh: "New Slot",
    reuse: "Use Slot",
    empty: "EMPTY",
    auto: "Auto",
    quick: "Quick",
    effects: "SFX",
    music: "Music",
    voice: "Voice",
    subtitles: "Ingame Subtitles",
    controls: "Set Controls",
    sections: ["Main", "Movement", "Inventory"],
    mouse: "Mouse Control",
    aims: ["Positional", "Directional"],
    reset: "Reset All",
    verbs: [
        "Attack", "Shield", "Throw", "Interact", "Look Around", "Walk", "Craft", "Armor", "Journal", "Quick Save", "Quick Load", "Up", "Down", "Left", "Right", "Jump", "Roll",
        "Use Nectar", "Up Item", "Down Item", "Next Inventory", "Prev Inventory", "Select Melee", "Select Projectile", "Select Bomb/Trap", "Select Item", "Switch Offhand",
    ],
    unbound: "None",
    size: "Resolution",
    full: "FullScreen",
    apply: "Apply",
    sync: "VSync",
    hardness: "Difficulty",
    grades: ["Warrior", "Champion", "Olympian"],
    notes: [
        &["Enemies are slower to strike and hit softer.", "Their blows do not break your attacks."],
        &["Enemies strike faster and hit harder.", "Their blows break your attacks."],
        &["As Champion, but wounds do not close by themselves", "and no last breath saves you.", "It cannot be changed once the game has begun."],
    ],
    on: "On",
    off: "Off",
    language: "Language",
    tongue: "English",
    colon: ":",
    loading: "Loading...",
    skip_intro: "Skip intro?",
    skip_credits: "Skip credits?",
    lost: "This port needs the files of your own copy of Apotheon.\n\nNo copy was found next to this program, nor where Steam or GOG install games.\nPlease choose the folder of the game, or its Content folder.",
    choose: "Choose folder",
    leave: "Quit",
    wrong: "The files of the game are not in this folder:",
    by_hand: "Your desktop offers no way to choose a folder. Put this program next to the Content folder of the game, or set APOTHEON_CONTENT to its path.",
    moments: ["Just now", "{} minutes ago", "{} hours ago", "{} days ago"],
    team: &["APOTHEON", "A game by Alientrap", "", "Private port to Rust and Linux,", "written to learn.", "", "The original credits are a video", "missing from Content/Videos."],
};

pub const FRENCH: Words = Words {
    resume: "Reprendre",
    go_on: "Continuer",
    campaign: "Campagne",
    options: "Options",
    credits: "Générique",
    bonus: "Bonus",
    quit: "Quitter",
    load: "Charger",
    new: "Commencer",
    save: "Sauver",
    last: "Revenir",
    home: "Accueil",
    back: "Retour",
    yes: "Oui",
    no: "Non",
    sure: "Êtes-vous sûr\u{a0}?",
    select: "Nouvelle partie",
    slot: "Partie",
    numbers: ["un", "deux", "trois"],
    fresh: "Place libre",
    reuse: "Remplacer la partie",
    empty: "VIDE",
    auto: "Auto",
    quick: "Rapide",
    effects: "Bruitages",
    music: "Musique",
    voice: "Voix",
    subtitles: "Paroles écrites",
    controls: "Commandes",
    sections: ["Principales", "Déplacement", "Inventaire"],
    mouse: "Souris",
    aims: ["pointe", "tourne"],
    reset: "Tout rétablir",
    verbs: [
        "Attaquer", "Bouclier", "Lancer", "Agir", "Observer", "Marcher", "Fabriquer", "Armures", "Carnet", "Enregistrement rapide", "Reprise rapide", "Haut", "Bas", "Gauche", "Droite", "Sauter", "Roulade",
        "Boire un nectar", "Objet préc.", "Objet suiv.", "Sac suiv.", "Sac préc.", "Armes de main", "Armes de tir", "Bombes et pièges", "Objets", "Autre main",
    ],
    unbound: "aucune",
    size: "Fenêtre",
    full: "Plein écran",
    apply: "Appliquer",
    sync: "Synchro verticale",
    hardness: "Difficulté",
    grades: ["Guerrier", "Champion", "Olympien"],
    notes: [
        &["Les ennemis frappent moins vite et moins fort.", "Leurs coups n'interrompent pas vos attaques."],
        &["Les ennemis frappent plus vite et plus fort.", "Leurs coups interrompent vos attaques."],
        &["Comme Champion, mais les blessures ne se referment pas seules", "et aucun dernier souffle ne vous sauve.", "Ce choix est définitif une fois la partie commencée."],
    ],
    on: "oui",
    off: "non",
    language: "Langue",
    tongue: "français",
    colon: "\u{a0}:",
    loading: "Chargement...",
    skip_intro: "Passer l'introduction\u{a0}?",
    skip_credits: "Passer le générique\u{a0}?",
    lost: "Ce portage a besoin des fichiers de votre exemplaire d'Apotheon.\n\nAucun n'a été trouvé à côté de ce programme, ni là où Steam et GOG installent leurs jeux.\nChoisissez le dossier du jeu, ou son dossier Content.",
    choose: "Choisir le dossier",
    leave: "Quitter",
    wrong: "Les fichiers du jeu ne sont pas dans ce dossier\u{a0}:",
    by_hand: "Votre bureau ne propose aucun moyen de choisir un dossier. Placez ce programme à côté du dossier Content du jeu, ou donnez son chemin dans APOTHEON_CONTENT.",
    moments: ["À l'instant", "Il y a {} minutes", "Il y a {} heures", "Il y a {} jours"],
    team: &["APOTHEON", "Un jeu d'Alientrap", "", "Portage privé en Rust, sous Linux,", "écrit pour apprendre.", "", "Le générique d'origine est une vidéo,", "absente de Content/Videos."],
};

/// Les mots de la langue en cours.
pub fn words() -> &'static Words {
    match Langue::now() {
        Langue::English => &ENGLISH,
        Langue::French => &FRENCH,
    }
}

/// Réglages gardés d'une partie à l'autre.
#[derive(Clone, PartialEq, Debug)]
pub struct Settings {
    /// EffectsVolume, MusicVolume et VoiceVolume, sur cent.
    pub volumes: [i32; 3],
    /// GestureText.
    pub subtitles: bool,
    pub full: bool,
    /// La fenêtre, hors du plein écran.
    pub size: (u32, u32),
    /// MouseControl.Directional : la souris tourne autour du joueur au lieu de désigner un point.
    pub circling: bool,
    pub vsync: bool,
    pub langue: Langue,
    /// Profile1Difficulty et suivants : celle de chaque emplacement.
    pub hardness: [Difficulty; SLOTS as usize],
    /// GameCompleted : l'histoire a été menée à son terme, et « Olympian » s'ouvre.
    pub finished: bool,
    pub keys: Keys,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { volumes: [100; 3], subtitles: false, full: false, size: (1280, 720), circling: false, vsync: true, langue: Langue::English, hardness: [Difficulty::Medium; 3], finished: false, keys: Keys::default() }
    }
}

impl Settings {
    pub fn write(&self) -> String {
        let [a, b, c] = self.volumes;
        let (w, h) = self.size;
        let [d, e, f] = self.hardness.map(|d| d as u8 + 1);
        let more = format!("langue {}\nsynchro {}\nhistoire-finie {}\ndifficultes {d}{e}{f}\n", self.langue.code(), self.vsync, self.finished);
        format!("{more}bruits {a}\nmusique {b}\nvoix {c}\nsous-titres {}\nplein-ecran {}\nfenetre {w}x{h}\nsouris-autour {}\n{}", self.subtitles, self.full, self.circling, self.keys.write())
    }

    /// Une ligne illisible ou inconnue laisse la valeur d'origine.
    pub fn read(text: &str) -> Settings {
        let mut s = Settings::default();
        for (word, value) in text.lines().filter_map(|l| l.split_once(' ')) {
            let (volume, flag) = (value.parse::<i32>().ok().map(|v| v.clamp(0, 100)), value.parse().ok());
            match word {
                "bruits" => s.volumes[0] = volume.unwrap_or(s.volumes[0]),
                "musique" => s.volumes[1] = volume.unwrap_or(s.volumes[1]),
                "voix" => s.volumes[2] = volume.unwrap_or(s.volumes[2]),
                "sous-titres" => s.subtitles = flag.unwrap_or(s.subtitles),
                "plein-ecran" => s.full = flag.unwrap_or(s.full),
                "langue" => s.langue = Langue::read(value).unwrap_or(s.langue),
                "synchro" => s.vsync = flag.unwrap_or(s.vsync),
                "histoire-finie" => s.finished = flag.unwrap_or(s.finished),
                "difficultes" => {
                    for (d, c) in s.hardness.iter_mut().zip(value.chars()) {
                        *d = match c {
                            '1' => Difficulty::Easy,
                            '3' => Difficulty::Hard,
                            _ => Difficulty::Medium,
                        };
                    }
                }
                "souris-autour" => s.circling = flag.unwrap_or(s.circling),
                "fenetre" => {
                    let size = value.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)));
                    s.size = size.filter(|(w, h)| (320..=16384).contains(w) && (200..=16384).contains(h)).unwrap_or(s.size);
                }
                "touche" => s.keys.read(false, value),
                "bouton" => s.keys.read(true, value),
                _ => {}
            }
        }
        s
    }
}

/// Ce que demande le joueur, une fois sorti du menu.
#[derive(Clone, PartialEq, Debug)]
pub enum Act {
    Resume,
    /// Nouvelle partie dans cet emplacement.
    New(u32),
    /// Une de nos scènes, de ce rang dans la liste.
    Bonus(usize),
    /// Cette partie, de cet emplacement.
    Open(u32, PathBuf),
    /// Enregistrer sous ce numéro.
    Save(u32),
    /// Le générique filmé.
    Credits,
    /// Donner à la fenêtre sa taille.
    Apply,
    Home,
    Quit,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Press {
    Step(i32),
    /// Gauche ou droite : un volume.
    Side(i32),
    Confirm,
    Back,
    Point(f32, f32),
    Click(f32, f32),
}

#[derive(Clone, PartialEq, Debug)]
enum Page {
    Main,
    Campaign,
    Bonus,
    NewSlot,
    LoadSlot,
    Load(u32),
    Save,
    Options,
    Controls,
    Section(Section),
    Credits,
    Sure(Act),
}

#[derive(Clone, PartialEq, Debug)]
enum What {
    Bar,
    Go(Page),
    Do(Act),
    Back,
    Volume(usize),
    Subtitles,
    Language,
    Size,
    Full,
    Aim,
    Reset,
    Bind(Verb),
    Sync,
    /// Celle de la partie en cours, ou de la prochaine.
    Hardness,
    Fresh,
}

struct Entry {
    text: String,
    /// LargeText.
    large: bool,
    what: What,
    saved: Option<Saved>,
}

struct Sheet {
    page: Page,
    title: Option<String>,
    entries: Vec<Entry>,
    chosen: Option<usize>,
    /// SidebarScale.
    wide: f32,
}

pub struct Menu {
    sheets: Vec<Sheet>,
    /// Ouvert par-dessus la partie.
    pub popup: bool,
    shelf: Option<Shelf>,
    /// Emplacement de la partie en cours.
    slot: u32,
    /// Noms des lieux, par fichier en minuscules.
    names: HashMap<String, String>,
    pub settings: Settings,
    /// La vidéo du générique est là.
    pub reel: bool,
    /// Tailles de fenêtre proposées (MiscSettings.ResolutionOptions).
    pub sizes: Vec<(u32, u32)>,
    /// On tient la manette : elle a ses propres réglages.
    pad: bool,
    /// PregameDifficulty.
    fresh: Difficulty,
    /// Taille de l'image de la partie choisie, quand elle en a une (SavedGameTextures).
    pub sight: Option<(u32, u32)>,
    /// SettingKey : la prochaine touche sera celle de la ligne choisie.
    waiting: bool,
    /// MenuBackgroundOffset et LightPosition, pour 1920 pixels de large.
    drift: f32,
    light: (f32, f32),
    aim: Option<(f32, f32)>,
}

const SLOTS: u32 = 3;
/// Parties que l'on enregistre soi-même, par emplacement.
const KEPT: u32 = 5;
/// SidebarWidth.
const WIDTH: f32 = 491.0;
/// Ce que prennent les bords du bandeau, des deux côtés.
const MARGINS: f32 = 175.0;
const PALE: [f32; 4] = [234.0 / 255.0, 233.0 / 255.0, 207.0 / 255.0, 1.0];
const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
const WHITE: [f32; 4] = [1.0; 4];
/// DarkSlateGray.
const SLATE: [f32; 4] = [47.0 / 255.0, 79.0 / 255.0, 79.0 / 255.0, 1.0];

impl Menu {
    pub fn new(shelf: Option<Shelf>, slot: u32, popup: bool, names: HashMap<String, String>, settings: Settings) -> Menu {
        let mut menu = Menu { sheets: vec![], popup, shelf, slot, names, settings, reel: false, sizes: vec![], pad: false, fresh: Difficulty::Medium, sight: None, waiting: false, drift: 0.0, light: (960.0, 540.0), aim: None };
        let first = menu.sheet(Page::Main);
        menu.sheets.push(first);
        menu
    }

    fn saves(&self, slot: u32) -> Vec<Saved> {
        self.shelf.as_ref().map_or_else(Vec::new, |s| s.slot(slot).list())
    }

    /// La dernière partie, tous emplacements confondus.
    fn latest(&self) -> Option<(u32, Saved)> {
        (1..=SLOTS).filter_map(|n| Some((n, self.saves(n).into_iter().next()?))).max_by_key(|(_, s)| s.when)
    }

    fn place(&self, level: &str) -> String {
        tr(self.names.get(&level.to_lowercase()).map_or(level, String::as_str)).to_string()
    }

    fn sheet(&self, page: Page) -> Sheet {
        let w = words();
        let entry = |text: &str, large, what| Entry { text: text.to_string(), large, what, saved: None };
        let bar = || entry("", false, What::Bar);
        let back = |large| entry(w.back, large, What::Back);
        let (mut title, mut wide, mut list) = (None, 1.0, vec![]);
        match &page {
            Page::Main if self.popup => {
                list.extend([entry(w.resume, true, What::Do(Act::Resume)), bar(), entry(w.save, true, What::Go(Page::Save))]);
                let last = self.saves(self.slot).into_iter().next();
                list.extend(last.map(|s| entry(w.last, true, What::Do(Act::Open(self.slot, s.path)))));
                list.extend([entry(w.load, true, What::Go(Page::Load(self.slot))), bar(), entry(w.options, true, What::Go(Page::Options))]);
                list.extend([entry(w.home, true, What::Go(Page::Sure(Act::Home))), entry(w.quit, true, What::Go(Page::Sure(Act::Quit)))]);
            }
            Page::Main => {
                let last = self.latest();
                let campaign = if last.is_some() { What::Go(Page::Campaign) } else { What::Do(Act::New(1)) };
                list.extend(last.map(|(n, s)| entry(w.go_on, true, What::Do(Act::Open(n, s.path)))));
                list.extend([entry(w.campaign, true, campaign)]);
                list.extend((!bonus::scenes().is_empty()).then(|| entry(w.bonus, true, What::Go(Page::Bonus))));
                list.extend([entry(w.options, true, What::Go(Page::Options)), entry(w.credits, true, What::Go(Page::Credits)), entry(w.quit, true, What::Go(Page::Sure(Act::Quit)))]);
            }
            Page::Campaign => {
                let used: Vec<u32> = (1..=SLOTS).filter(|n| !self.saves(*n).is_empty()).collect();
                let load = if let [only] = used[..] { Page::Load(only) } else { Page::LoadSlot };
                list.extend([entry(w.load, true, What::Go(load)), entry(w.new, true, What::Go(Page::NewSlot)), back(true)]);
            }
            Page::Bonus => {
                (title, wide) = (Some(w.bonus.to_string()), 1.25);
                list.extend(bonus::scenes().iter().enumerate().map(|(i, s)| entry(tr(&s.title), false, What::Do(Act::Bonus(i)))));
                list.extend([bar(), back(false)]);
            }
            Page::NewSlot => {
                (title, wide) = (Some(w.select.to_string()), 1.25);
                let (used, free): (Vec<u32>, Vec<u32>) = (1..=SLOTS).partition(|n| !self.saves(*n).is_empty());
                list.extend([entry("", false, What::Fresh), bar()]);
                list.extend(free.first().map(|n| entry(w.fresh, false, What::Do(Act::New(*n)))));
                list.extend(used.iter().map(|n| entry(&format!("{} {n}", w.reuse), false, What::Do(Act::New(*n)))));
                list.extend([bar(), back(false)]);
            }
            Page::LoadSlot => {
                (title, wide) = (Some(w.slot.to_string()), 1.25);
                let used = (1..=SLOTS).filter(|n| !self.saves(*n).is_empty());
                list.extend(used.map(|n| entry(&format!("{} {n}", w.slot), false, What::Go(Page::Load(n)))));
                list.extend([bar(), back(false)]);
            }
            Page::Load(slot) => {
                (title, wide) = (Some(w.numbers.get(*slot as usize - 1).map_or_else(|| w.bonus.to_string(), |n| format!("{} {n}", w.slot))), 1.25);
                list.extend(self.saves(*slot).into_iter().map(|s| Entry { text: format!("{} - {}", self.kind(&s.name), self.place(&s.level)), large: false, what: What::Do(Act::Open(*slot, s.path.clone())), saved: Some(s) }));
                list.extend([bar(), back(false)]);
            }
            Page::Save => {
                (title, wide) = (Some(w.save.to_string()), 1.25);
                let saves = self.saves(self.slot);
                list.extend((1..=KEPT).map(|n| {
                    let old = saves.iter().find(|s| s.name == format!("partie{n}")).cloned();
                    let place = old.as_ref().map_or_else(|| w.empty.to_string(), |s| self.place(&s.level));
                    Entry { text: format!("{n} - {place}"), large: false, what: What::Do(Act::Save(n)), saved: old }
                }));
                list.extend([bar(), back(false)]);
            }
            Page::Options => {
                // 1.1 dans le jeu, où les flèches mordent sur le cadre.
                (title, wide) = (Some(w.options.to_uppercase()), 1.25);
                list.push(entry(w.controls, false, What::Go(Page::Controls)));
                list.extend(self.popup.then(|| entry("", false, What::Hardness)));
                list.push(bar());
                list.extend((0..3).map(|i| entry("", false, What::Volume(i))));
                list.extend([entry("", false, What::Subtitles), entry("", false, What::Language), bar(), entry("", false, What::Size), entry("", false, What::Full), entry("", false, What::Sync), entry(w.apply, false, What::Do(Act::Apply)), bar(), back(false)]);
            }
            Page::Controls => {
                (title, wide) = (Some(w.controls.to_string()), 1.3);
                list.extend([Section::Main, Section::Movement, Section::Inventory].map(|s| entry(w.sections[s as usize], false, What::Go(Page::Section(s)))));
                list.extend([bar(), entry("", false, What::Aim), entry(w.reset, false, What::Reset), bar(), back(false)]);
            }
            Page::Section(section) => {
                (title, wide) = (Some(w.controls.to_string()), 1.4);
                list.extend(Keys::section(*section, self.pad).map(|v| entry("", false, What::Bind(v))));
                list.extend([bar(), back(false)]);
            }
            Page::Credits => {
                title = Some(w.credits.to_string());
                list.push(back(false));
            }
            Page::Sure(act) => {
                (title, wide) = (Some(w.sure.to_string()), 1.25);
                list.extend([entry(w.yes, true, What::Do(act.clone())), entry(w.no, true, What::Back)]);
            }
        }
        let mut sheet = Sheet { page, title, entries: list, chosen: None, wide };
        self.fill(&mut sheet);
        sheet
    }

    fn grade(&self) -> Difficulty {
        self.settings.hardness[(self.slot as usize - 1).min(2)]
    }

    /// L'image de la partie choisie, si elle existe.
    pub fn glimpse(&self) -> Option<PathBuf> {
        let sheet = self.sheets.last()?;
        Some(sheet.entries[sheet.chosen?].saved.as_ref()?.path.with_extension("png"))
    }

    fn kind(&self, name: &str) -> String {
        let digits = name.trim_start_matches(|c: char| !c.is_ascii_digit());
        match name.trim_end_matches(|c: char| c.is_ascii_digit()) {
            "auto" => format!("{} {digits}", words().auto),
            "rapide" => format!("{} {digits}", words().quick),
            "partie" => digits.to_string(),
            _ => name.to_string(),
        }
    }

    /// Les réglages montrent leur valeur.
    fn fill(&self, sheet: &mut Sheet) {
        let (w, s) = (words(), &self.settings);
        let c = w.colon;
        let flag = |on| if on { w.on } else { w.off };
        for (i, e) in sheet.entries.iter_mut().enumerate() {
            match e.what {
                What::Sync => e.text = format!("{}{c} {}", w.sync, flag(s.vsync)),
                What::Hardness => e.text = format!("{}{c} {}", w.hardness, w.grades[self.grade() as usize]),
                What::Fresh => e.text = format!("{}{c} {}", w.hardness, w.grades[self.fresh as usize]),
                What::Size => e.text = format!("{}{c} {}x{}", w.size, s.size.0, s.size.1),
                What::Aim => e.text = format!("{}{c} {}", w.mouse, w.aims[usize::from(s.circling)]),
                What::Bind(verb) => {
                    let grip = if self.waiting && sheet.chosen == Some(i) { "...".to_string() } else { s.keys.of(verb, self.pad).map_or_else(|| w.unbound.to_string(), Grip::label) };
                    e.text = format!("{}{c} {grip}", w.verbs[verb as usize]);
                }
                What::Volume(i) => e.text = format!("{}{c}  {}%", [w.effects, w.music, w.voice][i], s.volumes[i]),
                What::Subtitles => e.text = format!("{}{c} {}", w.subtitles, flag(s.subtitles)),
                What::Language => e.text = format!("{}{c} {}", w.language, w.tongue),
                What::Full => e.text = format!("{}{c} {}", w.full, flag(s.full)),
                _ => {}
            }
        }
    }

    fn top(&mut self) -> &mut Sheet {
        self.sheets.last_mut().expect("le menu a toujours une page")
    }

    /// Le centre de la page est-il un aperçu de partie, sur fond noir (LoadingImages) ?
    fn bare(&self) -> bool {
        self.sheets.last().is_some_and(|s| matches!(s.page, Page::Load(_) | Page::Save | Page::Credits))
    }

    pub fn credits(&self) -> bool {
        self.sheets.last().is_some_and(|s| s.page == Page::Credits)
    }

    /// Un geste du joueur ; rend ce qu'il demande à la partie.
    pub fn press(&mut self, press: Press, art: &Art, screen: (f32, f32)) -> Option<Act> {
        match press {
            Press::Step(by) => {
                self.aim = None;
                let sheet = self.top();
                let count = sheet.entries.len() as i32;
                let mut at = sheet.chosen.map_or(if by > 0 { -1 } else { count }, |c| c as i32);
                loop {
                    at = (at + by.signum()).rem_euclid(count.max(1));
                    if sheet.entries.get(at as usize).is_none_or(|e| e.what != What::Bar) {
                        break;
                    }
                }
                sheet.chosen = Some(at as usize);
                noise::flat("UI_Menu_Hover");
                None
            }
            Press::Point(x, y) => {
                let scale = screen.0 / 1920.0;
                self.aim = Some((x / scale, y / scale));
                let row = self.row(art, screen, (x, y));
                let sheet = self.top();
                if row.is_some() && row != sheet.chosen {
                    noise::flat("UI_Menu_Hover");
                }
                sheet.chosen = row;
                None
            }
            Press::Click(x, y) => {
                self.press(Press::Point(x, y), art, screen);
                let sheet = self.top();
                let left = x < screen.0 / 1920.0 * WIDTH * 0.54 * sheet.wide;
                match sheet.chosen.map(|c| &sheet.entries[c].what) {
                    Some(What::Volume(_) | What::Size | What::Fresh) => self.press(Press::Side(if left { -1 } else { 1 }), art, screen),
                    Some(_) => self.press(Press::Confirm, art, screen),
                    None => None,
                }
            }
            Press::Side(by) => {
                let sheet = self.top();
                match sheet.chosen.map(|c| &sheet.entries[c].what).cloned() {
                    Some(What::Volume(i)) => self.settings.volumes[i] = (self.settings.volumes[i] + 10 * by.signum()).clamp(0, 100),
                    Some(What::Size) if !self.sizes.is_empty() => {
                        // Une fenêtre retaillée à la main repart de la première.
                        let (at, count) = (self.sizes.iter().position(|s| *s == self.settings.size), self.sizes.len() as i32);
                        self.settings.size = self.sizes[at.map_or(0, |i| (i as i32 + by.signum()).rem_euclid(count)) as usize];
                    }
                    Some(What::Fresh) => {
                        let count = if self.settings.finished { 3 } else { 2 };
                        self.fresh = [Difficulty::Easy, Difficulty::Medium, Difficulty::Hard][(self.fresh as i32 + by.signum()).rem_euclid(count) as usize];
                    }
                    Some(What::Subtitles | What::Full | What::Aim | What::Sync | What::Hardness) => return self.press(Press::Confirm, art, screen),
                    _ => return None,
                }
                self.changed();
                None
            }
            Press::Back => {
                noise::flat("UI_Menu_Back");
                if self.sheets.len() > 1 {
                    self.sheets.pop();
                    return None;
                }
                if self.popup {
                    return Some(Act::Resume);
                }
                self.open(Page::Sure(Act::Quit));
                None
            }
            Press::Confirm => {
                let sheet = self.top();
                match sheet.chosen.map(|c| sheet.entries[c].what.clone())? {
                    What::Bar | What::Volume(_) => None,
                    What::Size | What::Fresh => self.press(Press::Side(1), art, screen),
                    What::Back => self.press(Press::Back, art, screen),
                    What::Go(page) => {
                        noise::flat("UI_Menu_Click");
                        if page == Page::Credits && self.reel {
                            return Some(Act::Credits);
                        }
                        self.open(page);
                        None
                    }
                    What::Do(act) => {
                        if let Act::New(slot) = act {
                            self.settings.hardness[(slot as usize - 1).min(2)] = self.fresh;
                        }
                        noise::flat(if matches!(act, Act::New(_) | Act::Bonus(_) | Act::Open(..)) { "UI_Menu_StartGame" } else { "UI_Menu_Click" });
                        Some(act)
                    }
                    What::Subtitles => {
                        self.settings.subtitles = !self.settings.subtitles;
                        self.changed();
                        None
                    }
                    What::Language => {
                        self.settings.langue = self.settings.langue.other();
                        self.settings.langue.speak();
                        self.reword();
                        noise::flat("UI_Menu_Change");
                        None
                    }
                    What::Full => {
                        self.settings.full = !self.settings.full;
                        self.changed();
                        None
                    }
                    What::Sync => {
                        self.settings.vsync = !self.settings.vsync;
                        self.changed();
                        None
                    }
                    What::Hardness => {
                        // « Olympian » ne se quitte pas.
                        self.settings.hardness[(self.slot as usize - 1).min(2)] = match self.grade() {
                            Difficulty::Hard => return None,
                            Difficulty::Easy => Difficulty::Medium,
                            Difficulty::Medium => Difficulty::Easy,
                        };
                        self.changed();
                        None
                    }
                    What::Aim => {
                        self.settings.circling = !self.settings.circling;
                        self.changed();
                        None
                    }
                    What::Reset => {
                        self.settings.keys = Keys::default();
                        self.changed();
                        None
                    }
                    What::Bind(_) => {
                        self.waiting = true;
                        self.changed();
                        None
                    }
                }
            }
        }
    }

    fn open(&mut self, page: Page) {
        let mut sheet = self.sheet(page);
        // Au clavier, la première ligne est choisie d'avance.
        let first = if sheet.page == Page::NewSlot { 2 } else { 0 };
        sheet.chosen = Some(first).filter(|_| self.aim.is_none());
        self.sheets.push(sheet);
    }

    fn changed(&mut self) {
        noise::flat("UI_Menu_Change");
        self.refill();
    }

    /// Attend-on une touche ? Elle va alors à `take`, non à `press`.
    pub fn waiting(&self) -> bool {
        self.waiting
    }

    /// WaitForKey : la prise choisie, ou rien si l'on renonce. Une prise de l'autre main ne compte pas.
    pub fn take(&mut self, grip: Option<Grip>) {
        if grip.is_some_and(|g| matches!(g, Grip::Pad(_)) != self.pad) {
            return;
        }
        self.waiting = false;
        let sheet = self.top();
        if let (Some(What::Bind(verb)), Some(grip)) = (sheet.chosen.map(|c| sheet.entries[c].what.clone()), grip) {
            self.settings.keys.bind(verb, grip);
        }
        self.changed();
    }

    /// Le joueur vient de prendre la manette, ou de la poser.
    pub fn grasp(&mut self, pad: bool) {
        if self.pad == pad || self.waiting {
            return;
        }
        self.pad = pad;
        if let Some(page @ Page::Section(_)) = self.sheets.last().map(|s| s.page.clone()) {
            self.sheets.pop();
            self.open(page);
        }
    }

    /// Les mêmes pages, dans une autre langue.
    fn reword(&mut self) {
        let sheets = self.sheets.iter().map(|old| Sheet { chosen: old.chosen, ..self.sheet(old.page.clone()) }).collect();
        self.sheets = sheets;
    }

    fn refill(&mut self) {
        let mut sheets = std::mem::take(&mut self.sheets);
        sheets.iter_mut().for_each(|s| self.fill(s));
        self.sheets = sheets;
    }

    /// Un pas de 1/60 s : la frise avance, la lumière suit la souris ou la ligne choisie.
    pub fn step(&mut self, art: &Art, screen: (f32, f32)) {
        let length = art.size(Pic::Left).0 + art.size(Pic::Right).0;
        self.drift = (self.drift + 0.4) % length;
        let scale = screen.0 / 1920.0;
        let row = self.top().chosen.unwrap_or(0);
        let to = self.aim.or_else(|| self.rows(art, screen).get(row).map(|r| (r.0 / scale, r.1 / scale))).unwrap_or(self.light);
        self.light = (self.light.0 + (to.0 - self.light.0) * 0.1, self.light.1 + (to.1 - self.light.1) * 0.1);
    }

    /// Où est la lumière, en pixels.
    pub fn light(&self, screen: (f32, f32)) -> (f32, f32) {
        let scale = screen.0 / 1920.0;
        (self.light.0 * scale, self.light.1 * scale)
    }

    /// Centre et hauteur de chaque ligne (UpdateMenuEntryLocations).
    fn rows(&self, art: &Art, screen: (f32, f32)) -> Vec<(f32, f32, f32)> {
        let Some(sheet) = self.sheets.last() else { return vec![] };
        let scale = screen.0 / 1920.0;
        let high = |e: &Entry| scale * if e.large { art.big.0.line * 1.5 } else { art.small.0.line };
        let total: f32 = sheet.entries.iter().map(high).sum();
        let mut y = screen.1 / 2.0 - total / 2.0;
        sheet.entries.iter().map(|e| {
            let row = (WIDTH * sheet.wide * scale * 0.54, y, high(e));
            y += row.2;
            row
        }).collect()
    }

    fn row(&self, art: &Art, screen: (f32, f32), (x, y): (f32, f32)) -> Option<usize> {
        let sheet = self.sheets.last()?;
        let inside = x < WIDTH * sheet.wide * screen.0 / 1920.0;
        let rows = self.rows(art, screen);
        rows.iter().zip(&sheet.entries).position(|(r, e)| inside && e.what != What::Bar && (y - r.1).abs() <= r.2 / 2.0)
    }

    /// Frise, bandeau et lignes. `tint` : LastLevelColor.
    pub fn draw(&self, art: &Art, screen: (f32, f32), tint: [f32; 3]) -> Vec<Quad> {
        let Some(sheet) = self.sheets.last() else { return vec![] };
        let (scale, height) = (screen.0 / 1920.0, screen.1);
        let tint = [tint[0], tint[1], tint[2], 1.0];
        let mut p = Painter { art, screen, quads: vec![] };
        let wide = WIDTH * sheet.wide;
        if self.popup {
            p.fill([0.0, 0.0, screen.0, height], [0.0, 0.0, 0.0, 0.6]);
        } else if !self.bare() {
            let mut x = WIDTH - self.drift;
            for pic in [Pic::Left, Pic::Right, Pic::Left] {
                let (w, h) = art.size(pic);
                p.pic(pic, [x * scale, 0.0, w * scale, h * scale], WHITE);
                x += w;
            }
        }
        p.fill([0.0, 0.0, wide * scale, height], tint);
        let rows = self.rows(art, screen);
        if let (Some(title), Some(first)) = (&sheet.title, rows.first()) {
            let (w, h) = art.size(Pic::Select);
            let (x, y) = (first.0, first.1 - 80.0 * scale);
            p.pic(Pic::Select, [x - w / 2.0 * sheet.wide * scale, y - (h / 2.0 + 6.0).floor() * scale, w * sheet.wide * scale, h * scale], tint);
            let size = (art.big.0.width(title), art.big.0.line);
            p.text(&art.big, title, (x - size.0 / 2.0 * scale, y - size.1 / 2.0 * scale), WHITE);
        }
        for (i, (e, &(x, y, _))) in sheet.entries.iter().zip(&rows).enumerate() {
            self.entry(&mut p, sheet, i, e, (x, y), tint);
        }
        let (start, end) = (art.size(Pic::Start).0, art.size(Pic::Side).0);
        p.pic(Pic::Start, [0.0, 0.0, start * scale, height], tint);
        p.pic(Pic::Side, [(wide - end) * scale, 0.0, end * scale, height], tint);
        let middle = (wide * scale + screen.0) / 2.0;
        if self.credits() {
            p.block(words().team, (middle, height / 2.0), None);
        } else if let Some(saved) = sheet.chosen.and_then(|c| sheet.entries[c].saved.as_ref()) {
            let lines = [self.place(&saved.level), ago(saved.when)];
            let lines = lines.each_ref().map(String::as_str);
            if let Some((w, h)) = self.sight {
                let (wide, tall) = (860.0 * scale, 860.0 * scale * h as f32 / w as f32);
                let (x, y) = (middle - wide / 2.0, height / 2.0 - tall / 2.0 - 70.0 * scale);
                for (out, color) in [(9.0, tint), (6.0, BLACK), (3.0, tint)] {
                    let out = out * scale;
                    p.fill([x - out, y - out, wide + 2.0 * out, tall + 2.0 * out], color);
                }
                p.quads.push(quad(FILM, [x, y, wide, tall], [0.0, 0.0, 1.0, 1.0], screen, WHITE, Mode::Plain));
                p.block(&lines, (middle, y + tall + 100.0 * scale), Some(tint));
            } else {
                p.block(&lines, (middle, height / 2.0), Some(tint));
            }
        }
        let grade = match sheet.chosen.map(|c| &sheet.entries[c].what) {
            Some(What::Hardness) => Some(self.grade()),
            Some(What::Fresh) => Some(self.fresh),
            _ => None,
        };
        if let Some(grade) = grade {
            p.block(words().notes[grade as usize], (middle, height * 0.8), Some(tint));
        }
        p.quads
    }

    fn entry(&self, p: &mut Painter, sheet: &Sheet, i: usize, e: &Entry, (x, y): (f32, f32), tint: [f32; 4]) {
        let (art, scale, chosen) = (p.art, p.screen.0 / 1920.0, sheet.chosen == Some(i));
        if e.what == What::Bar {
            let (w, h) = art.size(Pic::Bar);
            let up = if i > 0 && sheet.entries[i - 1].large { h * 1.5 } else { h / 2.0 };
            p.pic(Pic::Bar, [x - w / 2.0 * sheet.wide * scale, y - up * scale, w * sheet.wide * scale, h * scale], tint);
            return;
        }
        if e.large && chosen {
            let (w, h) = art.size(Pic::Select);
            p.pic(Pic::Select, [x - w / 2.0 * scale, y - (h / 2.0 + 6.0) * scale, w * scale, h * scale], tint);
        }
        let font = if e.large { &art.big } else { &art.small };
        // Un nom trop long pour le bandeau s'écrit plus petit.
        let thin = ((WIDTH * sheet.wide - MARGINS) / font.0.width(&e.text).max(1.0)).min(1.0);
        let (width, line) = (font.0.width(&e.text) * thin, font.0.line * thin);
        let at = (x - width / 2.0 * scale, y - line / 2.0 * scale);
        let color = if chosen { PALE } else { BLACK };
        if e.large {
            p.small(font, &e.text, (at.0 + 1.0, at.1 + 1.0), SLATE, thin);
        }
        p.small(font, &e.text, at, color, thin);
        if !e.large && chosen {
            let (w, h) = art.size(Pic::Arrow);
            let (half, both) = (width * scale / 2.0, matches!(e.what, What::Volume(_) | What::Size | What::Fresh));
            let left = [x - half - w * scale - 10.0, y - h / 2.0 * scale, w * scale, h * scale];
            p.turned(Pic::Arrow, left, tint, both);
            if both {
                p.turned(Pic::Arrow, [x + half + 10.0, left[1], left[2], left[3]], tint, false);
            }
        }
    }
}

/// Il y a combien de temps.
fn ago(when: SystemTime) -> String {
    let minutes = SystemTime::now().duration_since(when).map_or(0, |d| d.as_secs() / 60);
    let [now, m, h, d] = words().moments;
    let (text, n) = match minutes {
        0..=1 => (now, 0),
        2..=119 => (m, minutes),
        120..=2879 => (h, minutes / 60),
        _ => (d, minutes / 1440),
    };
    text.replace("{}", &n.to_string())
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Pic {
    White,
    Left,
    Right,
    Side,
    Start,
    Select,
    Bar,
    Arrow,
    /// Taches, relief et coins sombres, étirés sur tout l'écran.
    Surface,
    Bump,
    Vignette,
    /// L'écran de chargement.
    Loading,
}

const FILES: [&str; 11] = [
    "ui-main-background01", "ui-main-background02", "ui-main-sidebox-white", "ui-main-sidebox-white-start", "ui-main-selectionbox-white", "ui-seperationbar-white",
    "ui-selectionarrow-white", "menu-surface", "bumpmap", "vignette", "main-menu",
];

/// Images et polices du menu.
pub struct Art {
    pub textures: Vec<Texture>,
    big: (Font, usize),
    small: (Font, usize),
}

impl Art {
    pub fn load(content: &Path) -> Result<Art, String> {
        let mut textures = vec![Texture { width: 1, height: 1, rgba: vec![255; 4] }];
        for file in FILES {
            let name = format!("UI/Menu/{file}.xnb");
            let path = crate::character::find(content, &name).ok_or_else(|| format!("{name} introuvable"))?;
            let data = fs::read(path).map_err(|e| format!("{name} : {e}"))?;
            textures.push(xnb::read_texture(&data).map_err(|e| format!("{name} : {e}"))?);
        }
        let mut font = |name: &str| load_font(content, name, &mut textures).ok_or_else(|| format!("{name} introuvable"));
        let (mut big, small) = (font("Fonts/CapitalisTypOasis_32.xnb")?, font("Fonts/TimesNewRoman_28.xnb")?);
        // La police des titres n'a pas d'accents, et la queue du Q passe sous la lettre suivante.
        big.0.accent(&mut textures[big.1]);
        ['Q', 'q'].iter().for_each(|q| big.0.tuck(*q, 40.0));
        Ok(Art { textures, big, small })
    }

    fn size(&self, pic: Pic) -> (f32, f32) {
        let t = &self.textures[pic as usize];
        (t.width as f32, t.height as f32)
    }

    /// Une image étirée sur tout l'écran.
    pub fn whole(&self, pic: Pic, screen: (f32, f32), shade: f32) -> Quad {
        quad(BASE + pic as usize, [0.0, 0.0, screen.0, screen.1], [0.0, 0.0, 1.0, 1.0], screen, [shade; 4], Mode::Plain)
    }

    /// Une image de vidéo, au plus grand sans la déformer.
    pub fn film(&self, (width, height): (u32, u32), screen: (f32, f32)) -> Vec<Quad> {
        let scale = (screen.0 / width as f32).min(screen.1 / height as f32);
        let (w, h) = (width as f32 * scale, height as f32 * scale);
        let place = [(screen.0 - w) / 2.0, (screen.1 - h) / 2.0, w, h];
        vec![quad(BASE + Pic::White as usize, [0.0, 0.0, screen.0, screen.1], [0.0, 0.0, 1.0, 1.0], screen, BLACK, Mode::Plain), quad(FILM, place, [0.0, 0.0, 1.0, 1.0], screen, WHITE, Mode::Plain)]
    }

    /// MessageBoxScreen : une question, et la réponse choisie.
    pub fn ask(&self, screen: (f32, f32), question: &str, yes: bool) -> Vec<Quad> {
        let mut p = Painter { art: self, screen, quads: vec![] };
        let mark = |on, text: &str| if on { format!("> {text} <") } else { text.to_string() };
        let (agree, refuse) = (mark(yes, words().yes), mark(!yes, words().no));
        p.block(&[question, "", &agree, &refuse], (screen.0 / 2.0, screen.1 / 2.0), Some([0.89, 0.44, 0.17, 1.0]));
        p.quads
    }

    /// La réponse que désigne la souris : les deux dernières lignes du cadre.
    pub fn answer(&self, screen: (f32, f32), pointer: (f32, f32)) -> Option<bool> {
        let (scale, line) = (screen.0 / 1920.0, self.small.0.line);
        let row = (pointer.1 - screen.1 / 2.0) / (line * scale);
        ((pointer.0 - screen.0 / 2.0).abs() < 250.0 * scale && (0.0..2.0).contains(&row)).then_some(row < 1.0)
    }

    /// LoadingScreen, sans ses conseils.
    pub fn loading(&self, screen: (f32, f32)) -> Vec<Quad> {
        let mut p = Painter { art: self, screen, quads: vec![self.whole(Pic::Loading, screen, 1.0)] };
        p.block(&[words().loading], (screen.0 / 2.0, screen.1 / 2.0), None);
        p.quads
    }
}

struct Painter<'a> {
    art: &'a Art,
    screen: (f32, f32),
    quads: Vec<Quad>,
}

impl Painter<'_> {
    fn turned(&mut self, pic: Pic, place: [f32; 4], color: [f32; 4], flip: bool) {
        let uv = if flip { [1.0, 0.0, -1.0, 1.0] } else { [0.0, 0.0, 1.0, 1.0] };
        self.quads.push(quad(BASE + pic as usize, place, uv, self.screen, color, Mode::Plain));
    }

    fn pic(&mut self, pic: Pic, place: [f32; 4], color: [f32; 4]) {
        self.turned(pic, place, color, false);
    }

    /// Couleur prémultipliée.
    fn fill(&mut self, place: [f32; 4], color: [f32; 4]) {
        self.pic(Pic::White, place, color);
    }

    fn text(&mut self, font: &(Font, usize), text: &str, at: (f32, f32), color: [f32; 4]) {
        self.small(font, text, at, color, 1.0);
    }

    fn small(&mut self, font: &(Font, usize), text: &str, at: (f32, f32), color: [f32; 4], thin: f32) {
        self.quads.extend(font.0.write(text, at, self.screen, self.screen.0 / 1920.0 * thin, BASE + font.1, color, Mode::Plain));
    }

    /// Des lignes centrées, dans un cadre s'il a une couleur ; sans cadre, en clair.
    fn block(&mut self, lines: &[&str], (x, y): (f32, f32), frame: Option<[f32; 4]>) {
        let (art, scale) = (self.art, self.screen.0 / 1920.0);
        let font = &art.small;
        let wide = lines.iter().map(|l| font.0.width(l)).fold(0.0, f32::max);
        let (w, h, line) = ((wide + 80.0) * scale, (font.0.line * lines.len() as f32 + 40.0) * scale, font.0.line * scale);
        if let Some(tint) = frame {
            for (out, color) in [(9.0, tint), (6.0, BLACK), (3.0, tint)] {
                let out = out * scale;
                self.fill([x - w / 2.0 - out, y - h / 2.0 - out, w + 2.0 * out, h + 2.0 * out], color);
            }
        }
        let color = if frame.is_some() { BLACK } else { PALE };
        for (i, text) in lines.iter().enumerate() {
            let at = (x - font.0.width(text) / 2.0 * scale, y - h / 2.0 + 20.0 * scale + line * i as f32);
            self.text(font, text, at, color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn art() -> Art {
        let plain = || Texture { width: 100, height: 20, rgba: vec![] };
        Art { textures: (0..14).map(|_| plain()).collect(), big: (Font::blank(40.0), 12), small: (Font::blank(30.0), 13) }
    }

    fn texts(menu: &Menu) -> Vec<&str> {
        menu.sheets.last().unwrap().entries.iter().filter(|e| e.what != What::Bar).map(|e| e.text.as_str()).collect()
    }

    const SCREEN: (f32, f32) = (1920.0, 1080.0);

    #[test]
    fn accueil_sans_partie() {
        let (art, mut menu) = (art(), Menu::new(None, 1, false, HashMap::new(), Settings::default()));
        assert_eq!(texts(&menu), ["Campaign", "Options", "Credits", "Quit"]);
        menu.press(Press::Step(1), &art, SCREEN);
        assert_eq!(menu.press(Press::Confirm, &art, SCREEN), Some(Act::New(1)));
        // Échap demande confirmation, puis « No » ramène à l'accueil.
        assert_eq!(menu.press(Press::Back, &art, SCREEN), None);
        assert_eq!(texts(&menu), ["Yes", "No"]);
        assert_eq!(menu.press(Press::Confirm, &art, SCREEN), Some(Act::Quit));
        menu.press(Press::Step(1), &art, SCREEN);
        assert_eq!(menu.press(Press::Confirm, &art, SCREEN), None);
        assert_eq!(menu.sheets.len(), 1);
    }

    #[test]
    fn reglages_a_la_souris() {
        let (art, mut menu) = (art(), Menu::new(None, 1, true, HashMap::new(), Settings::default()));
        menu.open(Page::Options);
        menu.sizes = vec![(1280, 720), (1920, 1080)];
        let rows = menu.rows(&art, SCREEN);
        menu.press(Press::Click(rows[4].0 - 30.0, rows[4].1), &art, SCREEN);
        menu.press(Press::Click(rows[6].0, rows[6].1), &art, SCREEN);
        // Hors du bandeau ou sur un trait, rien n'est choisi.
        menu.press(Press::Click(1500.0, rows[6].1), &art, SCREEN);
        menu.press(Press::Click(rows[8].0, rows[8].1), &art, SCREEN);
        menu.press(Press::Click(rows[9].0 + 30.0, rows[9].1), &art, SCREEN);
        assert_eq!(menu.settings, Settings { volumes: [100, 90, 100], subtitles: true, size: (1920, 1080), ..Settings::default() });
        assert_eq!(menu.press(Press::Click(rows[12].0, rows[12].1), &art, SCREEN), Some(Act::Apply));
        assert_eq!(Settings::read(&menu.settings.write()), menu.settings);
        assert_eq!(Settings::read("musique 250\nvoix ?\nautre 3\nfenetre 0x5\ntouche Jump\nbouton ?"), Settings::default());
        assert_eq!(texts(&menu)[3], "Music:  90%");
        // La difficulté de cette partie change d'un clic ; « Olympian » reste.
        menu.press(Press::Click(rows[1].0, rows[1].1), &art, SCREEN);
        assert_eq!((menu.settings.hardness[0], texts(&menu)[1]), (Difficulty::Easy, "Difficulty: Warrior"));
        menu.settings.hardness[0] = Difficulty::Hard;
        menu.press(Press::Click(rows[1].0, rows[1].1), &art, SCREEN);
        assert_eq!(Settings::read(&menu.settings.write()).hardness[0], Difficulty::Hard);
    }

    #[test]
    fn touche_choisie() {
        use sdl3::keyboard::Scancode;
        use sdl3::gamepad::Button;
        let (art, mut menu) = (art(), Menu::new(None, 1, true, HashMap::new(), Settings::default()));
        menu.open(Page::Section(Section::Movement));
        (0..3).for_each(|_| _ = menu.press(Press::Step(-1), &art, SCREEN));
        menu.press(Press::Confirm, &art, SCREEN);
        assert!(menu.waiting() && texts(&menu)[4] == "Jump: ...");
        // Un bouton de manette ne répond pas pour le clavier ; renoncer garde l'ancienne.
        menu.take(Some(Grip::Pad(keys::Knob::Button(Button::West))));
        assert!(menu.waiting());
        menu.take(None);
        assert_eq!(menu.settings.keys, Keys::default());
        menu.press(Press::Confirm, &art, SCREEN);
        menu.take(Some(Grip::Key(Scancode::F2)));
        assert_eq!(menu.settings.keys.of(Verb::Jump, false), Some(Grip::Key(Scancode::F2)));
        assert_eq!(Settings::read(&menu.settings.write()), menu.settings);
        // Manette en main, la page n'a plus que le saut.
        menu.grasp(true);
        assert_eq!(texts(&menu), ["Jump: A", "Roll: B", "Back"]);
    }
}
