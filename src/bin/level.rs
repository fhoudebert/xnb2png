//! Affiche un niveau et, avec --play, permet de le parcourir.
//! F3 : collisions. P : cadrer le joueur. Origine : tout le niveau.
//! --play : souris pour viser, clic gauche pour frapper ou tirer, droit pour le bouclier, milieu pour lancer.
//! Ou flèches (ou WASD, touches ZQSD d'un clavier français) pour courir, Maj pour marcher, Espace pour sauter, Bas pour s'accroupir,
//! Haut et Bas pour escalader, Bas + Espace pour descendre d'une plateforme, E pour les portes et
//! pour ramasser, J pour frapper (Haut ou Bas orientent le coup), K pour lever le bouclier,
//! tenir J avec un arc, un javelot ou une bombe pour viser (Haut, Bas) et relâcher pour tirer,
//! I pour lancer l'arme en main, 1 armes, 2 flèches, 3 bombes, 4 fioles, C pour fabriquer, V pour choisir l'armure visible, N pour le carnet (billets et objectifs), Q pour changer de bouclier, F pour boire un nectar. L : éclairage.
//! Pendant un dialogue : E, Entrée, Espace ou clic pour la suite, Haut et Bas pour choisir, Échap pour passer les répliques.
//! Un piège ou une mine en main : J ou clic gauche le pose, I ou clic du milieu le lance.
//! Sans nom de niveau : l’écran d’accueil. Échap : menu de pause.
//! F5 : enregistrer la partie, F9 : reprendre la dernière ; --continue la reprend dès le lancement.
#[path = "../gpu.rs"]
#[allow(dead_code)]
mod gpu;

use gpu::Gpu;
use sdl3::audio::{AudioCallback, AudioFormat, AudioSpec, AudioStream};
use sdl3::event::Event;
use sdl3::gamepad::Button;
use sdl3::keyboard::Scancode;
use sdl3::mouse::MouseButton;
use sdl3::video::WindowPos;
use std::collections::{HashMap, VecDeque};
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;
use xnb2png::actors::{self, Fixed, Hero, Npc};
use xnb2png::bonus;
use xnb2png::combat;
use xnb2png::crowd::Crowd;
use xnb2png::dialogue::{self, Chat, State};
use xnb2png::doors::{self, Leads, Lock};
use xnb2png::equipment::Equipment;
use xnb2png::character::{find, player_color, without_comments};
use xnb2png::film::Film;
use xnb2png::font::{self, Font};
use xnb2png::game::{Input, Play};
use xnb2png::hud::{self, Fades, Hud, Pointer, Quad};
use xnb2png::install;
use xnb2png::inventory::{Inventory, Potion, Tab, Ware};
use xnb2png::keys::{Grip, Knob, Verb};
use xnb2png::langue::{phrase, tr, Langue};
use xnb2png::level::{self, Camera, Level, Signal};
use xnb2png::loot::{Dice, Gain, Loot, Spill};
use xnb2png::memory::Memory;
use xnb2png::menu::{self, Act, Art, Menu, Pic, Settings};
use xnb2png::movers::Motion;
use xnb2png::music::{Mood, Score, Soundtrack};
use xnb2png::noise::{self, Bank, Noise, Throat};
use xnb2png::pad::{Pads, Tap};
use xnb2png::particles::Particles;
use xnb2png::water;
use xnb2png::physics::{Vec2, STEP};
use xnb2png::save::{Keep, Save, Shelf};
use xnb2png::scene::{Mode, Vertex};
use xnb2png::sentry;
use xnb2png::shots::{Launch, Owner, Shots};
use xnb2png::skin::Skin;
use xnb2png::sound;
use xnb2png::steles;
use xnb2png::story::{Cue, Deed, Saga, Story, Talk};
use xnb2png::trade::{self, Line, Catalog, Desk, Offer, Panel};
use xnb2png::traps;
use xnb2png::xnb;

const CAPTURE: (u32, u32) = (1600, 900);
/// Secondes entre la mort du joueur et la reprise du niveau.
const RETRY_DELAY: f32 = 3.0;
const LOCKPICK: &str = "Consumables/lockpick01";
/// Fabrication : touche du jeu, sur la position physique de C.

const POTIONS: [Potion; 3] = [Potion::Power, Potion::Dexterity, Potion::Ward];

#[path = "level/apollo.rs"]
mod apollo;
#[path = "level/ares.rs"]
mod ares;
#[path = "level/athena.rs"]
mod athena;
#[path = "level/forest.rs"]
mod forest;
#[path = "level/finale.rs"]
mod finale;
#[path = "level/hades.rs"]
mod hades;
#[path = "level/sea.rs"]
mod sea;
#[path = "level/zeus.rs"]
mod zeus;
#[path = "level/troie.rs"]
mod troie;

/// Un marchand : son nom, ses marchandises et, s'il vend des progressions, laquelle et jusqu'à quel niveau.
struct Shop {
    /// Identifiant du marchand dans le niveau.
    id: i32,
    name: String,
    sells: Vec<Offer>,
    teaches: Option<(Line, u32)>,
    /// Ce qu'il offre au cours d'un dialogue.
    gifts: Vec<Offer>,
}

/// LastGuardPay : le temps sans nouvelle amende, et ce qu'elle coûte.
const AMNESTY: f32 = 250.0;
const FINE: i32 = 20;

/// Un dialogue en cours.
struct Talking {
    /// La gorge de celui qui parle.
    throat: u32,
    who: i32,
    talk: Talk,
    chat: Chat,
    /// Celui qui fait le dernier geste.
    speaker: i32,
    /// La boutique ou les cadeaux sont sous nos yeux.
    trading: bool,
    /// EndDelay restant.
    pause: f32,
}

impl Talking {
    /// Le joueur écoute : il ne bouge plus.
    fn holds(&self) -> bool {
        self.talk.scene || self.chat.state != State::Speaking
    }
}

/// Un niveau chargé, avec son joueur à part pour pouvoir modifier les portes.
struct Scene {
    name: String,
    level: Level,
    /// Flèches, armes lancées et bombes.
    shots: Shots,
    /// Feu, fumée et éclats.
    particles: Particles,
    hero: Option<Hero>,
    gear: Equipment,
    /// Police des info-bulles et indice de sa texture.
    font: Option<(Font, usize)>,
    /// Settings/Singleplayer.xml : nom affiché de chaque niveau.
    maps: Vec<(String, String)>,
    /// Content/UI/hud-overlay : le vignettage.
    overlay: Option<usize>,
    hud: Option<Hud>,
    /// Ce que donne chaque objet à ramasser, par classe.
    wares: HashMap<String, Gain>,
    loot: Loot,
    catalog: Catalog,
    /// Marchandises entamées, par rang du marchand.
    stocks: HashMap<usize, Vec<Offer>>,
    /// Nom et marchandises de chaque personnage (les personnages sortent de la scène en jeu).
    shops: Vec<Shop>,
    /// Habillage de chaque pièce d'armure.
    skins: HashMap<String, Skin>,
    /// Boutique, atelier ou coffre ouvert.
    panel: Option<Panel>,
    /// NoSaving : on n'enregistre pas ici.
    no_saving: bool,
    /// NoFollowerSpawning : ni sentinelle ni compagnon.
    no_followers: bool,
    /// Dernier message, et le temps qu'il reste affiché.
    note: (String, f32),
    /// Messages qui attendent leur tour.
    notes: VecDeque<String>,
    story: Story,
    talking: Option<Talking>,
    /// Dossier Dialog, s'il est là.
    dialogs: Option<PathBuf>,
    /// Où regarde la caméra pendant un dialogue (pixels), et combien elle s'y attarde, de 0 à 1.
    gaze: ((f32, f32), f32),
    /// À cheval, la caméra regarde devant (LookAround), en pixels.
    lead: (f32, f32),
    /// Partie tout juste écrite, dont il faut prendre l'image (SavedGameImage).
    snap: Option<PathBuf>,
    /// « Look Around » : où la caméra doit aller, tant qu'on tient la touche.
    look: Option<(f32, f32)>,
    /// Le joueur est entré : les événements du niveau ont commencé.
    entered: bool,
    /// Story::turn la dernière fois que le niveau et ses habitants en ont tenu compte.
    heeded: u32,
    /// Ce que l'on vient de prendre : entité du niveau, s'il en est une, et classe.
    picked: Vec<(Option<i32>, String)>,
    /// L'histoire demande une sauvegarde automatique.
    autosave: bool,
    /// Dernier point sûr (LastOngroundWaypointPosition), là où un scénario rattrape les chutes.
    haven: Option<(f32, f32)>,
    /// Où le joueur monte quand les dieux l'emportent : niveau, étiquette d'arrivée et durée.
    rise: Option<(String, String, f32)>,
    /// Une divinité va paraître : dans combien de temps, et où.
    burst: Option<(f32, Vec2)>,
    /// Niveau et arrivée où un scénario l'envoie.
    exit: Option<(String, String)>,
    /// Obscurité de l'écran, de 0 à 1.
    shade: f32,
    /// On arrive d'une montée divine : à genoux, sous une pluie de pierres.
    risen: bool,
    /// Les dieux l'emportent hors d'ici.
    sent: bool,
    /// Un scénario tient le joueur immobile.
    frozen: bool,
    /// Durée du voyage en barque ; coupes bues chez Dionysos depuis le dernier pas, et si l'on a commencé.
    voyage: f32,
    sips: u32,
    tipsy: bool,
    dice: Dice,
    /// Scénarios des Enfers et de la forêt.
    styx: hades::Styx,
    hunt: forest::Hunt,
    /// Ceux d'Apollon et d'Arès.
    sun: apollo::Sun,
    war: ares::War,
    /// Celui de la mer.
    tide: sea::Tide,
    /// Celui d'Athéna.
    maze: athena::Maze,
    /// Et celui de Zeus.
    storm: zeus::Storm,
    /// Et celui du dernier combat.
    finale: finale::Finale,
    troie: troie::Troie,
    /// World.SlowMo : 1 au pas normal.
    slow: f32,
    /// Camera.TargetZoom.
    zoom: f32,
    /// La musique du lieu, et celle d'un événement (TriggeredMusic) : attend-elle le joueur quand il part ?
    score: Score,
    tune: Option<(String, bool)>,
    intense: bool,
    /// Jusqu'à quand sonnent la victoire et le combat (VictoryMusicTime, CombatMusicTime).
    triumph: f32,
    battle: f32,
    /// Tirages des bruits du décor, à part : le reste du jeu n'en dépend pas.
    whim: Dice,
    /// Celui à qui l'on parle n'a pas fini sa phrase.
    voiced: bool,
    /// Gorges qui parlent encore.
    uttering: Vec<u32>,
    /// L'inventaire a changé : il faut se rééquiper.
    redress: bool,
    /// Depuis quand l'eau empoisonnée le tient, et quand elle blessera de nouveau.
    poison: (f32, f32),
    /// Depuis quand on est entré dans le niveau, et d'où l'on vient.
    since: f32,
    last: String,
    /// Touches des cases de l'inventaire, le bouclier en dernier.
    tags: [String; 5],
    /// Touches que citent les conseils : fabriquer, ouvrir le carnet.
    taught: [String; 2],
    /// Le joueur tient une manette.
    pad: bool,
    /// Équipements déjà chargés, par classe.
    outfits: HashMap<String, Equipment>,
    colors: HashMap<&'static str, [f32; 3]>,
}

/// Ce que l'on porte à bout de bras, et que l'on peut reposer.
const CARRIED: [&str; 5] = ["Carry/boulder", "Carry/block", "Carry/vase_explode", "Carry/daphne-water", "Carry/diomedes-water"];

/// PotionTime du vin de Dionysos, en secondes.
const WINE: f32 = 6.0;

impl Scene {
    /// `from` : niveau quitté et identifiant de la porte empruntée.
    /// `bag` : l'inventaire, conservé d'un niveau à l'autre.
    fn load(content: &Path, name: &str, from: Option<(&str, &str)>, keep: &Keep, seed: u64) -> Result<Self, Box<dyn Error>> {
        let mut level = Level::load(content, name)?;
        let mut hero = level.hero.take();
        if let (Some(hero), Some((last, door))) = (&mut hero, from) {
            // StartpointTag : une porte de ce numéro, une étiquette, sinon une porte qui vient de là. « Start » : rien de tout cela.
            let exact = level.portals.iter().any(|p| p.door_id == door && matches!(&p.leads, Leads::Level(to) if to.eq_ignore_ascii_case(last)));
            let tag = level.place(door).filter(|_| !exact && !door.is_empty()).map(|(x, y)| (x * level::UNIT, y * level::UNIT));
            if door.eq_ignore_ascii_case("start") {
                hero.placed = true;
            } else if let Some(position) = tag.or_else(|| doors::arrival(&level.portals, last, door)) {
                hero.spawn.position = position;
                hero.placed = true;
            }
        }
        println!("{name} : {} textures ; non affichés : {:?}", level.textures.len(), level.skipped);
        let maps = map_names(&level::maps(content));
        // DrawGameText : TimesNewRoman 22, ou la police de dialogue à défaut.
        let font = ["Fonts/TimesNewRoman_22.xnb", "dialogueFont.xnb", "font.xnb"].iter().find_map(|name| hud::load_font(content, name, &mut level.textures));
        let hud = Hud::load(content, &mut level.textures).map_err(|e| eprintln!("interface : {e}")).ok();
        let wares = level.items.iter().filter_map(|i| Some((i.classfile.clone(), Gain::load(content, &i.classfile)?.0))).collect();
        let colors_xml = find(content, "Settings/Colors.xml").and_then(|p| fs::read_to_string(p).ok()).unwrap_or_default();
        let colors = ["Green", "Red"].into_iter().filter_map(|n| Some((n, player_color(&colors_xml, n)?.map(|c| f32::from(c) / 255.0)))).collect();
        let overlay = find(content, "UI/hud-overlay.xnb").and_then(|p| fs::read(p).ok()).and_then(|data| match xnb::read_texture(&data) {
            Ok(texture) => {
                level.textures.push(texture);
                Some(level.textures.len() - 1)
            }
            Err(e) => {
                eprintln!("UI/hud-overlay.xnb : {e}");
                None
            }
        });
        let xml = level::maps(content);
        let memory = keep.levels.get(&name.to_lowercase()).filter(|m| !forgets(&xml, name, m));
        if let Some(memory) = memory {
            level.recall(memory);
        }
        level.moor();
        let mut story = Story::load(content, name, memory.map_or_else(Default::default, |m| m.triggers.clone()));
        for npc in level.npcs.iter().filter(|n| !n.spawn.own.is_empty()) {
            story.brief(npc.spawn.id, &npc.spawn.own);
        }
        if name.eq_ignore_ascii_case("agora-dionysus") {
            level.reserve("DionysusWine", "dionysus-start");
        }
        let known = |c: &str| story.holds(&keep.saga, None, c);
        level.lift(known);
        level.veil(known);
        let dialogs = dialogue::folder(content);
        if dialogs.is_none() {
            // Sans répliques, seuls comptent les dialogues qui changent quelque chose.
            for npc in &mut level.npcs {
                npc.part.talks.retain(|t| !t.is_idle());
            }
        }
        let particles = Particles::load(content, level.ambients.iter().map(|a| a.effect.clone()), &mut level.textures, seed);
        let left = memory.map_or(&[][..], |m| &m.left);
        let spills: Vec<Spill> = level.spills().cloned().chain(level.npcs.iter().map(Npc::spill)).chain([Spill { always: CARRIED.iter().map(|c| c.to_string()).collect(), ..Spill::default() }].iter().filter(|_| level.items.iter().any(|i| i.classfile.starts_with("Carry")) || name.eq_ignore_ascii_case("ares-eris")).cloned()).chain([Spill { always: zeus::GIFTS.iter().map(|c| c.to_string()).collect(), ..Spill::default() }].iter().filter(|_| name.eq_ignore_ascii_case("zeus-palace")).cloned()).chain([Spill { always: left.iter().map(|l| l.classfile.clone()).collect(), ..Spill::default() }]).collect();
        let color = hero.as_ref().map_or([1.0; 4], Hero::color);
        let mut loot = Loot::load(content, name, &spills, color, &mut level.textures, seed);
        loot.restore(left);
        // Pièges du niveau, puis ceux que le joueur y a laissés.
        let mut traps: Vec<_> = level.snares.drain(..).map(|s| (s.classfile, s.position, s.rotation, Some(s.id), None)).collect();
        traps.extend(left.iter().filter(|l| l.armed).map(|l| (l.classfile.clone(), l.position, l.rotation, None, l.strength)));
        let shops: Vec<Shop> = level.npcs.iter().map(|n| Shop { id: n.spawn.id, name: n.look.name.clone(), sells: n.look.sells.clone(), teaches: n.look.teaches, gifts: n.look.gifts.clone() }).collect();
        let kept = memory.map(|m| &m.stocks);
        let stocks = shops.iter().enumerate().filter_map(|(i, s)| Some((i, kept?.get(&s.id)?.clone()))).collect();
        let skins = hero.as_ref().map_or_else(HashMap::new, |h| actors::armor_skins(content, h.assets()));
        for stele in &mut level.steles {
            let picture = find(content, &format!("{}.xnb", stele.picture.replace('\\', "/"))).and_then(|p| fs::read(p).ok()).and_then(|d| xnb::read_texture(&d).ok());
            if let Some(picture) = picture {
                stele.image = Some((level.textures.len(), (picture.width as f32, picture.height as f32)));
                level.textures.push(picture);
            }
        }
        let tide = if level.compass.is_some() { sea::charts(content, name, keep, &mut level.textures) } else { Default::default() };
        let mut scene = Scene { name: name.to_string(), level, shots: Shots::default(), particles, hero, gear: Equipment::default(), font, maps, overlay, hud, wares, outfits: HashMap::new(), colors, loot, shops, skins, catalog: Catalog::default(), stocks, panel: None, no_saving: map_has(&xml, name, "<NoSaving>true"), no_followers: map_has(&xml, name, "<NoFollowerSpawning>true"), note: (String::new(), 0.0), notes: VecDeque::new(), story, entered: memory.is_some_and(|m| m.staying), heeded: 0, picked: vec![], talking: None, dialogs, gaze: ((0.0, 0.0), 0.0), lead: (0.0, 0.0), snap: None, look: None, autosave: false, haven: None, rise: None, burst: None, exit: None, shade: if from.is_some() { 1.0 } else { 0.0 }, risen: keep.risen, sent: false, frozen: false, voyage: 0.0, sips: 0, tipsy: false, dice: Dice::new(seed), styx: Default::default(), hunt: Default::default(), sun: Default::default(), war: Default::default(), tide, maze: Default::default(), storm: Default::default(), finale: Default::default(), troie: Default::default(), slow: 1.0, zoom: 1.0, voiced: false, uttering: vec![], score: Score::read(&xml, name), tune: memory.and_then(|m| m.music.clone()), intense: false, triumph: 0.0, battle: 0.0, whim: Dice::new(seed ^ 1), redress: false, poison: (0.0, 0.0), since: 0.0, last: from.map_or(String::new(), |f| f.0.to_string()), tags: ["1", "2", "3", "4", "Q"].map(String::from), taught: ["C", "N"].map(String::from), pad: false };
        for (classfile, at, rotation, id, strength) in traps {
            scene.set_trap(content, &classfile, at, rotation, id, strength);
        }
        if let Some((last, door)) = from {
            scene.ford(last, door, keep);
            if door == "compass" {
                scene.aboard();
            }
        } else if name.eq_ignore_ascii_case("hades-lethe") {
            scene.ford("", "", keep);
        }
        scene.equip(content, &keep.bag);
        Ok(scene)
    }

    /// Tend un piège déjà en place ; `id` : il vient du niveau, et il est rouge.
    fn set_trap(&mut self, content: &Path, classfile: &str, at: Vec2, rotation: f32, id: Option<i32>, strength: Option<f32>) {
        let mut gear = Equipment::default();
        if let Err(e) = gear.equip(content, classfile, &mut self.level.textures) {
            eprintln!("{e}");
        }
        let Some((ammo, image)) = gear.missile else { return };
        let (owner, color) = if id.is_some() { (Owner::Level, "Red") } else { (Owner::Player, "Green") };
        let [r, g, b] = colors_of(&self.colors, color);
        let ware = Ware::load(content, classfile).map(|(w, _)| (w.clone(), strength.unwrap_or(w.strength)));
        self.shots.set(Launch { owner, ammo, image, color: [r, g, b, 1.0], from: at, center: at, velocity: (0.0, 0.0), ware }, rotation, id);
    }

    /// Ce qui reposait sur une trappe tombe : un rocher, ou une mine qui sautera en bas.
    fn let_fall(&mut self, content: &Path, classfile: &str, at: Vec2) {
        let mut gear = Equipment::default();
        if let Err(e) = gear.equip(content, classfile, &mut self.level.textures) {
            eprintln!("{e}");
        }
        let Some((ammo, image)) = gear.missile else { return };
        let [r, g, b] = colors_of(&self.colors, "Green");
        self.shots.fall(Launch { owner: Owner::Player, ammo, image, color: [r, g, b, 1.0], from: at, center: at, velocity: (0.0, 0.0), ware: None });
    }

    /// Montre les effets demandés par les projectiles, et les flammes de ceux qui brûlent.
    fn blaze(&mut self, play: &Play, crowd: Option<&Crowd>) {
        for cue in self.shots.cues.drain(..) {
            self.particles.trigger(&cue.effect, cue.at, cue.age);
        }
        if let Some(at) = play.torch() {
            let flame = play.gear.missile.as_ref().and_then(|(a, _)| a.flame.as_deref()).filter(|f| f.contains("lightning")).unwrap_or("fire-fuse");
            self.particles.trigger(flame, at, Some(play.fighter.time));
            self.level.glow(at, 5.0, 0.3);
        }
        // FLICKER1 : la flamme vacille.
        let flame = play.lamp().map(|(at, range)| (at, range * (1.0 + 0.04 * (play.fighter.time * 17.0).sin())));
        if let Some((at, _)) = flame {
            self.particles.trigger("fire-lamp", at, Some(play.fighter.time));
            noise::hold(3 << 40, Bank::Effects, "Torch_Loop_Medium", at, 1.0);
        }
        self.level.lantern(flame);
        let player = play.fighter.burning().map(|left| (play.body.position, left));
        for (at, left) in crowd.into_iter().flat_map(Crowd::burning).chain(player) {
            // NextFireBurnEffect : tous les dixièmes de seconde.
            if (left * 10.0).floor() != ((left + STEP) * 10.0).floor() {
                self.particles.trigger("fire-status", at, None);
            }
            self.level.glow(at, 20.0, 0.25);
        }
        // ParticleEnt : ceux que l'on voit seulement.
        let here = play.body.position;
        for a in self.level.ambients.iter_mut().filter(|a| a.on && (a.at.0 - here.0).abs() < 75.0 && (a.at.1 - here.1).abs() < 45.0) {
            a.age += STEP;
            self.particles.repeat(&a.effect, a.at, Some(a.age), a.period);
        }
        self.particles.update();
    }

    /// Engine.SaveLevel : l'état du niveau, au moment d'en sortir ou, `staying`, d'enregistrer la partie.
    fn remember(&self, crowd: Option<&Crowd>, staying: bool) -> (String, Memory) {
        let mut memory = Memory { staying, triggers: self.story.local.clone(), ..self.level.remember() };
        memory.music = self.tune.clone().filter(|t| staying || t.1);
        // Un cadeau pris l'est pour de bon ; les étals, eux, se regarnissent quand on part.
        let kept = self.stocks.iter().filter_map(|(i, offers)| Some((self.shops.get(*i)?, offers))).filter(|(s, _)| staying || !s.gifts.is_empty());
        memory.stocks = kept.map(|(s, offers)| (s.id, offers.clone())).collect();
        memory.left.extend(self.loot.left().chain(self.shots.left()));
        if let Some(crowd) = crowd {
            crowd.remember(&mut memory);
        }
        (self.name.to_lowercase(), memory)
    }

    /// Montre un message au-dessus de la barre de vie.
    fn say(&mut self, text: &str) {
        let text = tr(text);
        println!("{text}");
        // Le temps de lire un billet.
        self.note = (text.to_string(), (text.len() as f32 / 14.0).clamp(3.0, 15.0));
    }

    /// Message de l'histoire : il attend que le précédent ait été lu.
    fn announce(&mut self, text: String) {
        if self.note.1 > 0.0 {
            self.notes.push_back(text);
        } else {
            self.say(&text);
        }
    }

    /// Trigger d'un objet que l'on vient de prendre, d'ouvrir ou d'emprunter.
    fn whisper(&mut self, saga: &mut Saga, id: i32) {
        let words = self.level.charm(id).and_then(|c| c.words.clone());
        if let Some(words) = words.filter(|w| !self.story.holds(saga, None, w)) {
            self.story.add(saga, &words);
        }
    }

    /// Ce que l'on a pris sert aussi l'histoire ; un billet se lit aussitôt.
    fn follow(&mut self, content: &Path, keep: &mut Keep) {
        for (id, classfile) in std::mem::take(&mut self.picked) {
            let cue = Cue::load(content, &classfile);
            if let Some(event) = cue.taken {
                self.story.run(&mut keep.saga, &event, None);
            }
            // ForceSwitchToAndUseOnPickup : ce vin se boit aussitôt.
            if classfile.ends_with("DionysusWine") {
                keep.bag.remove(&classfile, 1);
                self.sips += 1;
            }
            for extra in cue.extras {
                if let Some((ware, count)) = Ware::load(content, &extra) {
                    keep.bag.add(ware, count);
                    self.redress = true;
                }
            }
            if let Some((map, tag)) = cue.rise {
                self.rise = Some((map, tag, 2.0));
            }
            if let Some(id) = id {
                self.whisper(&mut keep.saga, id);
            }
            if let Some(note) = keep.bag.stacks.iter().find(|s| s.ware.classfile == classfile).and_then(|s| s.ware.note.clone()) {
                self.say(&note);
            }
        }
    }

    /// Un pas d'histoire : zones, interrupteurs, morts, rencontres, puis leurs effets.
    fn unfold(&mut self, play: &Play, mut crowd: Option<&mut Crowd>, keep: &mut Keep) {
        if !std::mem::replace(&mut self.entered, true) {
            self.story.enter(&mut keep.saga);
        }
        self.story.wait(&mut keep.saga, STEP);
        let here = play.body.position;
        crowd.iter_mut().for_each(|c| (c.menaced, c.trespass, c.purse, c.amnesty) = (false, false, keep.purse.coins.max(0) as u32, keep.amnesty > 0.0));
        if play.fighter.alive() {
            for (signal, words) in self.level.tread(here, play.size()) {
                match (signal, crowd.as_deref_mut()) {
                    (Signal::Level, _) => self.story.add(&mut keep.saga, &words),
                    (Signal::World, _) => self.story.add_world(&mut keep.saga, &words),
                    (Signal::Alarm, Some(crowd)) => crowd.provoke(here, &self.level.solids),
                    (Signal::Threat, Some(crowd)) => crowd.menaced = true,
                    (Signal::Hostile, Some(crowd)) => crowd.trespass = true,
                    (Signal::Alarm | Signal::Threat | Signal::Hostile, None) => {}
                    (Signal::Music, _) => self.tune = Some((words, false)),
                }
            }
        }
        for i in std::mem::take(&mut self.level.tripped) {
            let switch = &self.level.switches[i];
            let (words, story, saga) = (switch.words.clone(), &mut self.story, &mut keep.saga);
            match (switch.pulled, switch.world) {
                (true, true) => story.add_world(saga, &words),
                (true, false) => story.add(saga, &words),
                (false, true) => story.drop_world(saga, &words),
                (false, false) => story.drop_level(&words),
            }
        }
        for event in std::mem::take(&mut self.level.omens) {
            self.story.run(&mut keep.saga, &event, None);
        }
        if let Some(crowd) = crowd.as_deref_mut().filter(|_| play.fighter.alive()) {
            let (story, saga) = (&self.story, &keep.saga);
            if crowd.populate(&mut self.level.spawners, here, self.since < 1.0, &mut self.dice, |c| story.holds(saga, None, c)) {
                self.heeded = self.story.turn.wrapping_sub(1);
            }
        }
        // Avant les rencontres : qui est là, et qui a déjà quitté la scène ?
        self.fulfil(crowd.as_deref_mut(), keep);
        if let Some(crowd) = crowd.as_deref_mut() {
            for (who, event) in std::mem::take(&mut crowd.arrivals) {
                if !event.is_past(|c| self.story.holds(&keep.saga, Some(who), c)) {
                    self.story.run(&mut keep.saga, &event, Some(who));
                }
            }
            for (who, event) in std::mem::take(&mut crowd.dirges) {
                self.story.run(&mut keep.saga, &event, Some(who));
            }
            let met = {
                let (story, saga) = (&self.story, &keep.saga);
                (play.fighter.alive() && self.talking.is_none() && self.panel.is_none()).then(|| crowd.hails(here, &self.level.solids, |who, c| story.holds(saga, Some(who), c))).flatten()
            };
            if let Some((who, name, talk)) = met {
                if talk.fine {
                    // Qu'il paie ou non, on ne l'arrêtera plus avant longtemps.
                    keep.amnesty = AMNESTY;
                }
                self.hear(&mut keep.saga, who, name, talk);
            }
        }
        self.converse(play, crowd.as_deref_mut(), keep);
        self.fulfil(crowd, keep);
        if self.note.1 <= 0.0 {
            if let Some(next) = self.notes.pop_front() {
                self.say(&next);
            }
        }
    }

    /// Les scénarios (LevelScripts) portés.
    fn stage<'a>(&mut self, content: &Path, play: &mut Play<'a>, crowd: Option<&mut Crowd<'a>>, keep: &mut Keep, input: Input) {
        self.since += STEP;
        let name = self.name.to_lowercase();
        if name.starts_with("village-") || name == "agora-gate" {
            self.stage_village(&name, play, keep, input);
        }
        let mut crowd = crowd;
        if let Some(crowd) = crowd.as_deref_mut().filter(|_| self.since <= STEP * 1.5) {
            // Pêcheurs et matelots prennent pied sur leur pont.
            for boat in &self.level.boats {
                crowd.settle(self.level.rigs[boat.rig].at, (32.0, 16.0));
            }
        }
        self.stage_agora(&name, play, crowd.as_deref_mut(), keep);
        if name.starts_with("hades") {
            self.stage_hades(&name, play, crowd.as_deref_mut(), keep);
        } else if name.starts_with("forest-") {
            self.stage_forest(&name, play, crowd.as_deref_mut(), keep);
        } else if name.starts_with("apollo") {
            self.stage_apollo(&name, play, crowd.as_deref_mut(), keep);
        } else if name.starts_with("sea-") {
            self.stage_sea(&name, play, crowd.as_deref_mut(), keep);
        } else if name.starts_with("athena") {
            self.stage_athena(&name, play, crowd.as_deref_mut(), keep);
        } else if name == "village-zeus" || name == "village-end" {
            self.stage_finale(&name, play, crowd.as_deref_mut(), keep);
        } else if name.starts_with("zeus") {
            self.stage_zeus(content, &name, play, crowd.as_deref_mut(), keep);
        } else if name.starts_with("ares") {
            self.stage_ares(&name, play, crowd.as_deref_mut(), keep);
        } else if name == "troie-duel" {
            self.stage_troie(play, crowd.as_deref_mut(), keep);
        }
        if let Some(crowd) = crowd.as_deref_mut() {
            let (story, saga) = (&self.story, &keep.saga);
            crowd.stir(play.body.position, |w| story.holds(saga, None, w));
        }
        self.plunge(&name, play, crowd.as_deref_mut());
        self.soak(play);
        self.ascend(play);
        if let Some((left, at)) = self.burst.take() {
            if left > 0.0 {
                self.burst = Some((left - STEP, at));
            } else {
                self.particles.trigger("divine-burst", at, None);
                self.story.add(&mut keep.saga, "HeraVisible");
            }
        }
        let known = |word: &str| self.story.holds(&keep.saga, None, word);
        let level = &mut self.level;
        match name.as_str() {
            // Chaque levier arrête une roue et ouvre son passage ; les anneaux les imitent.
            "acropolis-lemnos" => {
                for n in 1..=4 {
                    let still = known(&format!("switch{n}"));
                    let Some(wheel) = level.rig_mut(&n.to_string()) else { continue };
                    wheel.on = !still;
                    let angle = wheel.angle;
                    if let Some(ring) = level.rig_mut(&format!("ring{n}")) {
                        ring.mimic(angle);
                    }
                    level.hide(&format!("d{n}"), still);
                }
            }
            "ares" if known("DiomedesDead") => {
                let sealed = !known("Ares-Dead");
                level.rigs.iter_mut().filter(|r| r.motion == Motion::Lift && r.tag.as_deref() != Some("5")).for_each(|r| r.sealed = sealed);
            }
            _ => {}
        }
    }

    /// FallZone : au palais de Zeus et aux portes de l'Olympe on revient au dernier point sûr ; ailleurs, on meurt.
    fn plunge(&mut self, name: &str, play: &mut Play, crowd: Option<&mut Crowd>) {
        if self.level.falls.is_empty() {
            return;
        }
        if play.grounded() {
            self.haven = self.level.haven(play.body.position);
        }
        let level = &self.level;
        crowd.into_iter().for_each(|c| c.lose(|at| level.falling(at)));
        if !level.falling(play.body.position) || !play.fighter.alive() {
            return;
        }
        if name == "agora-gate" || name.starts_with("zeus") {
            if let Some(safe) = self.haven.or_else(|| level.haven(play.body.position)) {
                (play.body.position, play.body.velocity) = (safe, (0.0, 0.0));
            }
        } else {
            play.fighter.health = 0.0;
            play.fighter.die(false, play.facing_left());
        }
    }

    /// Village.cs, VillageAct2.cs, VillageAct3.cs et OlympusGates.cs.
    fn stage_village(&mut self, name: &str, play: &mut Play, keep: &mut Keep, input: Input) {
        let knows = |scene: &Scene, keep: &Keep, word: &str| scene.story.holds(&keep.saga, None, word);
        // Les leçons s'effacent une fois suivies.
        let lessons: &[(&str, bool)] = &match name {
            "village-act1" => vec![
                ("wall1", input.jump),
                ("wall4", knows(self, keep, "FirstRaiderKilled")),
                ("wall5", knows(self, keep, "objectives-shown")),
                ("wall6", input.down && input.jump),
                ("wall7", play.tumbling() && knows(self, keep, "tyrant-start")),
            ],
            "village-act1-boat" => vec![("wall1", play.tumbling()), ("PlayerRolled", play.tumbling() && knows(self, keep, "captain-attack"))],
            "village-act1-blacksmith" => vec![("wall1", input.shield)],
            "village-act1-market" => vec![("wall1", self.look.is_some())],
            "village-act1-hunter" => vec![("wall1", play.gear.missile.is_some()), ("wall2", knows(self, keep, "hunterdoor"))],
            _ => vec![],
        };
        for (word, _) in lessons.iter().filter(|l| l.1) {
            if !knows(self, keep, word) {
                self.story.add(&mut keep.saga, word);
            }
        }
        let here = play.body.position;
        let fire = match name {
            "village-act1" => knows(self, keep, "tyrantkilled") && (!knows(self, keep, "HeraVisible") || knows(self, keep, "EndFire")),
            "village-act3" => self.since < 3.0 && self.last.eq_ignore_ascii_case("agora-gate"),
            "agora-gate" => {
                let came = |from: &str| self.since < 3.0 && self.last.eq_ignore_ascii_case(from);
                let [zeus, third, second, act2, first] = ["ExitZeus", "Act3-start", "Act2-end", "Act2-start", "Act1-end"].map(|w| knows(self, keep, w));
                let at_fire = self.level.place("EndFire").is_some_and(|f| (f.0 - here.0).hypot(f.1 - here.1) < 4.0);
                if zeus {
                    if at_fire && !knows(self, keep, "EndVillage") {
                        self.story.add_world(&mut keep.saga, "EndVillage");
                        self.leave("village-zeus", "Start");
                    }
                    true
                } else if third {
                    if !knows(self, keep, "ToZeus") {
                        self.story.add_world(&mut keep.saga, "ToZeus");
                    }
                    came("village-act3")
                } else if second {
                    if at_fire {
                        self.leave("village-act3", "Start");
                    }
                    true
                } else if act2 {
                    came("village-act2")
                } else if first {
                    // CFunc : la foudre de Zeus jette le joueur au bas de l'Olympe.
                    if knows(self, keep, "ZeusAttack") && self.exit.is_none() {
                        self.shade = (self.shade + STEP / 1.5).min(1.0);
                        if self.shade >= 1.0 {
                            self.story.add(&mut keep.saga, "ZeusHitPlayer");
                            self.story.drop_level("ZeusAttack");
                            self.leave("village-act2", "start");
                        }
                    }
                    true
                } else {
                    came("village-act1")
                }
            }
            _ => false,
        };
        if matches!(name, "village-act1" | "village-act3" | "agora-gate") {
            self.level.light("EndFire", fire);
            if let Some(at) = self.level.place("EndFire").filter(|_| fire) {
                self.particles.trigger("fire-magic", at, Some(self.since));
            }
        }
        // Les dieux dont on parle paraissent sur le mur : le dernier mot dit l'emporte.
        let gods: &[(&str, &[&str])] = match name {
            "village-act1" => &[("BrushFadeDone", &[]), ("ApolloBrush", &["apollo"]), ("ArtemisBrush", &["artemis"]), ("DemeterBrush", &["demeter"]), ("ZeusFade", &[]), ("ZeusBrush", &["zeus"])],
            "village-act2" => &[("DoneBrushes", &[]), ("AthenaBrush", &["athena"]), ("AresBrush", &["ares"]), ("PoseidonBrush", &["poseidon"])],
            _ => &[],
        };
        if !gods.is_empty() {
            let now = gods.iter().find(|(word, _)| knows(self, keep, word));
            for tag in gods.iter().flat_map(|g| g.1) {
                self.level.paint(tag, now.is_some_and(|n| n.1.contains(tag)), now.is_none());
            }
        }
        match name {
            "village-act1" => {
                if knows(self, keep, "HeraVisible") && !knows(self, keep, "oracle-finished") {
                    // PlayerKneel : à genoux, puis debout, une seule fois.
                    if !knows(self, keep, "PlayerStopKneel") {
                        play.strike_pose("prone-front-kneel");
                    } else if !knows(self, keep, "kneeled") {
                        self.story.add(&mut keep.saga, "kneeled");
                        play.strike_pose("prone-front-recover-b");
                    }
                }
                if knows(self, keep, "PlayerRise") && self.rise.is_none() {
                    self.rise = Some(("Agora-gate".to_string(), "Start".to_string(), 5.0));
                    self.story.add_world(&mut keep.saga, "achi-Tutorial");
                    keep.bag.remove("Keys/village-boat-captainkey", 1);
                }
            }
            "village-act2" => {
                if !knows(self, keep, "HitGround") && play.grounded() {
                    self.story.add(&mut keep.saga, "HitGround");
                }
                if self.talking.is_none() && knows(self, keep, "Act2-start PlayerRise") && self.rise.is_none() {
                    self.rise = Some(("Agora-gate".to_string(), "Start".to_string(), 5.0));
                }
            }
            "village-act3" if knows(self, keep, "Act3-start") && !knows(self, keep, "village-act3-done") => {
                self.story.add(&mut keep.saga, "village-act3-done");
                self.leave("Agora-gate", "Start");
            }
            _ => {}
        }
    }

    /// Agora.cs, et les statues d'Acropolis.cs.
    fn stage_agora(&mut self, name: &str, play: &mut Play, crowd: Option<&mut Crowd>, keep: &mut Keep) {
        let knows = |scene: &Scene, keep: &Keep, word: &str| scene.story.holds(&keep.saga, None, word);
        // Les statues des dieux vaincus tombent en ruine.
        let statues: &[(&str, &str)] = match name {
            "agora" => &[("s-art", "Artemis-Dead"), ("s-dem", "DemetersSheaf"), ("s-apo", "ApolloLyre")],
            "acropolis" => &[("s-are", "Ares-Dead"), ("s-ath", "athena-end"), ("s-pos", "PoseidonDead")],
            _ => &[],
        };
        // Au retour d'une montée divine, la ruine se fait sous les yeux du joueur.
        if self.risen && self.since < 3.0 && !statues.is_empty() {
            play.strike_pose("prone-front-kneel");
            if (self.since * 20.0).floor() != ((self.since - STEP) * 20.0).floor() {
                let at = play.body.position;
                let (x, y) = (at.0 + self.dice.roll() * 16.0 - 8.0, at.1 + 6.0 - self.dice.roll() * 15.0);
                self.particles.trigger("background-statue-fall", (x, y), None);
            }
        } else if std::mem::take(&mut self.risen) {
            play.strike_pose("prone-front-recover-b");
            keep.risen = false;
        }
        for (tag, word) in statues {
            let fallen = knows(self, keep, word);
            self.level.paint(&format!("{tag}1"), !fallen, true);
            self.level.paint(&format!("{tag}2"), fallen, true);
        }
        match name {
            "agora-aphrodite" => {
                let broken = ["statue1", "statue2", "statue3"].iter().all(|s| self.level.lost(s));
                if broken && !knows(self, keep, "aphrodite-attack") {
                    self.story.add_world(&mut keep.saga, "aphrodite-attack");
                }
            }
            "agora-dionysus" => {
                for _ in 0..std::mem::take(&mut self.sips) {
                    play.fighter.enchant(Potion::Power, WINE);
                    self.tipsy = true;
                }
                if !knows(self, keep, "dionysus-start") {
                    self.tipsy = false;
                    return;
                }
                let left = self.level.items.iter().filter(|i| i.classfile.contains("DionysusWine")).count();
                let Some(crowd) = crowd else { return };
                // Les convives s'écroulent à mesure que les coupes se vident.
                match left {
                    0..2 => crowd.slay("1"),
                    2..5 => crowd.slay("2"),
                    5..7 => crowd.slay("3"),
                    _ => {}
                }
                if left < 11 {
                    crowd.slay("4");
                }
                let finished = knows(self, keep, "dionysus-finished");
                if left == 0 && !finished && !knows(self, keep, "dionysus-done") {
                    for guests in ["partygoer", "partygoer-fem", "partygoer-satyr"] {
                        crowd.slay(guests);
                    }
                    self.story.add(&mut keep.saga, "dionysus-done");
                }
                if finished {
                    play.fighter.sober();
                    self.tipsy = false;
                } else if self.tipsy && !play.fighter.under(Potion::Power) && play.fighter.alive() && left > 0 {
                    // Dégrisé avant la fin : il s'endort, et se réveille sur l'Agora.
                    play.strike_pose("prone-front-kneel");
                    self.frozen = true;
                    self.shade = (self.shade + STEP / 1.5).min(1.0);
                    if self.shade >= 1.0 && self.exit.is_none() {
                        self.leave("Agora", "");
                    }
                }
            }
            "agora-sewers" if self.level.place("boat").is_some() => {
                let sails = knows(self, keep, "MoveBoat") && !knows(self, keep, "RescuedPersephone");
                self.voyage += if sails { STEP } else { 0.0 };
                self.frozen = sails;
                // Au bout de trois secondes, il quitte la rive.
                let t = (self.voyage - 3.0).max(0.0);
                let ahead = if t < 0.25 { 6.0 * t * t } else { 0.375 + 3.0 * (t - 0.25) };
                if let Some(boat) = self.level.rig_mut("boat") {
                    boat.shift((ahead.min(82.0), 0.0));
                    let at = boat.at;
                    if let Some(crowd) = crowd.filter(|_| self.since < 1.0) {
                        crowd.settle(at, (30.0, 14.0));
                    }
                }
                if knows(self, keep, "SwitchToHades") && self.exit.is_none() {
                    self.shade = (self.shade + STEP).min(1.0);
                    if self.shade >= 1.0 {
                        self.leave("Hades", "start");
                    }
                }
            }
            _ => {}
        }
    }

    /// PosionedTime : une eau empoisonnée ronge, et tue au bout de sept secondes.
    fn soak(&mut self, play: &mut Play) {
        if std::mem::take(&mut play.splashed) {
            self.particles.trigger("impact-splash", play.body.position, None);
        }
        let Some((_, true)) = water::depth(&self.level.pools, play.body.position, play.size().1) else {
            self.poison = (self.since, self.poison.1);
            return;
        };
        if self.poison.1 <= self.since {
            self.poison.1 = self.since + 0.5;
            let (traits, left) = (play.target().0.clone(), play.facing_left());
            play.fighter.sear(5.0, &traits, self.since - self.poison.0 > 7.0, left);
        }
    }

    /// Switchmap.
    fn leave(&mut self, map: &str, tag: &str) {
        self.exit = Some((map.to_string(), tag.to_string()));
    }

    /// DivineRise : le joueur monte, l'écran s'assombrit, et il arrive ailleurs.
    fn ascend(&mut self, play: &mut Play) {
        let Some((map, tag, wait)) = self.rise.clone().filter(|_| self.exit.is_none() && play.fighter.alive()) else {
            if self.exit.is_none() && play.rising.is_none() && !self.frozen {
                self.shade = (self.shade - STEP / 0.5).max(0.0);
            }
            return;
        };
        let time = *play.rising.get_or_insert(0.0);
        self.panel = None;
        self.particles.trigger("divine-glow", play.body.position, Some(time));
        self.shade = ((time - wait + 1.0) / 1.0).clamp(0.0, 1.0);
        if time > wait {
            self.sent = true;
            self.leave(&map, &tag);
        }
    }

    /// Un personnage prend la parole. Sans le dossier Dialog, seuls les effets ont lieu, aussitôt.
    fn hear(&mut self, saga: &mut Saga, who: i32, name: &str, talk: &Talk) {
        self.story.open_talk(saga, talk, who);
        let Some(text) = self.dialogs.as_ref().and_then(|d| dialogue::load(d, &talk.file)) else {
            self.announce(phrase("{} speaks to you (text missing)", &[name]));
            return self.story.close_talk(saga, talk, who);
        };
        let chat = Chat::new(text, talk.start.as_deref(), talk.random.then(|| seed() as usize >> 8));
        self.talking = Some(Talking { who, talk: talk.clone(), chat, speaker: who, trading: false, pause: talk.pause, throat: 0 });
    }

    /// Un pas de dialogue (AIDialog.DialogueUpdate).
    fn converse(&mut self, play: &Play, mut crowd: Option<&mut Crowd>, keep: &mut Keep) {
        let Some(mut now) = self.talking.take() else {
            self.gaze.1 = (self.gaze.1 - 1.5 * STEP).max(0.0);
            crowd.iter_mut().for_each(|c| c.truce = false);
            return;
        };
        let Some(crowd) = crowd.as_deref_mut() else { return };
        // Mort ou parti, il se tait, et la suite n'aura pas lieu.
        if crowd.face(now.who).is_none() || !play.fighter.alive() {
            crowd.gesture(now.speaker, None, None);
            return;
        }
        now.chat.voiced = self.voiced;
        now.chat.step(STEP);
        for word in now.chat.words.drain(..) {
            self.story.add(&mut keep.saga, &word);
            if word == "GuardsPaid" && crowd.pardon() {
                keep.purse.coins = (keep.purse.coins - FINE).max(0);
            }
        }
        if now.trading && self.panel.is_none() {
            now.trading = false;
            now.chat.resume();
        }
        // CharacterID : 0 pour lui, 2 et plus pour ses compagnons.
        let tag = now.chat.line().filter(|l| l.who > 1).and_then(|l| now.talk.others.get(l.who - 2));
        let speaker = tag.and_then(|t| crowd.called(t)).filter(|id| crowd.face(*id).is_some()).unwrap_or(now.who);
        if speaker != now.speaker {
            crowd.gesture(now.speaker, None, None);
            now.speaker = speaker;
        }
        if std::mem::take(&mut now.chat.fresh) {
            noise::push(Noise::Hush(now.throat));
            now.throat = crowd.throat(speaker).unwrap_or(0);
            if let (Some(line), Some((_, at, _))) = (now.chat.line(), crowd.face(speaker)) {
                noise::push(Noise::Cue { bank: Bank::Voices, names: line.sounds.clone(), at: Some(at), throat: Some(Throat { id: now.throat, polite: false }) });
                self.voiced = false;
            }
        }
        let gesture = now.chat.gesture(|name| crowd.length(speaker, name)).map(str::to_string);
        crowd.gesture(speaker, gesture.as_deref(), Some(play.body.position).filter(|_| !now.talk.aloof));
        crowd.truce = now.talk.scene && !now.talk.others_move;
        if now.talk.scene {
            if let Some((_, at, _)) = crowd.face(now.speaker) {
                let hero = play.body.position;
                let at = if now.talk.close_up { at } else { ((at.0 + hero.0) / 2.0, (at.1 + hero.1) / 2.0) };
                let (x, y) = (at.0 * level::UNIT, (at.1 - 1.5) * level::UNIT);
                let (gx, gy) = if self.gaze.1 > 0.0 { self.gaze.0 } else { (x, y) };
                self.gaze = ((gx + (x - gx) * 0.08, gy + (y - gy) * 0.08), (self.gaze.1 + 1.5 * STEP).min(1.0));
            }
        } else {
            self.gaze.1 = (self.gaze.1 - 1.5 * STEP).max(0.0);
        }
        if now.chat.state == State::Over {
            now.pause -= STEP;
            if now.pause <= 0.0 {
                crowd.gesture(now.speaker, None, None);
                crowd.truce = false;
                return self.story.close_talk(&mut keep.saga, &now.talk, now.who);
            }
        }
        self.talking = Some(now);
    }

    /// Centre de la caméra, qui suit le joueur ou le dialogue.
    fn center(&self, (x, y): (f32, f32)) -> (f32, f32) {
        let (sx, sy) = self.tremor();
        let (x, y) = (x + sx + self.lead.0, y + sy + self.lead.1);
        let ((gx, gy), u) = self.gaze;
        let u = u * u * (3.0 - 2.0 * u);
        (x + (gx - x) * u, y + (gy - y) * u)
    }

    /// Applique les effets en attente, puis ce qu'ils changent aux conditions de chacun.
    fn fulfil(&mut self, mut crowd: Option<&mut Crowd>, keep: &mut Keep) {
        for deed in self.story.deeds() {
            let level = &mut self.level;
            match deed {
                Deed::Rouse(tag) => level.rouse(&tag),
                Deed::Quell(tag) => level.quell(&tag),
                Deed::Seal(name) => level.seal(&name),
                Deed::Unseal(name) => level.unseal(&name),
                Deed::Light(name, on) => level.light(&name, on),
                Deed::Remove(name) => {
                    level.erase(&name);
                    crowd.iter_mut().for_each(|c| c.remove(&name));
                }
                Deed::Kill(name) => crowd.iter_mut().for_each(|c| c.kill(&name)),
                Deed::Pose(who, name) => self.burst = crowd.as_deref_mut().and_then(|c| c.strike_pose(who, &name)).or(self.burst),
                Deed::Alone(who) => crowd.iter_mut().for_each(|c| c.alone(who)),
                Deed::Forfeit(word) => {
                    let given: Vec<(String, usize)> = keep.bag.stacks.iter().filter(|s| s.ware.forfeit.as_ref() == Some(&word)).map(|s| (s.ware.classfile.clone(), s.count())).collect();
                    for (classfile, n) in given {
                        keep.bag.remove(&classfile, n);
                    }
                }
                Deed::Yield(classfile) => keep.bag.remove(classfile, 1),
                Deed::Say(text) => self.announce(text),
                Deed::Teach(advice, verb) => {
                    let key = self.taught[usize::from(verb != Verb::Craft)].clone();
                    self.announce(phrase(advice, &[&key]));
                }
                Deed::Ring(name) => noise::flat(&name),
                Deed::Tune(tune) => self.tune = tune,
                Deed::Intense(on) => self.intense = on,
                Deed::Victory(time) => self.triumph = self.since + time,
                Deed::Battle(time) => self.battle = self.since + time,
                Deed::Save => self.autosave = true,
            }
        }
        if std::mem::replace(&mut self.heeded, self.story.turn) != self.story.turn {
            let (story, saga) = (&self.story, &keep.saga);
            self.level.veil(|c| story.holds(saga, None, c));
            if let Some(crowd) = crowd {
                crowd.heed(|who, c| story.holds(saga, Some(who), c), |name| self.level.place(name));
            }
        }
    }

    /// Avant de quitter le niveau : rien ne doit rester en suspens.
    fn conclude(&mut self, crowd: Option<&mut Crowd>, keep: &mut Keep) {
        keep.risen = self.sent;
        // On ne change pas de niveau avec un rocher sur les bras.
        if let Some(carried) = keep.bag.carried().map(|w| w.classfile.clone()) {
            keep.bag.remove(&carried, 1);
        }
        if let Some(now) = self.talking.take() {
            self.story.close_talk(&mut keep.saga, &now.talk, now.who);
        }
        self.story.wait(&mut keep.saga, f32::INFINITY);
        self.fulfil(crowd, keep);
    }

    /// La partie telle qu'elle est.
    fn save(&self, play: &Play, crowd: Option<&Crowd>, keep: &Keep) -> Save {
        let mut keep = keep.clone();
        keep.levels.extend([self.remember(crowd, true)]);
        Save { level: self.name.clone(), position: play.body.position, facing_left: play.facing_left(), crouched: play.body.crouched, keep }
    }

    /// Le joueur écoute-t-il quelqu'un ?
    fn listening(&self) -> bool {
        self.tide.chart.is_some() || self.talking.as_ref().is_some_and(Talking::holds)
    }

    /// ApotheonGame.SaveGame : pourquoi on ne peut pas enregistrer maintenant.
    fn refuses(&self, play: &Play, crowd: Option<&Crowd>) -> Option<&'static str> {
        if crowd.is_some_and(|c| !c.calm(play.body.position) || c.watched()) {
            return Some("Cannot save when in combat");
        }
        if self.talking.is_some() {
            return Some("Cannot save during a dialog");
        }
        (self.no_saving || self.hunt.busy() || play.transformed()).then_some("Cannot save here")
    }

    /// Reprend une partie, avec le joueur où il était.
    fn resume(content: &Path, save: &Save, seed: u64) -> Result<Self, Box<dyn Error>> {
        let mut scene = Scene::load(content, &save.level, None, &save.keep, seed)?;
        scene.put_player(Some(save.position));
        if let Some(hero) = &mut scene.hero {
            hero.spawn.facing_left = save.facing_left;
        }
        Ok(scene)
    }

    /// Place le joueur ailleurs qu'à son départ (--at).
    fn put_player(&mut self, at: Option<(f32, f32)>) {
        if let (Some(hero), Some((x, y))) = (&mut self.hero, at) {
            (hero.spawn.position, hero.placed) = ((x * level::UNIT, y * level::UNIT), true);
        }
    }

    /// Met à jour l'équipement d'après l'inventaire ; vrai si de nouvelles textures sont chargées.
    fn equip(&mut self, content: &Path, bag: &Inventory) -> bool {
        let before = self.level.textures.len();
        let mut wear = |classfile: &str| {
            if classfile.is_empty() {
                return Equipment::default();
            }
            if let Some(known) = self.outfits.get(classfile) {
                return known.clone();
            }
            let mut one = Equipment::default();
            if let Err(e) = one.equip(content, classfile, &mut self.level.textures) {
                eprintln!("{e}");
            }
            self.outfits.insert(classfile.to_string(), one.clone());
            one
        };
        let shield = wear(&bag.shield().ware.classfile);
        self.gear = wear(&bag.weapon().ware.classfile);
        if let Some(lesson) = self.gear.arms.skill.and_then(|s| bag.lesson(s)) {
            self.gear.arms.train(lesson);
            if let Some((ammo, _)) = &mut self.gear.missile {
                ammo.train(lesson);
            }
        }
        // Un arc occupe les deux mains.
        if self.gear.shield.is_none() {
            (self.gear.shield, self.gear.shield_side, self.gear.guard, self.gear.lamp) = (shield.shield, shield.shield_side, shield.guard, shield.lamp);
        }
        if let Some(guard) = &mut self.gear.guard {
            guard.strength = bag.shield().strengths[0];
        }
        self.gear.skin = bag.worn().filter_map(|w| self.skins.get(w)).flatten().map(|(k, v)| (k.clone(), v.clone())).collect();
        self.level.textures.len() > before
    }

    /// Interface de combat : fixe, puis ce qui suit les personnages.
    fn interface(&self, play: &Play, crowd: Option<&Crowd>, keep: &Keep, fades: Fades, camera: &Camera, screen: (f32, f32)) -> Vec<Quad> {
        let Some(hud) = &self.hud else { return vec![] };
        let mut shields = crowd.map_or_else(Vec::new, Crowd::shields);
        shields.extend(play.gear.guard.filter(|_| play.fighter.shield_up).map(|g| (play.position(), play.facing_left(), g)));
        let bars = crowd.map_or_else(Vec::new, Crowd::bars);
        let mut quads = hud.world(&bars, &shields, &self.colors, camera, screen);
        quads.extend(hud.trajectory(&play.trajectory(&self.level.solids), camera, screen));
        if !self.finale.epilogue() {
            quads.extend(hud.draw(&play.fighter, &keep.bag, &keep.purse, &self.tags, fades, screen));
        }
        if let Some(crowd) = crowd {
            quads.extend(hud.champions(&crowd.champions(), screen));
        }
        if let Some(panel) = self.panel.as_ref().filter(|p| p.desk == Desk::Stele) {
            if let (Some(stele), Some(font)) = (self.level.steles.get(panel.owner), &self.font) {
                quads.extend(steles::draw(stele, font, self.level.white, self.level.color, screen));
            }
        } else if let Some(panel) = &self.panel {
            let shop = self.shops.get(panel.owner).map_or("", |s| &s.name);
            let (title, help) = match panel.desk {
                Desk::Buy => (shop, "Up, Down: choose   Enter: buy   Tab: sell   Esc: close"),
                Desk::Sell => (shop, "Up, Down: choose   Enter: sell   Tab: buy   Esc: close"),
                Desk::Craft => ("Crafting", "Up, Down: choose   Enter: craft   Esc: close"),
                Desk::Wear => ("Armor", "Up, Down: choose   Enter: show this piece   Esc: close"),
                Desk::Gift => (shop, "Up, Down: choose   Enter: accept   Esc: close"),
                Desk::Stele => ("", ""),
                Desk::Journal => ("Journal", "Up, Down: choose   Esc: close"),
                Desk::Chest => ("Chest", "Up, Down: choose   Enter: take   Esc: close"),
            };
            if panel.desk == Desk::Journal {
                quads.extend(hud.objectives(&self.story.objectives(&keep.saga), screen));
            }
            let help = if self.pad { help.replace("Up, Down", "Cross").replace("Enter", "A").replace("Esc", "B").replace("Tab", "LB") } else { help.to_string() };
            quads.extend(hud.panel(panel, tr(title), tr(&help), &self.catalog, &keep.bag, &keep.purse, screen));
        }
        if let Some(now) = self.talking.as_ref().filter(|t| t.chat.state == State::Choosing) {
            quads.extend(hud.choices(&now.chat.choices, now.chat.chosen, screen));
        }
        if let Some(chart) = &self.tide.chart {
            quads.extend(self.sea_map(&keep.saga, screen));
            quads.extend(hud.choices(&chart.choices, chart.chosen, screen));
        }
        if self.note.1 > 0.0 && self.panel.as_ref().is_none_or(|p| !matches!(p.desk, Desk::Journal | Desk::Stele)) {
            quads.extend(hud.note(&self.note.0, self.note.1.min(1.0), screen));
        }
        quads
    }

    fn show(&self, gpu: &mut Gpu) {
        let [r, g, b, _] = self.level.color.map(f64::from);
        gpu.background = wgpu::Color { r, g, b, a: 1.0 };
        gpu.set_level_color(self.level.color);
    }
}

/// Caméra de départ : tout le niveau, ou un gros plan sur le joueur.
fn start(level: &Level, hero: Option<&Hero>, screen: (f32, f32), at_player: bool) -> Camera {
    match hero.filter(|h| at_player && h.placed) {
        // Camera2D : zoom 1 sur un écran de 1080 lignes.
        Some(hero) => Camera { center: hero.spawn.position, zoom: screen.1 / 1080.0 },
        None => level.fit(screen),
    }
}

/// Ce que fait la touche d'action.
enum Action {
    None,
    Travel { to: String, door: String },
    /// Cet objet a été ramassé.
    Taken(String, Tab),
    /// Pièces ou nourriture.
    Gained(Gain),
}

/// ResetLevelOnReenterUnlessTriggered : le niveau repart de zéro tant que ce déclencheur n'y a pas eu lieu.
fn forgets(xml: &str, name: &str, memory: &Memory) -> bool {
    const TAG: &str = "<ResetLevelOnReenterUnlessTriggered>";
    map_has(xml, name, TAG) && !memory.staying && !memory.triggers.iter().any(|t| map_has(xml, name, &format!("{TAG}{t}<")))
}

/// Vrai si la <Map> de ce niveau, dans Singleplayer.xml, contient `what`.
fn map_has(xml: &str, name: &str, what: &str) -> bool {
    let xml = without_comments(xml);
    let found = xml.split("<Map>").skip(1).filter_map(|b| b.split_once("</Map>")).any(|(b, _)| {
        b.contains(what) && b.split_once("<FileName>").and_then(|(_, r)| r.split_once('<')).is_some_and(|(f, _)| f.trim().eq_ignore_ascii_case(name))
    });
    found
}

fn colors_of(colors: &HashMap<&'static str, [f32; 3]>, name: &str) -> [f32; 3] {
    colors.get(name).copied().unwrap_or([1.0; 3])
}

/// Couples (fichier, nom affiché) des <Map> de Singleplayer.xml.
fn map_names(xml: &str) -> Vec<(String, String)> {
    let field = |block: &str, tag: &str| Some(block.split_once(&format!("<{tag}>"))?.1.split_once('<')?.0.trim().to_string());
    xml.split("<Map>").skip(1).filter_map(|b| Some((field(b, "FileName")?, field(b, "Name")?))).collect()
}

/// Info-bulle de ce qui est fermé à clé ou scellé ; None si c'est ouvert.
fn barred(lock: &Lock, bag: &Inventory) -> Option<String> {
    let text = match (lock.sealed, lock.locked) {
        (true, _) => match &lock.key {
            Some(key) if bag.key(key).is_some() => tr("E  Unlock").to_string(),
            Some(key) => phrase("{} required", &[key]),
            None => tr("Sealed").to_string(),
        },
        (_, true) => tr(if bag.count(LOCKPICK) > 0 { "E  Pick Lock" } else { "Locked" }).to_string(),
        _ => return None,
    };
    Some(text)
}

/// Ce que ferait la touche d'action ici : texte de l'info-bulle et point désigné (pixels).
fn hint(scene: &Scene, crowd: Option<&Crowd>, play: &Play, size: (f32, f32), keep: &Keep) -> Option<(String, (f32, f32))> {
    let (level, bag, position) = (&scene.level, &keep.bag, play.position());
    if scene.listening() || scene.frozen {
        return None;
    }
    if play.titanic() {
        return scene.kneads(play, keep).map(|at| (tr("E  Use").to_string(), (at.0 * level::UNIT, (at.1 - 4.0) * level::UNIT)));
    }
    if let Some((i, at)) = level.door_at(position, size) {
        return Some((barred(&level.doors[i].lock, bag).unwrap_or_else(|| tr("E  Open").to_string()), at));
    }
    let wanted = |classfile: &str| scene.wares.get(classfile).is_some_and(|gain| gain.accepted(bag));
    let item = level.items.iter().find(|i| doors::overlaps(position, size, i.position, i.size) && wanted(&i.classfile));
    if let Some(item) = item {
        let above = (item.position.0, item.position.1 - item.size.1 / 2.0 * level::UNIT);
        return Some((phrase("E  Take {}", &[&item.name]), above));
    }
    if let Some((name, above)) = scene.shots.within(units(position), size, |w| bag.accepts(w)) {
        return Some((phrase("E  Take {}", &[&name]), above));
    }
    if let Some((name, above)) = scene.loot.within(units(position), size, bag) {
        return Some((phrase("E  Take {}", &[&name]), above));
    }
    if let Some(i) = level.chest_at(position, size) {
        let chest = &level.chests[i];
        return Some((barred(&chest.lock, bag).unwrap_or_else(|| tr("E  Open").to_string()), (chest.position.0, chest.position.1 - chest.size.1 / 2.0 * level::UNIT)));
    }
    if let Some(i) = level.lever_at(position, size) {
        let lever = &level.switches[i];
        let text = if lever.pulled { "E  Switch Off" } else { "E  Switch On" };
        return Some((tr(text).to_string(), (lever.position.0, lever.position.1 - lever.size.1 / 2.0 * level::UNIT)));
    }
    if let Some(c) = level.compass.filter(|c| !scene.frozen && doors::overlaps(position, size, c.position, c.size)) {
        return Some((tr("E  Use Compass").to_string(), (c.position.0, c.position.1 - c.size.1 / 2.0 * level::UNIT)));
    }
    if let Some(s) = level.steles.iter().find(|s| doors::overlaps(position, size, s.position, s.size)) {
        return Some((tr("E  Read").to_string(), (s.position.0, s.position.1 - s.size.1 / 2.0 * level::UNIT)));
    }
    let holds = |who, c: &str| scene.story.holds(&keep.saga, Some(who), c);
    if let Some((i, above)) = crowd.filter(|_| scene.talking.is_none()).and_then(|c| c.talker(units(position), holds)) {
        let text = if crowd.is_some_and(|c| c.sells(i)) { "E  Trade" } else { "E  Talk" };
        return Some((tr(text).to_string(), above));
    }
    if let Some((_, above)) = crowd.and_then(|c| c.mountable(units(position), &level.solids)) {
        return Some((tr("E  Ride").to_string(), above));
    }
    if let Some((_, above)) = crowd.and_then(|c| c.merchant(units(position))) {
        return Some((tr("E  Trade").to_string(), above));
    }
    if let Some((_, way)) = level.lift_at(position, size) {
        return Some((tr(way.map_or("Sealed", |(_, down)| if down { "E  Down" } else { "E  Up" })).to_string(), (position.0, position.1 - size.1 / 2.0 * level::UNIT)));
    }
    let portal = level.portals.iter().find(|p| doors::overlaps(position, size, p.position, p.size))?;
    // Textes du jeu (ApotheonGame).
    let text = barred(&portal.lock, bag).unwrap_or_else(|| match &portal.leads {
        Leads::Level(to) => {
            let name = scene.maps.iter().find(|(file, _)| file.eq_ignore_ascii_case(to)).map_or(to.as_str(), |m| &m.1);
            phrase("E  Enter {}", &[name])
        }
        Leads::Here => tr("E  Use Censer").to_string(),
    });
    Some((text, (portal.position.0, portal.position.1 - portal.size.1 / 2.0 * level::UNIT)))
}

/// Vignettage du jeu, étiré sur tout l'écran.
fn vignette(image: usize) -> (usize, [Vertex; 6]) {
    let corner = |x: f32, y: f32| Vertex { position: [x * 2.0 - 1.0, 1.0 - y * 2.0], uv: [x, y], color: [1.0; 4], mode: Mode::Plain as u32 };
    let q = [corner(0.0, 0.0), corner(1.0, 0.0), corner(0.0, 1.0), corner(1.0, 1.0)];
    (image, [q[0], q[1], q[2], q[2], q[1], q[3]])
}

/// Ce qui passe après l'éclairage : FULLBRIGHT puis vignettage.
fn over(scene: &Scene, camera: &Camera, screen: (f32, f32)) -> Vec<(usize, [Vertex; 6])> {
    let mut quads = scene.level.fullbright(camera, screen);
    quads.extend(scene.overlay.map(vignette));
    if scene.shade > 0.0 {
        let (image, mut veil) = vignette(scene.level.white);
        veil.iter_mut().for_each(|v| v.color = [0.0, 0.0, 0.0, scene.shade]);
        quads.push((image, veil));
    }
    quads
}

/// Ajoute les répliques du dialogue en cours au-dessus de celui qui parle.
fn add_speech(quads: &mut Vec<(usize, [Vertex; 6])>, scene: &Scene, crowd: Option<&Crowd>, camera: &Camera, screen: (f32, f32)) {
    if let (Some((font, image)), Some(voice)) = (&scene.font, &scene.storm.voice) {
        let scale = (screen.1 / 1080.0).max(1.0);
        let lines: Vec<String> = voice.spoken().into_iter().flat_map(|l| hud::wrap(l, (screen.0 / scale - 40.0).min(900.0), font)).collect();
        quads.extend(font::speech(font, &lines, (screen.0 / 2.0, screen.1 - 150.0 * scale), screen, scale, *image, scene.level.white));
    }
    if let (Some((font, image)), Some(crowd)) = (&scene.font, crowd) {
        let scale = (screen.1 / 1080.0).max(1.0);
        for (at, top, text, alpha) in crowd.subtitles() {
            let anchor = ((at.0 * level::UNIT - camera.center.0) * camera.zoom + screen.0 / 2.0, (top * level::UNIT - camera.center.1) * camera.zoom + screen.1 / 2.0);
            let lines = hud::wrap(tr(text), 500.0, font);
            let mut block = font::speech(font, &lines, anchor, screen, scale, *image, scene.level.white);
            block.iter_mut().flat_map(|(_, v)| v).for_each(|v| v.color = v.color.map(|c| c * alpha));
            quads.extend(block);
        }
    }
    let (Some((font, image)), Some(now)) = (&scene.font, &scene.talking) else { return };
    let Some((_, at, top)) = crowd.and_then(|c| c.face(now.speaker)) else { return };
    let at = (at.0 * level::UNIT, top * level::UNIT);
    let anchor = ((at.0 - camera.center.0) * camera.zoom + screen.0 / 2.0, (at.1 - camera.center.1) * camera.zoom + screen.1 / 2.0);
    let scale = (screen.1 / 1080.0).max(1.0);
    let lines: Vec<String> = now.chat.spoken().into_iter().flat_map(|l| hud::wrap(l, (screen.0 / scale - 40.0).min(900.0), font)).collect();
    quads.extend(font::speech(font, &lines, anchor, screen, scale, *image, scene.level.white));
}

/// Ajoute l'info-bulle aux triangles de la scène.
fn add_bubble(quads: &mut Vec<(usize, [Vertex; 6])>, scene: &Scene, hint: Option<(String, (f32, f32))>, head: f32, camera: &Camera, screen: (f32, f32)) {
    let (Some((font, image)), Some((text, at))) = (&scene.font, hint) else { return };
    // Jamais devant le joueur : au plus bas, juste au-dessus de sa tête.
    let at = (at.0, at.1.min(head));
    let anchor = ((at.0 - camera.center.0) * camera.zoom + screen.0 / 2.0, (at.1 - camera.center.1) * camera.zoom + screen.1 / 2.0);
    let scale = (screen.1 / 1080.0).max(1.0);
    quads.extend(font::bubble(font, &text, anchor, screen, scale, *image, scene.level.white));
}

fn units((x, y): (f32, f32)) -> (f32, f32) {
    (x / level::UNIT, y / level::UNIT)
}

/// Ramasse l'objet ou le trait que touche le joueur, s'il a la place.
fn pick_up(scene: &mut Scene, position: (f32, f32), size: (f32, f32), bag: &mut Inventory) -> Option<Action> {
    let wares = &scene.wares;
    let item = scene.level.take_item(position, size, |i| wares.get(&i.classfile).is_some_and(|gain| gain.accepted(bag)));
    let Some(item) = item else {
        let Some((ware, strength)) = scene.shots.take(units(position), size, |w| bag.accepts(w)) else {
            let (name, gain, strength) = scene.loot.take(units(position), size, bag)?;
            // Une arme laissée là garde son usure.
            if let (Gain::Ware(ware, 1), Some(strength)) = (&gain, strength) {
                chime(ware, units(position));
                bag.take_back(ware.clone(), strength);
                return Some(Action::Taken(name, ware.tab));
            }
            if let Gain::Ware(ware, _) = &gain {
                chime(ware, units(position));
                scene.picked.push((None, ware.classfile.clone()));
            }
            return Some(taken(name, gain, bag));
        };
        chime(&ware, units(position));
        let (name, tab) = (ware.name.clone(), ware.tab);
        bag.take_back(ware, strength);
        return Some(Action::Taken(name, tab));
    };
    scene.picked.push((Some(item.id), xnb2png::inventory::path(&item.classfile)));
    let gain = wares.get(&item.classfile)?.clone();
    if let Gain::Ware(ware, _) = &gain {
        chime(ware, units(position));
    }
    Some(taken(item.name, gain, bag))
}

fn taken(name: String, gain: Gain, bag: &mut Inventory) -> Action {
    match gain {
        Gain::Ware(ware, count) => {
            let tab = ware.tab;
            bag.add(ware, count);
            Action::Taken(name, tab)
        }
        other => Action::Gained(other),
    }
}

/// Ce qu'on entend en prenant cet objet.
fn chime(ware: &Ware, at: Vec2) {
    if ware.chime.starts_with("UI_") { noise::flat(&ware.chime) } else { noise::cue(ware.chime.as_str(), at) }
}

/// Encaisse des pièces ou avale un repas.
fn receive(play: &mut Play, keep: &mut Keep, fades: &mut Fades, gain: Gain) {
    match gain {
        Gain::Coins(n) => {
            keep.purse.coins += n;
            fades.coins = 5.0;
            noise::cue(if n > 5 { "Pickup_BigMoney" } else { "Pickup_Money" }, play.body.position);
        }
        Gain::Meal(heal) => {
            play.fighter.health = (play.fighter.health + heal).min(play.fighter.max_health.max(play.fighter.health));
            noise::cue("Pickup_health", play.body.position);
        }
        Gain::Mend(n) => {
            play.fighter.armor += n;
            noise::cue("Pickup_ArmorCloth", play.body.position);
        }
        Gain::Ware(ware, count) => {
            chime(&ware, play.body.position);
            keep.bag.add(ware, count);
        }
    }
}

/// Se sert de la fiole en main (CFunc.UseItem) ; vrai si elle est vidée.
fn use_item(scene: &mut Scene, play: &mut Play, bag: &mut Inventory) -> bool {
    let ware = bag.weapon().ware.clone();
    let used = if let Some((potion, seconds)) = ware.potion {
        let sipped = play.fighter.handle("torso-item-drink");
        if sipped {
            play.fighter.enchant(potion, seconds);
        }
        sipped
    } else if ware.heal > 0.0 {
        play.fighter.drink(ware.heal)
    } else if ware.mend > 0.0 {
        mend(play, ware.mend)
    } else {
        scene.say(&phrase("{}: effect not ported yet", &[&ware.name]));
        false
    };
    if used {
        if let Some(sip) = &ware.sip {
            noise::cue(sip.as_str(), play.body.position);
        }
        bag.remove(&ware.classfile, 1);
    }
    used
}

/// Répare l'armure, si elle en a besoin et que les mains sont libres.
fn mend(play: &mut Play, points: f32) -> bool {
    let used = play.fighter.armor < play.fighter.max_armor && play.fighter.handle("torso-item-repair");
    if used {
        play.fighter.armor += points;
    }
    used
}

/// Ce que l'on fait dans une liste ouverte.
#[derive(Clone, Copy, PartialEq)]
enum Press {
    Step(i32),
    /// Ligne désignée à la souris.
    Point(usize),
    Confirm,
    /// Achat ou vente.
    Swap,
    Close,
}

/// Ouvre la boutique du marchand de rang `who`, pour acheter ou pour vendre.
fn open_shop(content: &Path, scene: &mut Scene, keep: &Keep, who: usize, desk: Desk) {
    let Some(Shop { sells, teaches, .. }) = scene.shops.get(who) else { return };
    if let Some((line, _)) = teaches {
        scene.catalog.learn_line(content, *line);
    }
    for offer in sells {
        scene.catalog.learn(content, &offer.classfile);
    }
    for stack in &keep.bag.stacks {
        scene.catalog.learn(content, &stack.ware.classfile);
    }
    let mut offers = scene.stocks.get(&who).unwrap_or(sells).clone();
    if let Some((line, most)) = teaches {
        offers = scene.catalog.next(*line, &keep.bag, *most);
    }
    let panel = match desk {
        Desk::Sell => Panel::sell(&keep.bag, &scene.catalog, who),
        _ => Panel::new(Desk::Buy, trade::stock(&offers, &scene.catalog, &keep.purse), who),
    };
    if panel.offers.is_empty() && desk != Desk::Sell {
        scene.say("Nothing to buy");
    } else {
        scene.panel = Some(panel);
    }
}

/// Montre ce qu'offre le personnage de rang `who` ; faux s'il n'a plus rien.
fn open_gifts(content: &Path, scene: &mut Scene, who: usize) -> bool {
    let Some(shop) = scene.shops.get(who) else { return false };
    let offers = scene.stocks.get(&who).unwrap_or(&shop.gifts).clone();
    // Amount : combien il en donne ; un seul à défaut.
    let offers: Vec<Offer> = offers.into_iter().map(|o| Offer { amount: o.amount.or(Some(1)), ..o }).filter(|o| scene.catalog.learn(content, &o.classfile)).collect();
    let any = !offers.is_empty();
    scene.panel = any.then(|| Panel::new(Desk::Gift, offers, who));
    any
}

/// Le dialogue arrive à la boutique, ou aux cadeaux.
fn barter(content: &Path, scene: &mut Scene, crowd: Option<&Crowd>, keep: &Keep) {
    let Some(now) = scene.talking.as_mut().filter(|t| !t.trading && matches!(t.chat.state, State::Trading | State::Selling)) else { return };
    now.trading = true;
    let desk = if now.chat.state == State::Selling { Desk::Sell } else { Desk::Buy };
    let Some((who, ..)) = crowd.and_then(|c| c.face(now.who)) else { return };
    if scene.shops.get(who).is_some_and(|s| !s.gifts.is_empty()) {
        open_gifts(content, scene, who);
    } else {
        open_shop(content, scene, keep, who, desk);
    }
}

fn open_craft(content: &Path, scene: &mut Scene, keep: &Keep) {
    for recipe in &keep.purse.recipes {
        scene.catalog.learn(content, recipe);
    }
    scene.panel = Some(Panel::craft(&keep.purse));
}

/// Carnet : billets ramassés et objectifs en cours.
fn open_journal(content: &Path, scene: &mut Scene, keep: &mut Keep) {
    // MapScreen : le carnet tient lieu de carte, où se lisent les objectifs.
    if !scene.story.holds(&keep.saga, None, "objectives-shown") {
        scene.story.add_world(&mut keep.saga, "objectives-shown");
    }
    let panel = Panel::journal(&keep.bag);
    for offer in &panel.offers {
        scene.catalog.learn(content, &offer.classfile);
    }
    if panel.offers.is_empty() && scene.story.objectives(&keep.saga).is_empty() {
        return scene.say("The journal is empty: no note, no objective");
    }
    scene.panel = Some(panel);
}

fn open_wardrobe(content: &Path, scene: &mut Scene, keep: &Keep) {
    let panel = Panel::wardrobe(&keep.bag);
    if panel.offers.is_empty() {
        return scene.say("No armour to wear");
    }
    for offer in &panel.offers {
        scene.catalog.learn(content, &offer.classfile);
    }
    scene.panel = Some(panel);
}

/// LockboxInteract : crochète s'il le faut, puis montre ce que contient le coffre.
fn open_chest(content: &Path, scene: &mut Scene, keep: &mut Keep, i: usize) {
    let (id, lock) = (scene.level.chests[i].id(), scene.level.chests[i].lock.clone());
    if !lock.open() && !undo(scene, keep, id, &lock, units(scene.level.chests[i].position)) {
        return;
    }
    let names = scene.level.chests[i].contents.clone().unwrap_or_else(|| {
        scene.catalog.learn_line(content, Line::Armor);
        scene.loot.lockbox(&scene.catalog.next(Line::Armor, &keep.bag, u32::MAX))
    });
    let mut offers: Vec<Offer> = Vec::new();
    for name in names {
        if !scene.catalog.learn(content, &name) {
            continue;
        }
        let classfile = xnb2png::inventory::path(&name);
        match offers.iter_mut().find(|o| o.classfile == classfile) {
            Some(known) => known.amount = known.amount.map(|n| n + 1),
            None => offers.push(Offer { classfile, amount: Some(1), recipe: false }),
        }
    }
    scene.whisper(&mut keep.saga, id);
    if scene.name.eq_ignore_ascii_case("apollo-dungeon") {
        return scene.give_back(content, keep);
    }
    store(scene, i, &offers);
    noise::cue("FX_ChestOpen", units(scene.level.chests[i].position));
    if offers.is_empty() {
        scene.say("Empty");
    } else {
        scene.panel = Some(Panel::new(Desk::Chest, offers, i));
    }
}

/// Range dans le coffre ce qu'on y laisse.
fn store(scene: &mut Scene, i: usize, offers: &[Offer]) {
    let left: Vec<String> = offers.iter().flat_map(|o| std::iter::repeat_n(o.classfile.clone(), o.amount.unwrap_or(1))).collect();
    if left.is_empty() {
        let id = scene.level.chests[i].id();
        scene.level.repaint(id, [0.0; 3]);
    }
    scene.level.chests[i].contents = Some(left);
}

/// AttemptUnseal et AttemptLockpick, sans l'attente : lève le sceau avec sa clé, ou crochète la
/// serrure. Faux s'il manque de quoi le faire.
fn undo(scene: &mut Scene, keep: &mut Keep, id: i32, lock: &Lock, at: Vec2) -> bool {
    let done = unlock(scene, keep, id, lock);
    noise::cue(if done { "FX_Door_Unlock" } else { "FX_Door_OpenFail" }, at);
    done
}

fn unlock(scene: &mut Scene, keep: &mut Keep, id: i32, lock: &Lock) -> bool {
    let (classfile, name) = if lock.sealed {
        let Some(tag) = &lock.key else {
            scene.say("Door is sealed");
            return false;
        };
        match keep.bag.key(tag) {
            Some(key) => key,
            None => {
                scene.say(&phrase("{} required", &[tag]));
                return false;
            }
        }
    } else if keep.bag.count(LOCKPICK) > 0 {
        (LOCKPICK.to_string(), "Lockpick".to_string())
    } else {
        scene.say("No lockpicks in inventory");
        return false;
    };
    keep.bag.remove(&classfile, 1);
    scene.say(&phrase("{} -1", &[&name]));
    scene.level.picked |= !lock.sealed;
    scene.level.unlock(id);
    scene.level.herald(id);
    true
}

/// Applique un geste à la liste ouverte ; vrai si des textures ont été chargées.
fn press(content: &Path, scene: &mut Scene, play: &mut Play, keep: &mut Keep, fades: &mut Fades, press: Press) -> bool {
    let Some(mut panel) = scene.panel.take() else { return false };
    let mut reload = false;
    if panel.desk == Desk::Stele {
        // Toute réponse la referme.
        if matches!(press, Press::Confirm | Press::Close) {
            noise::flat("UI_Menu_Back");
        } else {
            scene.panel = Some(panel);
        }
        return false;
    }
    match press {
        Press::Step(by) => {
            panel.step(by);
            noise::flat("UI_Menu_Change");
        }
        Press::Point(row) => panel.select(row),
        Press::Swap => {
            let other = match panel.desk {
                Desk::Buy => Some(Desk::Sell),
                Desk::Sell => Some(Desk::Buy),
                _ => None,
            };
            if let Some(desk) = other {
                open_shop(content, scene, keep, panel.owner, desk);
                if scene.panel.is_some() {
                    return false;
                }
            }
        }
        Press::Close => {
            noise::flat("UI_Menu_Back");
            // NeededItems : ces cadeaux ne se refusent pas.
            let needed = panel.desk == Desk::Gift && scene.talking.as_ref().is_some_and(|t| t.talk.needed);
            while needed && !panel.offers.is_empty() {
                let chosen = panel.offers[panel.at].classfile.clone();
                if !panel.choose(&scene.catalog, &mut keep.bag, &mut keep.purse).is_some_and(|d| d.done) {
                    break;
                }
                accept(content, scene, keep, &panel, chosen);
            }
            return needed && dress(content, scene, play, &keep.bag);
        }
        Press::Confirm => {
            let chosen = panel.offers.get(panel.at).map(|o| o.classfile.clone());
            if let Some(deal) = panel.choose(&scene.catalog, &mut keep.bag, &mut keep.purse) {
                scene.say(&deal.text);
                let skill = scene.shops.get(panel.owner).is_some_and(|s| s.teaches.is_some());
                noise::flat(match panel.desk {
                    _ if !deal.done => "unavailable",
                    Desk::Craft => "FX_Craft",
                    Desk::Sell => "Pickup_BigMoney",
                    Desk::Buy if skill => "FX_WeaponTraining",
                    Desk::Buy => "FX_BuyItem_01",
                    _ => "Item_Small_Pickup",
                });
                if deal.done {
                    let teaches = scene.shops.get(panel.owner).and_then(|s| s.teaches);
                    match (panel.desk, teaches) {
                        // L'étape suivante remplace celle que l'on vient d'acheter.
                        (Desk::Buy, Some((line, most))) => {
                            panel.offers = scene.catalog.next(line, &keep.bag, most);
                            panel.select(panel.at);
                        }
                        (Desk::Buy, None) => _ = scene.stocks.insert(panel.owner, panel.offers.clone()),
                        (Desk::Chest, _) => {
                            store(scene, panel.owner, &panel.offers);
                            scene.picked.extend(chosen.map(|c| (None, c)));
                            scene.follow(content, keep);
                        }
                        (Desk::Gift, _) => {
                            if let Some(chosen) = chosen {
                                accept(content, scene, keep, &panel, chosen);
                            }
                        }
                        _ => {}
                    }
                    reload = dress(content, scene, play, &keep.bag);
                }
            }
            if panel.offers.is_empty() && panel.desk != Desk::Sell {
                return reload;
            }
        }
    }
    if matches!(panel.desk, Desk::Buy | Desk::Sell) {
        fades.coins = 5.0;
    }
    scene.panel = Some(panel);
    reload
}

/// Un cadeau vient d'être pris : il ne reste que les autres, et l'histoire l'apprend.
fn accept(content: &Path, scene: &mut Scene, keep: &mut Keep, panel: &Panel, chosen: String) {
    scene.stocks.insert(panel.owner, panel.offers.clone());
    scene.picked.push((None, chosen));
    scene.follow(content, keep);
}

/// Un geste pendant qu'un personnage parle au joueur.
#[derive(Clone, Copy, PartialEq)]
enum Reply {
    Next,
    Step(i32),
    /// Réponse de ce rang.
    Pick(usize),
    Skip,
}

fn reply(scene: &mut Scene, reply: Reply) {
    if scene.tide.chart.is_some() {
        return scene.plot(reply);
    }
    let Some(now) = scene.talking.as_mut().filter(|t| t.holds()) else { return };
    match reply {
        Reply::Next => now.chat.press(),
        Reply::Step(by) => now.chat.select(by),
        Reply::Pick(row) if now.chat.state == State::Choosing && row < now.chat.choices.len() => {
            now.chat.chosen = row;
            now.chat.press();
        }
        Reply::Pick(_) => {}
        Reply::Skip => {
            noise::push(Noise::Hush(now.throat));
            now.chat.skip();
        }
    }
}

/// Un pas de jeu : le joueur, les autres, les portes, et l'usure. Vrai si les textures ont changé.
fn advance<'a>(content: &Path, scene: &mut Scene, play: &mut Play<'a>, mut crowd: Option<&mut Crowd<'a>>, keep: &mut Keep, fades: &mut Fades, mut input: Input) -> bool {
    scene.note.1 = (scene.note.1 - STEP).max(0.0);
    if let Some(panel) = &mut scene.panel {
        panel.flash = (panel.flash - 0.05).max(0.0);
        if matches!(panel.desk, Desk::Buy | Desk::Sell) {
            fades.coins = 5.0;
        }
        // L'atelier, la garde-robe, le carnet et les stèles suspendent le jeu ; devant un marchand ou un coffre, il continue sans nous.
        if matches!(panel.desk, Desk::Craft | Desk::Wear | Desk::Journal | Desk::Stele) {
            return false;
        }
        input = Input::default();
        if !play.fighter.alive() || (!scene.listening() && crowd.as_ref().is_some_and(|c| !c.calm(play.body.position))) {
            scene.panel = None;
        }
    }
    barter(content, scene, crowd.as_deref(), keep);
    if scene.listening() || scene.frozen {
        input = Input::default();
    }
    // ControlsFunc : quatre compagnons au plus.
    if (input.attack || input.throw) && play.gear.missile.as_ref().is_some_and(|(a, _)| a.spawns.is_some()) {
        let full = crowd.as_ref().is_some_and(|c| c.followers() >= sentry::MOST);
        if full || scene.no_followers {
            scene.say(if full { "Max 4 spawned followers" } else { "Can't spawn here" });
            (input.attack, input.throw) = (false, false);
        }
    }
    play.update(&scene.level.solids, input);
    play.fighter.batter(&play.gear.arms, |zones, force| {
        let shut = scene.shots.disarm(zones, &mut scene.level);
        scene.level.batter(zones, force) || shut
    });
    if let Some(crowd) = crowd.as_deref_mut() {
        crowd.talking = scene.talking.is_some();
        crowd.caught(std::mem::take(&mut scene.level.picked), std::mem::take(&mut scene.level.havoc));
        crowd.uttering.clone_from(&scene.uttering);
        crowd.update(&scene.level.solids, Some(play));
    }
    scene.shots.update(&mut scene.level, Some(play), crowd.as_deref_mut());
    for (ware, strength) in std::mem::take(&mut scene.shots.back) {
        let name = ware.classfile.clone();
        chime(&ware, play.body.position);
        keep.bag.take_back(ware, strength);
        if !play.fighter.busy() && keep.bag.current() == Tab::Weapon {
            keep.bag.wield(&name);
        }
        scene.redress = true;
    }
    for (classfile, at) in std::mem::take(&mut scene.level.dropped) {
        scene.let_fall(content, &classfile, at);
    }
    let quakes = crowd.as_deref_mut().map_or_else(Vec::new, |c| std::mem::take(&mut c.quakes));
    for (blast, at, who, effect) in quakes {
        scene.particles.trigger(&effect, at, None);
        noise::cue(if effect.contains("lightning") { "BlastElectric" } else if effect.contains("explosion") { "Blast" } else { "Combat_QuakeHammer" }, at);
        if blast.boats {
            // ExplodeBoatsOnly : la lame soulève le navire et l'écarte.
            if let Some((boat, to)) = scene.level.ship() {
                boat.shove((blast.force * (to.0 - at.0).signum(), -4.0 * blast.force), (at.0 - to.0).signum());
            }
            continue;
        }
        play.blast(blast, at, &scene.level.solids, false);
        if let Some(crowd) = crowd.as_deref_mut() {
            crowd.blast(blast, at, who, &scene.level.solids, None);
        }
    }
    traps::strike(&mut scene.level.hazards, Some(play), crowd.as_deref_mut());
    for (class, at) in std::mem::take(&mut scene.shots.kits) {
        if let Some(crowd) = crowd.as_deref_mut() {
            if crowd.deploy(&class, at, play.facing_left(), &scene.level.solids) {
                scene.particles.trigger("dust-spawn", at, None);
                noise::cue("FX_PlaceMechanism", at);
            }
        }
    }
    let spilled = crowd.as_deref_mut().map_or_else(Vec::new, Crowd::fallen);
    for (cloud, at) in crowd.as_deref_mut().into_iter().flat_map(|c| c.puffs.drain(..)) {
        scene.particles.trigger(cloud, at, None);
    }
    scene.blaze(play, crowd.as_deref());
    for spill in scene.level.spilled.drain(..).chain(spilled) {
        scene.loot.spill(&spill, &keep.bag);
    }
    let alive = play.fighter.alive();
    for gain in scene.loot.update(&scene.level.solids, alive.then(|| (play.body.position, play.size()))) {
        receive(play, keep, fades, gain);
    }
    let v = if play.steed().is_some() { play.body.velocity } else { (0.0, 0.0) };
    scene.lead = match scene.look {
        Some(look) => (scene.lead.0 + (look.0 - scene.lead.0) * 0.1, scene.lead.1 + (look.1 - scene.lead.1) * 0.1),
        None => (scene.lead.0 * 0.8 + v.0 * 1.65, scene.lead.1 * 0.8 + v.1 * 1.65),
    };
    scene.stage(content, play, crowd.as_deref_mut(), keep, input);
    scene.level.watch(Some(play.body.position));
    scene.level.animate(STEP);
    if !scene.level.boats.is_empty() {
        play.pools.clone_from(&scene.level.pools);
        crowd.iter_mut().for_each(|c| c.bathe(&scene.level.pools));
    }
    let carried = std::mem::take(&mut scene.level.carried);
    if let Some(crowd) = crowd.as_deref_mut() {
        crowd.carry(&carried);
    }
    scene.unfold(play, crowd, keep);
    keep.amnesty = (keep.amnesty - STEP).max(0.0);
    if scene.talking.as_ref().is_some_and(|t| t.talk.fine) {
        // ShowCoins.
        fades.coins = 5.0;
    }
    fades.update();
    (keep.health, keep.armor) = (Some(play.fighter.health), Some(play.fighter.armor));
    keep.potions = POTIONS.map(|p| play.fighter.left(p));
    if play.using && use_item(scene, play, &mut keep.bag) {
        return dress(content, scene, play, &keep.bag);
    }
    if play.titanic() {
        // Ses armes de géant ne sont pas dans le sac.
        (play.wear, scene.redress) = (0.0, false);
        return false;
    }
    let blunted = keep.bag.wear_weapon(std::mem::take(&mut play.wear));
    let broken = play.gear.guard.is_some_and(|g| keep.bag.set_shield(g.strength));
    if blunted || broken {
        (fades.weapons, fades.shields) = (if blunted { 1.0 } else { fades.weapons }, if broken { 1.0 } else { fades.shields });
        return dress(content, scene, play, &keep.bag);
    }
    if std::mem::take(&mut scene.redress) {
        return dress(content, scene, play, &keep.bag);
    }
    if play.spent {
        // L'objet lancé quitte l'inventaire ; le suivant arrive en main à la fin du geste.
        if play.held.take().is_some() {
            keep.bag.throw_weapon();
        }
        if !play.fighter.busy() {
            return dress(content, scene, play, &keep.bag);
        }
    }
    false
}

/// Ce qui s'entend à la fin de ce pas.
fn listen(desk: &mut Option<sound::Desk>, band: &mut Soundtrack, scene: &mut Scene, play: &Play, crowd: Option<&Crowd>, keep: &Keep) {
    // En dialogue, on écoute depuis la caméra.
    let (x, y) = scene.center(play.position());
    let ear = if scene.listening() { (x / level::UNIT, y / level::UNIT) } else { play.body.position };
    scene.level.murmur(ear, &mut scene.whim);
    let mut noises = noise::drain();
    let Some(desk) = desk else { return };
    // Engine.PlaySound : rien pendant la première seconde d'un niveau, sauf l'interface.
    if scene.since < 1.0 {
        noises.retain(|n| !matches!(n, Noise::Cue { at: Some(_), bank, .. } if *bank != Bank::Voices));
    }
    let paused = scene.panel.as_ref().is_some_and(|p| matches!(p.desk, trade::Desk::Craft | trade::Desk::Wear | trade::Desk::Journal | trade::Desk::Stele));
    let (here, fighter, level) = (play.body.position, &play.fighter, scene.name.to_lowercase());
    let (hunted, seen, mut brawl) = crowd.map_or((false, false, false), |c| c.battle(here, &scene.level.solids));
    match level.as_str() {
        "hades-acheron" => brawl = crowd.is_some_and(|c| c.level_with(here.1)),
        "village-act1" => brawl &= scene.story.holds(&keep.saga, None, "CombatMusicOn"),
        _ => {}
    }
    let lasting = scene.battle > scene.since;
    // EscapeDeath : à bout de forces, la musique se tait.
    let dying = fighter.alive() && fighter.health + fighter.armor < 5.0;
    if dying {
        noises.push(Noise::Hold { key: 4 << 40, bank: Bank::Effects, name: "EscapeDeathEffect".into(), at: None, volume: 1.0, pitch: None, depth: noise::DEPTH });
    }
    let fire = scene.level.rigs.iter().find(|r| level == "hades-phlegethon" && r.tag.as_deref() == Some("FireMover"));
    let mood = Mood {
        dead: !fighter.alive(),
        rising: play.rising.is_some(),
        tuned: scene.tune.as_ref().map(|t| t.0.as_str()),
        victory: scene.triumph > scene.since,
        hunted: hunted || lasting,
        seen: seen || lasting,
        brawl: brawl || lasting,
        intense: scene.intense || fighter.health < fighter.max_health * 0.3,
        dying,
        deer: play.beastly(),
        lava: fire.map(|r| (r.at.1 - here.1).max(0.0)),
        level: &level,
    };
    band.step(desk, &scene.score, &mood, |w| scene.story.holds(&keep.saga, None, w));
    desk.step(noises, ear, play.under_water(), if paused { 0.0 } else { 1.0 - scene.shade });
    scene.voiced = scene.talking.as_ref().is_some_and(|t| desk.speaks(t.throat));
    scene.uttering = desk.speakers();
}

/// Un pas de son.
fn record(desk: &sound::Desk) -> Vec<f32> {
    let mut out = vec![0.0; sound::FRAME * 2];
    desk.mixer().lock().unwrap_or_else(std::sync::PoisonError::into_inner).render(&mut out);
    out
}

/// Fichier WAV, 16 bits, stéréo.
fn save_tape(path: &Path, tape: &[f32]) -> std::io::Result<()> {
    let (size, rate) = (tape.len() as u32 * 2, sound::RATE as u32);
    let mut out = [b"RIFF".as_slice(), &(size + 36).to_le_bytes(), b"WAVEfmt ", &16u32.to_le_bytes(), &[1, 0, 2, 0], &rate.to_le_bytes(), &(rate * 4).to_le_bytes(), &[4, 0, 16, 0], b"data", &size.to_le_bytes()].concat();
    out.extend(tape.iter().flat_map(|s| ((s * 32767.0) as i16).to_le_bytes()));
    fs::write(path, out)
}

/// Le fil du son : SDL le réveille quand il lui faut des échantillons.
struct Speaker(std::sync::Arc<std::sync::Mutex<sound::Mixer>>, Vec<f32>);

impl AudioCallback<f32> for Speaker {
    fn callback(&mut self, stream: &mut AudioStream, requested: i32) {
        self.1.resize(requested.max(0) as usize / 2 * 2, 0.0);
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).render(&mut self.1);
        // Sans sortie, autant se taire.
        _ = stream.put_data_f32(&self.1);
    }
}

/// PosiedonSymbol.
fn tide_blessed(bag: &Inventory) -> bool {
    bag.stacks.iter().any(|s| s.ware.classfile.to_lowercase().contains("sym-poseidon"))
}

/// Donne au joueur ce que l'inventaire désigne.
fn dress(content: &Path, scene: &mut Scene, play: &mut Play, bag: &Inventory) -> bool {
    let changed = scene.equip(content, bag);
    if play.titanic() {
        return changed;
    }
    play.gear = scene.gear.clone();
    play.fighter.outfit(bag.max_armor());
    play.tide_blessed = tide_blessed(bag);
    (play.held, play.spent) = (bag.held(), false);
    play.carry();
    changed
}

/// Change d'arme ou de bouclier, sauf en plein coup.
fn cycle(content: &Path, scene: &mut Scene, play: &mut Play, keep: &mut Keep, fades: &mut Fades, tab: Tab, back: bool) -> bool {
    let shown = if tab == Tab::Shield { &mut fades.shields } else { &mut fades.weapons };
    *shown = 2.0;
    if play.fighter.busy() || play.placing() || !keep.bag.cycle(tab, back) {
        return false;
    }
    // DropOnSwitch : on repose ce qu'on portait.
    if let Some(dropped) = keep.bag.carried().filter(|w| w.classfile != keep.bag.weapon().ware.classfile).map(|w| w.classfile.clone()) {
        keep.bag.remove(&dropped, 1);
        scene.loot.spill(&Spill { at: play.body.position, always: vec![dropped], ..Spill::default() }, &keep.bag);
    }
    noise::cue("UI_MenuWeapon_Change", play.body.position);
    if tab != Tab::Shield {
        noise::cue(keep.bag.weapon().ware.draw.as_str(), play.body.position);
    }
    dress(content, scene, play, &keep.bag)
}

/// « Use Nectar » : un nectar si l'on est blessé, sinon une trousse pour l'armure.
fn drink(play: &mut Play, bag: &mut Inventory) {
    if bag.nectar().is_none() || play.fighter.health >= play.fighter.max_health {
        let kit = bag.stacks.iter().position(|s| s.ware.mend > 0.0);
        if let Some(i) = kit.filter(|&i| mend(play, bag.stacks[i].ware.mend)) {
            bag.stacks[i].ware.sip.iter().for_each(|s| noise::cue(s.as_str(), play.body.position));
            bag.spend(i);
        }
        return;
    }
    if let Some((i, heal)) = bag.nectar() {
        if play.fighter.drink(heal) {
            bag.stacks[i].ware.sip.iter().for_each(|s| noise::cue(s.as_str(), play.body.position));
            bag.spend(i);
        }
    }
}

fn interact(content: &Path, scene: &mut Scene, play: &mut Play, mut crowd: Option<&mut Crowd>, size: (f32, f32), keep: &mut Keep) -> Action {
    if scene.listening() {
        reply(scene, Reply::Next);
        return Action::None;
    }
    if play.steed().is_some() {
        play.dismount();
        return Action::None;
    }
    if play.titanic() {
        if scene.kneads(play, keep).is_some() {
            scene.story.add_world(&mut keep.saga, "ClayHumanStarted");
        }
        return Action::None;
    }
    let position = play.position();
    if let Some((i, _)) = scene.level.door_at(position, size) {
        let (id, lock) = (scene.level.doors[i].id, scene.level.doors[i].lock.clone());
        if scene.level.open_door(position, size) {
            scene.whisper(&mut keep.saga, id);
            return Action::None;
        }
        undo(scene, keep, id, &lock, units(position));
        return Action::None;
    }
    if let Some(action) = pick_up(scene, position, size, &mut keep.bag) {
        scene.follow(content, keep);
        return action;
    }
    if let Some(i) = scene.level.chest_at(position, size) {
        open_chest(content, scene, keep, i);
        return Action::None;
    }
    if let Some(i) = scene.level.lever_at(position, size) {
        scene.level.pull(i);
        let (id, kind, at) = (scene.level.switches[i].id, scene.level.switches[i].kind, units(scene.level.switches[i].position));
        if kind == level::Trip::Stone {
            scene.level.erase(&id.to_string());
            scene.particles.trigger("impact-stomp-small", at, None);
        } else if kind == level::Trip::Horn {
            scene.particles.trigger("soundwave", at, None);
        }
        return Action::None;
    }
    if scene.level.compass.is_some_and(|c| doors::overlaps(position, size, c.position, c.size)) {
        scene.consult(&keep.saga);
        return Action::None;
    }
    if let Some(i) = scene.level.steles.iter().position(|s| doors::overlaps(position, size, s.position, s.size)) {
        let id = scene.level.steles[i].id;
        scene.whisper(&mut keep.saga, id);
        noise::flat("UI_Menu_Click");
        scene.panel = Some(Panel::new(Desk::Stele, vec![], i));
        return Action::None;
    }
    if let Some(crowd) = crowd.as_deref_mut().filter(|_| scene.talking.is_none()) {
        let here = units(position);
        let (story, saga) = (&scene.story, &keep.saga);
        let holds = |who, c: &str| story.holds(saga, Some(who), c);
        let said = crowd.talker(here, holds).and_then(|(i, _)| crowd.address(i, here, holds));
        if let Some((who, name, talk)) = said {
            scene.hear(&mut keep.saga, who, name, talk);
            return Action::None;
        }
    }
    if let Some((who, _)) = crowd.as_ref().and_then(|c| c.mountable(units(position), &scene.level.solids)) {
        play.mount(who);
        return Action::None;
    }
    if let Some((who, _)) = crowd.as_ref().and_then(|c| c.merchant(units(position))) {
        if crowd.as_ref().is_some_and(|c| c.calm(units(position))) {
            open_shop(content, scene, keep, who, Desk::Buy);
        }
        return Action::None;
    }
    let level = &mut scene.level;
    if let Some((i, Some((stop, _)))) = level.lift_at(position, size) {
        level.rigs[i].call(stop);
        return Action::None;
    }
    let Some(i) = level.portals.iter().position(|p| doors::overlaps(position, size, p.position, p.size)) else {
        return Action::None;
    };
    let portal = &level.portals[i];
    if !portal.lock.open() {
        let (id, lock) = (portal.id, portal.lock.clone());
        undo(scene, keep, id, &lock, units(position));
        return Action::None;
    }
    let id = portal.id;
    scene.whisper(&mut keep.saga, id);
    let level = &scene.level;
    let portal = &level.portals[i];
    match &portal.leads {
        Leads::Level(to) => {
            level.creak(i).into_iter().for_each(noise::flat);
            Action::Travel { to: to.clone(), door: portal.door_id.clone() }
        }
        Leads::Here => {
            let other = level.portals.iter().enumerate().find(|(j, p)| *j != i && p.leads == Leads::Here && p.door_id == portal.door_id);
            if let Some((_, other)) = other {
                noise::flat("FX_WarpZeus");
                play.body.position = (other.position.0 / level::UNIT, other.position.1 / level::UNIT);
            }
            Action::None
        }
    }
}

struct Options {
    content: PathBuf,
    name: String,
    capture: Option<PathBuf>,
    collisions: bool,
    at_player: bool,
    playing: bool,
    /// « --script right:1,use:0.1 » : rejoué avant la capture, pour les vérifications.
    script: Option<String>,
    /// --coins, --recipe <classe> : bourse et recettes de départ.
    /// --weapon, --shield : classes de GameObjects portées au départ ; --item classe:nombre : en plus.
    keep: Keep,
    /// --hostile : tous les personnages armés attaquent à vue.
    hostile: bool,
    /// --at x,y : point de départ du joueur, en unités du monde.
    at: Option<(f32, f32)>,
    lights: bool,
    /// Où sont les parties : --saves <dossier>, sinon le dossier habituel.
    shelf: Option<Shelf>,
    /// --continue : la partie à reprendre.
    resume: Option<Save>,
    /// --sound <fichier.wav> : enregistre le son d'un script. --mute : sans son.
    sound: Option<PathBuf>,
    mute: bool,
    /// --subtitles : ce que les personnages disent au passage s'écrit aussi (Ingame Subtitles).
    subtitles: bool,
    /// --langue fr ou en : au lieu de celle des réglages.
    langue: Option<Langue>,
    /// --menu down,ok : gestes rejoués dans le menu avant une capture.
    menu: Option<String>,
}

/// Ce qui suit le niveau en cours.
enum Next {
    Travel { to: String, door: String },
    /// Reprend cette partie.
    Resume(Save),
    /// Retourne à l'accueil.
    Home,
    /// L'histoire est finie : le générique, puis l'accueil.
    Credits,
}

/// Graine du butin : fixe pour un script, afin de le rejouer à l'identique.
const SCRIPT_SEED: u64 = 7;

fn seed() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(SCRIPT_SEED, |t| t.as_nanos() as u64)
}

fn options(mut args: Vec<String>) -> Result<Options, Box<dyn Error>> {
    let mut value = |flag: &str| {
        let i = args.iter().position(|a| a == flag)?;
        (i + 1 < args.len()).then(|| args.drain(i..i + 2).nth(1)).flatten()
    };
    let saves = value("--saves").map(|d| Shelf::new(PathBuf::from(d)));
    let sound = value("--sound").map(PathBuf::from);
    let menu = value("--menu");
    let langue = value("--langue").map(|l| Langue::read(&l).ok_or("--langue : fr ou en")).transpose()?;
    langue.iter().for_each(|l| l.speak());
    let (capture, script) = (value("--capture").map(PathBuf::from), value("--script"));
    let at = value("--at").and_then(|v| v.split_once(',').and_then(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?))));
    let carried: Vec<String> = [value("--weapon"), value("--shield")].into_iter().flatten().collect();
    let known = value("--know").unwrap_or_default();
    let coins = value("--coins").map(|n| n.parse()).transpose()?.unwrap_or(0);
    let mut recipes = Vec::new();
    while let Some(recipe) = value("--recipe") {
        recipes.push(xnb2png::inventory::path(&recipe));
    }
    let mut items = Vec::new();
    while let Some(item) = value("--item") {
        items.push(item);
    }
    let mut take = |flag: &str| args.iter().position(|a| a == flag).map(|i| args.remove(i)).is_some();
    let resuming = take("--continue");
    let mute = take("--mute");
    let subtitles = take("--subtitles");
    let (collisions, playing) = (take("--collisions"), take("--play") || resuming);
    let lights = !take("--no-light");
    let at_player = take("--player") || playing;
    let hostile = take("--hostile");
    // Un script n'écrit que là où on le lui demande.
    let shelf = saves.or_else(|| Shelf::home().filter(|_| script.is_none()));
    let resume = match (&args[..], &shelf) {
        // Sans niveau : l'écran d'accueil.
        ([_], _) if !resuming => {
            args.push(String::new());
            None
        }
        ([content], Some(shelf)) if resuming => {
            let save = shelf.latest(Path::new(content))?;
            args.push(save.level.clone());
            Some(save)
        }
        _ => None,
    };
    let [content, name] = &args[..] else {
        return Err("usage : level <Content>\n        level <Content> <niveau> [--play] [--player] [--collisions] [--hostile] [--subtitles] [--langue fr|en] [--at <x>,<y>] [--weapon <classe>] [--shield <classe>] [--item <classe>[:<nombre>]] [--coins <n>] [--recipe <classe>] [--know \"<mot> <mot>\"] [--saves <dossier>] [--capture <sortie.png>]\n        level <Content> --continue".into());
    };
    let content = PathBuf::from(content);
    if let Some(bonus) = install::bonus(&content) {
        xnb2png::character::overlay(&content, bonus);
    }
    let mut keep = resume.as_ref().map_or_else(Keep::default, |s| s.keep.clone());
    keep.purse.coins += coins;
    keep.saga.world.extend(known.split_whitespace().map(str::to_string));
    for recipe in recipes {
        if !keep.purse.knows(&recipe) {
            keep.purse.recipes.push(recipe);
        }
    }
    for classfile in &carried {
        match Ware::load(&content, classfile) {
            Some((ware, count)) => keep.bag.add(ware, count),
            None => eprintln!("{classfile} ne se porte pas"),
        }
    }
    // Une scène bonus demandée par son nom vient avec son équipement.
    let given = bonus::scenes().into_iter().find(|s| resume.is_none() && items.is_empty() && carried.is_empty() && s.level.eq_ignore_ascii_case(name));
    keep.fill(&content, &given.map_or(items, |s| s.items));
    Ok(Options { sound, mute, langue, subtitles, menu, content, name: name.clone(), capture, collisions, at_player: at_player || name.is_empty(), playing: playing || name.is_empty(), script, keep, hostile, at, lights, shelf, resume })
}

/// La première scène : la partie à reprendre, ou le niveau demandé.
fn first(options: &Options, seed: u64) -> Result<Scene, Box<dyn Error>> {
    let mut scene = match &options.resume {
        Some(save) => Scene::resume(&options.content, &Save { keep: options.keep.clone(), ..save.clone() }, seed)?,
        None => Scene::load(&options.content, &options.name, None, &options.keep, seed)?,
    };
    scene.put_player(options.at);
    Ok(scene)
}

/// La partie au moment où l'on arrive dans ce niveau.
fn arrival(scene: &Scene, keep: &Keep, crouched: bool) -> Save {
    let (at, facing_left) = scene.hero.as_ref().map_or(((0.0, 0.0), false), |h| (units(h.spawn.position), h.spawn.facing_left));
    Save { level: scene.name.clone(), position: at, facing_left, crouched, keep: keep.clone() }
}

/// Quick Save.
fn quick_save(shelf: Option<&Shelf>, scene: &mut Scene, play: &Play, crowd: Option<&Crowd>, keep: &mut Keep) -> Option<Save> {
    save_game(shelf.map(|s| (s, None)), scene, play, crowd, keep)
}

/// Enregistre la partie et la renvoie, si c'est permis ; sous un numéro, ou parmi les parties rapides.
fn save_game(shelf: Option<(&Shelf, Option<u32>)>, scene: &mut Scene, play: &Play, crowd: Option<&Crowd>, keep: &mut Keep) -> Option<Save> {
    if !play.fighter.alive() || play.rising.is_some() {
        return None;
    }
    if let Some(reason) = scene.refuses(play, crowd) {
        scene.say(reason);
        return None;
    }
    // Un événement à retardement ne se perd pas dans la partie.
    scene.story.wait(&mut keep.saga, f32::INFINITY);
    let save = scene.save(play, crowd, keep);
    match shelf.map(|(s, n)| n.map_or_else(|| s.put("rapide", &save), |n| s.keep(n, &save))) {
        Some(Ok(path)) => {
            println!("{}", path.display());
            scene.snap = Some(path);
            scene.say("Game Saved");
        }
        // Elle sert quand même tant que le programme tourne.
        Some(Err(e)) => scene.say(&phrase("Game not saved: {}", &[&e.to_string()])),
        None => scene.say(&phrase("Game not saved: {}", &["no folder"])),
    }
    Some(save)
}

fn body_size(scene: &Scene) -> (f32, f32) {
    scene.hero.as_ref().map_or((3.5, 7.25), |h| h.spawn.size)
}

/// Le joueur prêt à jouer, avec sa santé et son équipement.
fn enter<'a>(hero: &'a Hero, scene: &Scene, keep: &Keep) -> Option<Play<'a>> {
    let mut play = Play::new(hero)?;
    play.pools = scene.level.pools.clone();
    play.gear = scene.gear.clone();
    play.held = keep.bag.held();
    play.fighter.outfit(keep.bag.max_armor());
    play.tide_blessed = tide_blessed(&keep.bag);
    play.fighter.armor = keep.armor.unwrap_or(play.fighter.armor);
    if let Some(health) = keep.health {
        play.fighter.health = health;
    }
    for (potion, left) in POTIONS.into_iter().zip(keep.potions).filter(|(_, left)| *left > 0.0) {
        play.fighter.enchant(potion, left);
    }
    Some(play)
}

/// Résultat d'un script : la scène, les personnages, la position du joueur et l'interface.
struct Shot {
    scene: Scene,
    drawn: Vec<Fixed>,
    center: Option<(f32, f32)>,
    interface: Vec<Quad>,
    hint: Option<(String, (f32, f32))>,
    speech: Vec<(usize, [Vertex; 6])>,
}

/// Rejoue « action:durée,... » (left, right, up, down, walk, jump, use, shield, attack, throw, hold,
/// weapon, arrows, bombs, guard, drink, wait). « throw » tient la touche de lancer, « attack+hold »
/// celle d'attaque. « @dx;dy » vise à la souris, en unités depuis le joueur. Listes : craft, wear, journal, next,
/// prev, ok, tab, close. Dialogue : say (suite), skip, next, prev. « revisit » sort du niveau et y revient ; « save » et « load » (avec --saves)
/// enregistrent et reprennent la partie.
fn run_script(options: &Options, mut scene: Scene) -> Result<Shot, Box<dyn Error>> {
    let script = options.script.as_deref().unwrap_or("wait:1");
    let mut parts = script.split(',').peekable();
    let mut keep = options.keep.clone();
    let mut fades = Fades::default();
    let content = &options.content;
    // --sound : ce qu'on aurait entendu, dans un fichier.
    let mut desk = options.sound.as_ref().map(|_| sound::Desk::load(content, dialogue::folder(content).as_deref(), SCRIPT_SEED));
    desk.iter_mut().for_each(|d| d.log = Some(vec![]));
    let mut tape: Vec<f32> = vec![];
    let mut band = Soundtrack::default();
    let mut crouched = options.resume.as_ref().is_some_and(|s| s.crouched);
    loop {
        let size = body_size(&scene);
        let npcs: Vec<Npc> = std::mem::take(&mut scene.level.npcs);
        let hero = scene.hero.take();
        let Some(mut play) = hero.as_ref().filter(|h| h.placed).and_then(|h| enter(h, &scene, &keep)) else {
            let drawn = hero.as_ref().map_or_else(Vec::new, |h| Crowd::new(h, &npcs, false, scene.level.paths.clone()).draw());
            scene.hero = hero;
            return Ok(Shot { scene, drawn, center: None, interface: vec![], hint: None, speech: vec![] });
        };
        if std::mem::take(&mut crouched) {
            play.crouch();
        }
        let mut crowd = hero.as_ref().map(|h| Crowd::new(h, &npcs, options.hostile, scene.level.paths.clone()).bathed(scene.level.pools.clone()).voiced(options.subtitles, seed()));
        let (mut travel, mut loading) = (None, None);
        while let Some(part) = parts.next() {
            let (action, seconds) = part.split_once(':').ok_or("script : action:durée")?;
            let (seconds, mut spent) = (seconds.parse::<f32>()?, 0.0);
            for i in 0.. {
                // Au ralenti, un pas dure plus longtemps.
                if spent > seconds - STEP / 2.0 {
                    break;
                }
                let input = Input {
                    left: action.contains("left"),
                    right: action.contains("right"),
                    up: action.contains("up"),
                    down: action.contains("down"),
                    walk: action.contains("walk"),
                    jump: action.contains("jump") && i == 0,
                    jump_held: action.contains("jump"),
                    target: action.split_once('@').and_then(|(_, t)| t.split_once(';')).and_then(|(x, y)| Some((play.body.position.0 + x.parse::<f32>().ok()?, play.body.position.1 + y.parse::<f32>().ok()?))),
                    swipe: 0.0,
                    shield: action.contains("shield"),
                    attack: action.contains("attack") && i == 0,
                    throw: action.contains("throw") && i == 0,
                    hold: action.contains("throw") || action.contains("hold"),
                    roll: action.contains("roll"),
                    short_hops: false,
                };
                advance(content, &mut scene, &mut play, crowd.as_mut(), &mut keep, &mut fades, input);
                listen(&mut desk, &mut band, &mut scene, &play, crowd.as_ref(), &keep);
                tape.extend(desk.iter().flat_map(record));
                spent += STEP / scene.slow;
                if i == 0 {
                    match action {
                        "weapon" => _ = cycle(content, &mut scene, &mut play, &mut keep, &mut fades, Tab::Weapon, false),
                        "arrows" => _ = cycle(content, &mut scene, &mut play, &mut keep, &mut fades, Tab::Arrows, false),
                        "bombs" => _ = cycle(content, &mut scene, &mut play, &mut keep, &mut fades, Tab::Bombs, false),
                        "item" => _ = cycle(content, &mut scene, &mut play, &mut keep, &mut fades, Tab::Item, false),
                        "craft" => open_craft(content, &mut scene, &keep),
                        "revisit" => travel = Some((scene.name.clone(), String::new())),
                        "autosave" => _ = options.shelf.as_ref().ok_or("autosave demande --saves")?.put("auto", &scene.save(&play, crowd.as_ref(), &keep))?,
                        "save" => _ = quick_save(options.shelf.as_ref(), &mut scene, &play, crowd.as_ref(), &mut keep),
                        "load" => loading = Some(options.shelf.as_ref().ok_or("load demande --saves")?.latest(content)?),
                        "wear" => open_wardrobe(content, &mut scene, &keep),
                        "journal" => open_journal(content, &mut scene, &mut keep),
                        "say" => reply(&mut scene, Reply::Next),
                        "skip" => reply(&mut scene, Reply::Skip),
                        "next" | "prev" if scene.panel.is_none() => reply(&mut scene, Reply::Step(if action == "next" { 1 } else { -1 })),
                        "next" | "prev" | "ok" | "tab" | "close" => {
                            let geste = match action {
                                "next" => Press::Step(1),
                                "prev" => Press::Step(-1),
                                "ok" => Press::Confirm,
                                "tab" => Press::Swap,
                                _ => Press::Close,
                            };
                            press(content, &mut scene, &mut play, &mut keep, &mut fades, geste);
                        }
                        "guard" => _ = cycle(content, &mut scene, &mut play, &mut keep, &mut fades, Tab::Shield, false),
                        "drink" => drink(&mut play, &mut keep.bag),
                        _ => {}
                    }
                }
                if action == "use" && i == 0 {
                    match interact(content, &mut scene, &mut play, crowd.as_mut(), size, &mut keep) {
                        Action::Gained(gain) => receive(&mut play, &mut keep, &mut fades, gain),
                        Action::Taken(name, tab) => {
                            println!("ramassé : {name} ({tab:?})");
                            dress(content, &mut scene, &mut play, &keep.bag);
                        }
                        Action::Travel { to, door } => travel = Some((to, door)),
                        Action::None => {}
                    }
                }
                travel = travel.or_else(|| scene.exit.take());
                if travel.is_some() || loading.is_some() {
                    break;
                }
            }
            let p = play.body.position;
            println!(
                "{part} -> x {:.2} y {:.2} sol {} mur {} santé {:.1} endurance {:.2} bouclier {:.1} pièces {} armure {:.1}/{}",
                p.0, p.1, play.on_ground(), play.on_wall(), play.fighter.health, play.fighter.stamina, play.gear.guard.map_or(0.0, |g| g.strength), keep.purse.coins, play.fighter.armor, play.fighter.max_armor
            );
            if let Some(desk) = &mut desk {
                let (all, heard) = desk.count();
                println!("  sons : {} ({heard} audibles sur {all})", desk.log.replace(vec![]).unwrap_or_default().join(", "));
            }
            if travel.is_some() || loading.is_some() {
                break;
            }
        }
        if let Some(save) = loading {
            (scene, crouched) = (Scene::resume(content, &save, SCRIPT_SEED)?, save.crouched);
            keep = save.keep;
            continue;
        }
        if let Some((to, door)) = travel {
            scene.conclude(crowd.as_mut(), &mut keep);
            keep.levels.extend([scene.remember(crowd.as_ref(), false)]);
            scene = Scene::load(content, &to, Some((&scene.name, &door)), &keep, SCRIPT_SEED)?;
            desk.iter_mut().for_each(sound::Desk::clear);
            continue;
        }
        if let Some(path) = &options.sound {
            save_tape(path, &tape)?;
        }
        let mut drawn = Vec::new();
        if let Some(crowd) = &crowd {
            for (class, health, alive, state) in crowd.report() {
                println!("  {class} : {}{state}", if alive { format!("{health:.1}") } else { "mort".to_string() });
            }
            // Les autres personnages passent derrière le joueur.
            drawn = crowd.draw();
        }
        drawn.extend(scene.loot.draw());
        drawn.extend(play.draw());
        drawn.extend(scene.shots.draw());
        if options.collisions {
            drawn.extend(play.outline(scene.level.white));
        }
        let screen = (CAPTURE.0 as f32, CAPTURE.1 as f32);
        let camera = Camera { center: scene.center(play.position()), zoom: screen.1 / 1080.0 * scene.zoom };
        let interface = scene.interface(&play, crowd.as_ref(), &keep, fades, &camera, screen);
        let center = Some(camera.center);
        let mut speech = Vec::new();
        add_speech(&mut speech, &scene, crowd.as_ref(), &camera, screen);
        let hint = hint(&scene, crowd.as_ref(), &play, size, &keep).filter(|_| scene.panel.is_none() && play.steed().is_none());
        drop((play, crowd));
        scene.hero = hero;
        return Ok(Shot { scene, drawn, center, interface, hint, speech });
    }
}

fn capture(options: &Options, path: &Path) -> Result<(), Box<dyn Error>> {
    let scene = first(options, SCRIPT_SEED)?;
    let Shot { scene, drawn, center, interface, hint, speech } = if options.playing {
        run_script(options, scene)?
    } else {
        let mut drawn = Vec::new();
        if let Some(hero) = &scene.hero {
            drawn = Crowd::new(hero, &scene.level.npcs, false, scene.level.paths.clone()).draw();
            if hero.placed {
                drawn.extend(hero.standing(&scene.gear));
            }
        }
        Shot { scene, drawn, center: None, interface: vec![], hint: None, speech: vec![] }
    };
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&Default::default()))?;
    let mut gpu = Gpu::new(&adapter, wgpu::TextureFormat::Rgba8Unorm, &scene.level.textures, wgpu::AddressMode::Repeat)?;
    scene.show(&mut gpu);
    let screen = (CAPTURE.0 as f32, CAPTURE.1 as f32);
    let mut camera = start(&scene.level, scene.hero.as_ref(), screen, options.at_player);
    if let Some(center) = center {
        camera.center = center;
    }
    let mut quads = scene.level.build(&camera, screen, options.collisions, &drawn);
    // Comme dans le jeu, les particules passent sous la carte de lumière.
    quads.extend(scene.particles.draw(&camera, screen));
    let mut top = over(&scene, &camera, screen);
    if let Some(center) = center {
        add_bubble(&mut top, &scene, hint, center.1 - body_size(&scene).1 / 2.0 * level::UNIT, &camera, screen);
    }
    top.extend(speech);
    top.extend(interface);
    let light = options.lights.then(|| scene.level.lighting(&camera, screen));
    println!("{} éléments dessinés", quads.len());
    if let Some(script) = &options.menu {
        let art = Art::load(&options.content)?;
        gpu.set_menu(&art.textures);
        let mut menu = Menu::new(options.shelf.clone(), 1, true, place_names(&options.content), Settings::default());
        rehearse(&mut menu, &art, script, screen);
        let [r, g, b, _] = scene.level.color;
        top.extend(menu.draw(&art, screen, [r, g, b]));
    }
    write_png(path, &gpu.capture(CAPTURE, &quads, light.as_ref(), &top))
}

/// Le fichier des réglages, à côté des parties.
const SETTINGS: &str = "reglages.conf";
/// Ce que met LoadingScreen après l'introduction.
const OPENING: &str = "village-act1";

fn keep_settings(shelf: Option<&Shelf>, settings: &Settings) {
    if let Some(Err(e)) = shelf.map(|s| s.write_note(SETTINGS, &settings.write())) {
        eprintln!("réglages non écrits : {e}");
    }
}

/// La langue choisie dans les options ; celle du bureau tant qu'on n'a rien choisi.
pub fn langue(shelf: Option<&Shelf>) -> Langue {
    let chosen = shelf.and_then(|s| s.note(SETTINGS)).and_then(|t| t.lines().find_map(|l| Langue::read(l.strip_prefix("langue ")?)));
    chosen.unwrap_or_else(Langue::of_system)
}

fn place_names(content: &Path) -> HashMap<String, String> {
    map_names(&level::maps(content)).into_iter().map(|(file, name)| (file.to_lowercase(), name)).collect()
}

/// La fenêtre et ce qui y dessine.
struct Stage {
    /// Avant la fenêtre : elle doit disparaître la première.
    surface: wgpu::Surface<'static>,
    window: sdl3::video::Window,
    adapter: wgpu::Adapter,
    gpu: Gpu,
    format: wgpu::TextureFormat,
    config: Option<wgpu::SurfaceConfiguration>,
    /// VSync.
    sync: bool,
}

impl Stage {
    /// L'image à peindre ; None si la fenêtre n'en a pas pour l'instant.
    fn frame(&mut self, (width, height): (u32, u32)) -> Result<Option<wgpu::SurfaceTexture>, Box<dyn Error>> {
        if self.config.as_ref().is_none_or(|c| (c.width, c.height) != (width, height)) {
            let mut c = self.surface.get_default_config(&self.adapter, width, height).ok_or("surface non gérée")?;
            c.format = self.format;
            c.present_mode = if self.sync { wgpu::PresentMode::Fifo } else { wgpu::PresentMode::AutoNoVsync };
            self.surface.configure(&self.gpu.device, &c);
            self.config = Some(c);
        }
        Ok(match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => Some(frame),
            _ => {
                std::thread::sleep(std::time::Duration::from_millis(16));
                self.config = None;
                None
            }
        })
    }
}

fn apply(settings: &Settings, desk: &mut Option<sound::Desk>) {
    settings.langue.speak();
    desk.iter_mut().for_each(|d| d.levels = settings.volumes.map(|v| v as f32 / 100.0));
}

/// VSync, et la difficulté de l'emplacement en cours.
fn tune(settings: &Settings, stage: &mut Stage, slot: u32) {
    if std::mem::replace(&mut stage.sync, settings.vsync) != settings.vsync {
        stage.config = None;
    }
    combat::set_difficulty(settings.hardness[(slot as usize).clamp(1, 3) - 1]);
}

/// Largeur de l'image d'une partie.
const THUMB: u32 = 480;

fn save_picture(path: &Path, (width, height): (u32, u32), pixels: &[u8]) -> Result<(), Box<dyn Error>> {
    let mut enc = png::Encoder::new(fs::File::create(path)?, width, height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()?.write_image_data(pixels)?;
    Ok(())
}

fn read_picture(path: &Path) -> Option<xnb::Texture> {
    let mut reader = png::Decoder::new(std::io::BufReader::new(fs::File::open(path).ok()?)).read_info().ok()?;
    let mut rgba = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut rgba).ok()?;
    (info.color_type == png::ColorType::Rgba && info.bit_depth == png::BitDepth::Eight).then_some(xnb::Texture { width: info.width, height: info.height, rgba })
}

/// Prépare l'image de la partie que le menu désigne. `shown` : celle qu'on a déjà chargée.
fn show_picture(menu: &mut Menu, stage: &mut Stage, shown: &mut Option<PathBuf>) {
    let wanted = menu.glimpse();
    if *shown != wanted {
        let image = wanted.as_deref().and_then(read_picture);
        menu.sight = image.as_ref().map(|i| (i.width, i.height));
        image.iter().for_each(|i| stage.gpu.set_film(i));
        *shown = wanted;
    }
}

/// VideoApply : plein écran, ou fenêtre de la taille choisie.
fn fit(settings: &Settings, stage: &mut Stage) {
    if stage.window.fullscreen_state() == sdl3::video::FullscreenType::Off && settings.full || !settings.full && stage.window.fullscreen_state() != sdl3::video::FullscreenType::Off {
        if let Err(e) = stage.window.set_fullscreen(settings.full) {
            eprintln!("plein écran : {e}");
        }
        stage.window.sync();
    }
    if !settings.full && stage.window.size() != settings.size {
        if let Err(e) = stage.window.set_size(settings.size.0, settings.size.1) {
            eprintln!("fenêtre : {e}");
        }
        stage.window.set_position(WindowPos::Centered, WindowPos::Centered);
    }
}

/// MiscSettings.ResolutionOptions, sans ce qui dépasse l'écran.
fn window_sizes(content: &Path, window: &sdl3::video::Window) -> Vec<(u32, u32)> {
    let xml = find(content, "Settings/Misc.xml").and_then(|p| fs::read_to_string(p).ok()).unwrap_or_default();
    let doc = roxmltree::Document::parse(&xml).ok();
    let number = |n: roxmltree::Node, tag| n.children().find(|c| c.has_tag_name(tag)).and_then(|c| c.text()).and_then(|t| t.trim().parse::<u32>().ok());
    let mut sizes: Vec<_> = doc.iter().flat_map(|d| d.descendants()).filter(|n| n.has_tag_name("ResolutionOption")).filter_map(|n| Some((number(n, "Width")?, number(n, "Height")?))).collect();
    if sizes.is_empty() {
        sizes = vec![(1280, 720), (1600, 900), (1920, 1080)];
    }
    if let Ok(screen) = window.get_display().and_then(|d| d.get_bounds()) {
        sizes.retain(|s| s.0 <= screen.width() && s.1 <= screen.height());
    }
    sizes
}

/// Ce que tient le joueur : clavier, souris, manettes.
struct Hands {
    events: sdl3::EventPump,
    mouse: sdl3::mouse::MouseUtil,
    pads: Option<Pads>,
    /// La dernière chose qu'il a touchée est une manette.
    pad: bool,
}

impl Hands {
    /// Les boutons qui viennent d'être pressés ; à demander après les événements.
    fn taps(&mut self) -> Vec<Tap> {
        let taps = self.pads.as_mut().map_or_else(Vec::new, Pads::poll);
        let leans = self.pads.as_ref().is_some_and(|p| [p.left(), p.right()].iter().any(|s| s.0.hypot(s.1) > 0.3));
        self.pad |= leans || !taps.is_empty();
        taps
    }

    /// Clavier et souris reprennent la main.
    fn touched(&mut self, event: &Event) {
        self.pad &= match event {
            Event::KeyDown { .. } | Event::MouseButtonDown { .. } => false,
            Event::MouseMotion { xrel, yrel, .. } => xrel.abs() + yrel.abs() <= 3.0,
            _ => true,
        };
    }
}

/// La prise que presse un événement.
fn gripped(event: &Event) -> Option<Grip> {
    match *event {
        Event::KeyDown { scancode: Some(key), repeat: false, .. } => Some(Grip::Key(key)),
        Event::MouseButtonDown { mouse_btn, .. } => Some(Grip::Mouse(mouse_btn)),
        Event::MouseWheel { y, .. } if y != 0.0 => Some(Grip::Wheel(y > 0.0)),
        _ => None,
    }
}

/// Un événement, pour le menu ouvert.
fn menu_event(menu: &mut Menu, event: &Event, density: f32, art: &Art, screen: (f32, f32)) -> Option<Act> {
    if menu.waiting() {
        if let Some(grip) = gripped(event) {
            menu.take(Some(grip).filter(|g| *g != Grip::Key(Scancode::Escape)));
        }
        return None;
    }
    menu.press(menu_press(event, density)?, art, screen)
}

/// Un bouton de manette, pour le menu ouvert.
fn menu_tap(menu: &mut Menu, tap: Tap, art: &Art, screen: (f32, f32)) -> Option<Act> {
    use menu::Press;
    if menu.waiting() {
        if let Tap::Knob(knob) = tap {
            menu.take(Some(Grip::Pad(knob)).filter(|_| knob != Knob::Button(Button::Start)));
        }
        return None;
    }
    let press = match tap {
        Tap::Flick(0, y) => Press::Step(y),
        Tap::Flick(x, _) => Press::Side(x),
        Tap::Knob(Knob::Button(button)) => match button {
            Button::DPadUp => Press::Step(-1),
            Button::DPadDown => Press::Step(1),
            Button::DPadLeft => Press::Side(-1),
            Button::DPadRight => Press::Side(1),
            Button::South => Press::Confirm,
            Button::East => Press::Back,
            Button::Start if menu.popup => Press::Back,
            _ => return None,
        },
        Tap::Knob(_) => return None,
    };
    menu.press(press, art, screen)
}

/// Où se tient le viseur de la souris directionnelle, en unités autour du joueur.
const CIRCLE: f32 = 20.0;

/// LookAround : au-delà de 300 pixels du centre, la caméra part du côté de la souris, de 900 pixels au plus.
fn look_around(pointer: (f32, f32), screen: (f32, f32)) -> (f32, f32) {
    let scale = screen.0 / 1920.0;
    let (x, y) = ((pointer.0 - screen.0 / 2.0) / scale, (pointer.1 - screen.1 / 2.0) / scale * 1.77);
    let far = x.hypot(y);
    let go = ((far - 300.0) * 1.9).clamp(0.0, 900.0) / far.max(1.0);
    (x * go, y * go)
}

/// Ce que veut dire un événement pour un menu.
fn menu_press(event: &Event, density: f32) -> Option<menu::Press> {
    use menu::Press;
    Some(match event {
        Event::KeyDown { scancode: Some(key), repeat, .. } => match key {
            Scancode::Up | Scancode::W => Press::Step(-1),
            Scancode::Down | Scancode::S => Press::Step(1),
            Scancode::Left | Scancode::A => Press::Side(-1),
            Scancode::Right | Scancode::D => Press::Side(1),
            Scancode::Return | Scancode::KpEnter | Scancode::Space | Scancode::E if !repeat => Press::Confirm,
            Scancode::Escape if !repeat => Press::Back,
            _ => return None,
        },
        Event::MouseMotion { x, y, .. } => Press::Point(x * density, y * density),
        Event::MouseButtonDown { mouse_btn: MouseButton::Left, x, y, .. } => Press::Click(x * density, y * density),
        Event::MouseButtonDown { mouse_btn: MouseButton::Right, .. } => Press::Back,
        _ => return None,
    })
}

/// Une partie prête à jouer.
struct Begun {
    scene: Scene,
    keep: Keep,
    crouched: bool,
    last_save: Save,
    slot: u32,
}

/// L'écran d'accueil.
struct Hall<'a> {
    options: &'a Options,
    art: &'a Art,
    names: &'a HashMap<String, String>,
    sizes: Vec<(u32, u32)>,
}

const INTRO: &str = "opening_720p";
const OUTRO: &str = "credits_720p";

fn film_path(content: &Path, name: &str) -> Option<PathBuf> {
    find(content, &format!("Videos/{name}.ogv"))
}

/// BrushColors : « Orange ».
const ORANGE: [f32; 3] = [226.0 / 255.0, 113.0 / 255.0, 43.0 / 255.0];

impl Hall<'_> {
    /// Accueille le joueur jusqu'à ce qu'une partie commence ; None s'il s'en va.
    fn welcome(&self, stage: &mut Stage, hands: &mut Hands, desk: &mut Option<sound::Desk>, band: &mut Soundtrack, settings: &mut Settings) -> Result<Option<Begun>, Box<dyn Error>> {
        stage.window.set_title("Apotheon")?;
        loop {
            let Some(act) = self.wait(stage, hands, desk, band, settings)? else { return Ok(None) };
            if matches!(act, Act::New(_)) && !self.watch(stage, hands, desk, band, INTRO, menu::words().skip_intro)? {
                return Ok(None);
            }
            let size = stage.window.size_in_pixels();
            if let Some(frame) = stage.frame((size.0.max(1), size.1.max(1)))? {
                let screen = (size.0 as f32, size.1 as f32);
                stage.gpu.draw(&frame.texture.create_view(&Default::default()), &self.art.loading(screen));
                stage.gpu.queue.present(frame);
            }
            match self.begin(act) {
                Ok(begun) => {
                    stage.window.set_title(&format!("Apotheon - {}", begun.scene.name))?;
                    return Ok(Some(begun));
                }
                Err(e) => eprintln!("Impossible de commencer : {e}"),
            }
        }
    }

    /// PlayVideo : la montre jusqu'au bout, ou jusqu'à ce qu'on la passe. Absente ou abîmée, on s'en passe.
    /// Faux si la fenêtre se ferme.
    fn watch(&self, stage: &mut Stage, hands: &mut Hands, desk: &mut Option<sound::Desk>, band: &mut Soundtrack, name: &str, question: &str) -> Result<bool, Box<dyn Error>> {
        let Some(path) = film_path(&self.options.content, name) else { return Ok(true) };
        let mut film = match Film::open(&path) {
            Ok(film) => film,
            Err(e) => {
                eprintln!("{} : {e}", path.display());
                return Ok(true);
            }
        };
        let mixer = desk.as_ref().map(|d| d.mixer());
        let reel = || mixer.as_ref().map(|m| m.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
        // VideoPlayer.Volume.
        let volume = 0.7 * desk.as_ref().map_or(0.0, |d| d.levels.iter().copied().fold(0.0, f32::max));
        reel().iter_mut().for_each(|m| m.reel = sound::Reel { volume, ..Default::default() });
        hands.mouse.show_cursor(false);
        let (mut shown, mut asking, mut last, mut late) = (None, None, Instant::now(), 0.0_f32);
        let mut heard = sound::Reel::default();
        let open = 'film: loop {
            let size = stage.window.size_in_pixels();
            let screen = (size.0 as f32, size.1 as f32);
            let density = screen.0 / stage.window.size().0.max(1) as f32;
            // Oui ou non ; None : on change d'avis.
            let mut said: Vec<menu::Press> = vec![];
            for event in hands.events.poll_iter() {
                if matches!(event, Event::Quit { .. }) {
                    break 'film false;
                }
                said.extend(menu_press(&event, density));
            }
            for tap in hands.taps() {
                said.extend(match tap {
                    Tap::Flick(x, y) => Some(menu::Press::Step(x + y)),
                    Tap::Knob(Knob::Button(Button::DPadUp | Button::DPadLeft)) => Some(menu::Press::Step(-1)),
                    Tap::Knob(Knob::Button(Button::DPadDown | Button::DPadRight)) => Some(menu::Press::Step(1)),
                    Tap::Knob(Knob::Button(Button::South)) => Some(menu::Press::Confirm),
                    Tap::Knob(Knob::Button(Button::East | Button::Start)) => Some(menu::Press::Back),
                    Tap::Knob(_) => None,
                });
            }
            for press in said {
                use menu::Press;
                asking = match (asking, press) {
                    (None, Press::Back) => Some(true),
                    (None, _) | (Some(_), Press::Back) => None,
                    (Some(yes), Press::Step(_) | Press::Side(_)) => Some(!yes),
                    (Some(yes), Press::Point(x, y)) => Some(self.art.answer(screen, (x, y)).unwrap_or(yes)),
                    (Some(yes), Press::Click(x, y)) => match self.art.answer(screen, (x, y)) {
                        Some(true) => break 'film true,
                        Some(false) => None,
                        None => Some(yes),
                    },
                    (Some(true), Press::Confirm) => break 'film true,
                    (Some(false), Press::Confirm) => None,
                };
                hands.mouse.show_cursor(asking.is_some());
            }
            let dt = last.elapsed().as_secs_f32().min(0.5);
            last = Instant::now();
            late = (late + dt).min(0.25);
            while late >= STEP {
                late -= STEP;
                if let Some(desk) = desk {
                    band.home(desk, "Silence");
                    desk.step(noise::drain(), (0.0, 0.0), false, 1.0);
                }
            }
            match film.advance(f64::from(dt), &mut heard) {
                Ok(Some(image)) => {
                    shown = Some((image.width, image.height));
                    stage.gpu.set_film(&image);
                }
                Ok(None) => {}
                Err(e) => {
                    eprintln!("{} : {e}", path.display());
                    break true;
                }
            }
            reel().iter_mut().for_each(|m| m.reel.samples.append(&mut heard.samples));
            heard.samples.clear();
            if film.over() {
                break true;
            }
            if size.0 == 0 || size.1 == 0 {
                std::thread::sleep(std::time::Duration::from_millis(16));
                continue;
            }
            let Some(frame) = stage.frame(size)? else { continue };
            let mut quads = shown.map_or_else(Vec::new, |image| self.art.film(image, screen));
            quads.extend(asking.into_iter().flat_map(|yes| self.art.ask(screen, question, yes)));
            stage.gpu.draw(&frame.texture.create_view(&Default::default()), &quads);
            stage.gpu.queue.present(frame);
        };
        reel().iter_mut().for_each(|m| m.reel = sound::Reel::default());
        hands.mouse.show_cursor(true);
        Ok(open)
    }

    fn begin(&self, act: Act) -> Result<Begun, Box<dyn Error>> {
        let content = &self.options.content;
        match act {
            Act::Open(slot, path) => {
                let save = Shelf::open(&path, content)?;
                let scene = Scene::resume(content, &save, seed())?;
                Ok(Begun { scene, keep: save.keep.clone(), crouched: save.crouched, last_save: save, slot })
            }
            Act::New(slot) => {
                let keep = self.options.keep.clone();
                let scene = Scene::load(content, OPENING, None, &keep, seed())?;
                let last_save = arrival(&scene, &keep, false);
                Ok(Begun { scene, keep, crouched: false, last_save, slot })
            }
            Act::Bonus(i) => {
                let wanted = bonus::scenes().into_iter().nth(i).ok_or("scène absente")?;
                let mut keep = Keep::default();
                keep.fill(content, &wanted.items);
                let scene = Scene::load(content, &wanted.level, None, &keep, seed())?;
                let last_save = arrival(&scene, &keep, false);
                Ok(Begun { scene, keep, crouched: false, last_save, slot: bonus::SLOT })
            }
            _ => Err("rien à commencer".into()),
        }
    }

    /// Le menu, jusqu'au choix d'une partie.
    fn wait(&self, stage: &mut Stage, hands: &mut Hands, desk: &mut Option<sound::Desk>, band: &mut Soundtrack, settings: &mut Settings) -> Result<Option<Act>, Box<dyn Error>> {
        let shelf = self.options.shelf.as_ref();
        let mut menu = Menu::new(shelf.cloned(), 1, false, self.names.clone(), settings.clone());
        (menu.sizes, menu.reel) = (self.sizes.clone(), film_path(&self.options.content, OUTRO).is_some());
        let (mut last, mut late, mut picture) = (Instant::now(), 0.0_f32, None);
        loop {
            let size = stage.window.size_in_pixels();
            let screen = (size.0 as f32, size.1 as f32);
            let density = screen.0 / stage.window.size().0.max(1) as f32;
            let mut asked = vec![];
            for event in hands.events.poll_iter().collect::<Vec<_>>() {
                if matches!(event, Event::Quit { .. }) {
                    return Ok(None);
                }
                hands.touched(&event);
                menu.grasp(hands.pad);
                asked.extend(menu_event(&mut menu, &event, density, self.art, screen));
            }
            for tap in hands.taps() {
                menu.grasp(hands.pad);
                asked.extend(menu_tap(&mut menu, tap, self.art, screen));
            }
            if menu.settings != *settings {
                settings.clone_from(&menu.settings);
                apply(settings, desk);
                tune(settings, stage, 1);
                keep_settings(shelf, settings);
            }
            for act in asked {
                match act {
                    Act::Quit => return Ok(None),
                    Act::New(_) | Act::Bonus(_) | Act::Open(..) => return Ok(Some(act)),
                    Act::Apply => fit(settings, stage),
                    Act::Credits => {
                        if !self.watch(stage, hands, desk, band, OUTRO, menu::words().skip_credits)? {
                            return Ok(None);
                        }
                        (last, picture) = (Instant::now(), None);
                    }
                    _ => {}
                }
            }
            late = (late + last.elapsed().as_secs_f32()).min(0.25);
            last = Instant::now();
            while late >= STEP {
                late -= STEP;
                menu.step(self.art, screen);
                let noises = noise::drain();
                if let Some(desk) = desk {
                    band.home(desk, if menu.credits() { "Aristesia" } else { "Menu" });
                    desk.step(noises, (0.0, 0.0), false, 1.0);
                }
            }
            if size.0 == 0 || size.1 == 0 {
                std::thread::sleep(std::time::Duration::from_millis(50));
                continue;
            }
            show_picture(&mut menu, stage, &mut picture);
            let Some(frame) = stage.frame(size)? else { continue };
            self.paint(&menu, &stage.gpu, &frame.texture.create_view(&Default::default()), size);
            stage.gpu.queue.present(frame);
        }
    }

    fn paint(&self, menu: &Menu, gpu: &Gpu, target: &wgpu::TextureView, size: (u32, u32)) {
        let screen = (size.0 as f32, size.1 as f32);
        let marks = [Pic::Surface, Pic::Bump, Pic::Vignette].map(|p| self.art.whole(p, screen, if p == Pic::Vignette { 1.0 } else { 0.9 }));
        gpu.draw_wall(target, size, &menu.draw(self.art, screen, ORANGE), marks, menu.light(screen));
    }
}

/// Rejoue les gestes de --menu : down, up, left, right, ok, back, ou un nombre de pas à attendre.
fn rehearse(menu: &mut Menu, art: &Art, script: &str, screen: (f32, f32)) {
    use menu::Press;
    for word in script.split(',') {
        let press = match word {
            "down" => Press::Step(1),
            "up" => Press::Step(-1),
            "left" => Press::Side(-1),
            "right" => Press::Side(1),
            "ok" => Press::Confirm,
            "back" => Press::Back,
            _ => {
                (0..word.parse().unwrap_or(1)).for_each(|_| menu.step(art, screen));
                continue;
            }
        };
        if let Some(act) = menu.press(press, art, screen) {
            println!("{act:?}");
        }
    }
}

/// L'accueil, dans une image.
fn capture_home(options: &Options, path: &Path) -> Result<(), Box<dyn Error>> {
    let (art, names) = (Art::load(&options.content)?, place_names(&options.content));
    let screen = (CAPTURE.0 as f32, CAPTURE.1 as f32);
    let mut menu = Menu::new(options.shelf.clone(), 1, false, names.clone(), Settings::default());
    rehearse(&mut menu, &art, options.menu.as_deref().unwrap_or("60"), screen);
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&Default::default()))?;
    let mut gpu = Gpu::new(&adapter, wgpu::TextureFormat::Rgba8Unorm, &[], wgpu::AddressMode::Repeat)?;
    gpu.set_menu(&art.textures);
    let hall = Hall { options, art: &art, names: &names, sizes: vec![] };
    write_png(path, &gpu.read_back(CAPTURE, |target| hall.paint(&menu, &gpu, target, CAPTURE)))
}

fn write_png(path: &Path, pixels: &[u8]) -> Result<(), Box<dyn Error>> {
    save_picture(path, CAPTURE, pixels)
}

/// L'icône de la fenêtre : celle de l'application, sinon celle qui accompagne le jeu.
fn icon(content: &Path) -> Option<xnb::Texture> {
    let program = std::env::current_exe().ok();
    let beside = std::env::var_os("APPDIR").map(PathBuf::from).into_iter().chain(program.iter().filter_map(|p| p.parent()).map(Path::to_path_buf)).chain(content.parent().map(Path::to_path_buf));
    beside.filter_map(|d| find(&d, "apotheon.png")).find_map(|p| read_picture(&p))
}

/// Joue, ou rejoue un script, selon ces arguments.
pub fn play(args: Vec<String>) -> Result<(), Box<dyn Error>> {
    let options = options(args)?;
    if let Some(path) = &options.capture {
        return if options.name.is_empty() { capture_home(&options, path) } else { capture(&options, path) };
    }
    let content = &options.content;
    // Sous ce nom, le bureau reconnaît la fenêtre et lui donne l'icône de l'application.
    _ = sdl3::set_app_metadata(Some("Apotheon"), Some(env!("CARGO_PKG_VERSION")), Some("apotheon"));
    let sdl = sdl3::init()?;
    let mut window = sdl.video()?.window("Apotheon", 1280, 720).position_centered().resizable().high_pixel_density().build()?;
    if let Some(mut image) = icon(content) {
        let (w, h) = (image.width, image.height);
        if let Ok(icon) = sdl3::surface::Surface::from_data(&mut image.rgba, w, h, w * 4, sdl3::pixels::PixelFormat::RGBA32) {
            window.set_icon(icon);
        }
    }
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    // Sûr : la surface est déclarée après la fenêtre, donc détruite avant elle.
    let surface = unsafe { instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::from_display_and_window(&window, &window)?)? };
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        compatible_surface: Some(&surface),
        ..Default::default()
    }))?;
    let formats = surface.get_capabilities(&adapter).formats;
    let format = formats.iter().copied().find(|f| !f.has_srgb_suffix()).ok_or("pas de format non sRGB")?;
    let gpu = Gpu::new(&adapter, format, &[], wgpu::AddressMode::Repeat)?;
    let mut stage = Stage { surface, window, adapter, gpu, format, config: None, sync: true };
    let pads = sdl.gamepad().map_err(|e| eprintln!("manettes : {e}")).ok().map(Pads::new);
    let mut hands = Hands { events: sdl.event_pump()?, mouse: sdl.mouse(), pads, pad: false };
    let sizes = window_sizes(content, &stage.window);
    let (mut collisions, mut follow) = (options.collisions, options.at_player);
    let mut lights = options.lights;
    let mut band = Soundtrack::default();
    // Sans carte son, le jeu reste muet, et se joue quand même.
    let mut desk = (options.playing && !options.mute).then(|| sound::Desk::load(content, dialogue::folder(content).as_deref(), seed()));
    let spec = AudioSpec { freq: Some(sound::RATE as i32), channels: Some(2), format: Some(AudioFormat::f32_sys()) };
    let speaker = desk.as_ref().and_then(|d| {
        let open = sdl.audio().and_then(|a| a.open_playback_stream(&spec, Speaker(d.mixer(), vec![])));
        open.map_err(|e| eprintln!("son : {e}")).ok()
    });
    if let Some(Err(e)) = speaker.as_ref().map(|s| s.resume()) {
        eprintln!("son : {e}");
    }
    // Les images du menu : sans elles, on joue quand même un niveau demandé, et Échap quitte.
    let art = Art::load(content).map_err(|e| eprintln!("menu : {e}")).ok();
    if let Some(art) = &art {
        stage.gpu.set_menu(&art.textures);
    }
    let names = place_names(content);
    let mut settings = options.shelf.as_ref().and_then(|s| s.note(SETTINGS)).map_or_else(Settings::default, |t| Settings::read(&t));
    settings.langue = options.langue.unwrap_or_else(|| langue(options.shelf.as_ref()));
    apply(&settings, &mut desk);
    fit(&settings, &mut stage);
    let mut slot = 1;
    let mut hall = art.as_ref().map(|art| Hall { options: &options, art, names: &names, sizes: sizes.clone() });
    let (mut scene, mut keep, mut crouched, mut last_save);
    if options.name.is_empty() {
        let hall = hall.as_mut().ok_or("images du menu absentes : donner un niveau")?;
        sdl.mouse().show_cursor(true);
        let Some(begun) = hall.welcome(&mut stage, &mut hands, &mut desk, &mut band, &mut settings)? else { return Ok(()) };
        Begun { scene, keep, crouched, last_save, slot } = begun;
    } else {
        scene = first(&options, seed())?;
        keep = options.keep.clone();
        crouched = options.resume.as_ref().is_some_and(|s| s.crouched);
        // Ce qu'on reprend après une mort : la dernière partie enregistrée, ou l'entrée du niveau.
        last_save = arrival(&scene, &keep, crouched);
    }

    // Un tour de cette boucle par niveau visité.
    'level: loop {
        // Le viseur remplace la flèche du système tant qu'on joue.
        sdl.mouse().show_cursor(!options.playing);
        if scene.name.eq_ignore_ascii_case("village-end") && !settings.finished {
            settings.finished = true;
            keep_settings(options.shelf.as_ref(), &settings);
        }
        tune(&settings, &mut stage, slot);
        let shelf = options.shelf.as_ref().map(|s| s.slot(slot));
        desk.iter_mut().for_each(sound::Desk::clear);
        scene.show(&mut stage.gpu);
        stage.gpu.set_textures(&scene.level.textures);
        let size = body_size(&scene);
        // Le joueur est sorti de la scène : ramasser un objet la modifie.
        let hero = scene.hero.take();
        let npcs: Vec<Npc> = std::mem::take(&mut scene.level.npcs);
        let mut play = hero.as_ref().filter(|h| options.playing && h.placed).and_then(|h| enter(h, &scene, &keep));
        if let Some(play) = play.as_mut().filter(|_| crouched) {
            play.crouch();
        }
        let mut crowd = hero.as_ref().map(|h| Crowd::new(h, &npcs, options.hostile, scene.level.paths.clone()).bathed(scene.level.pools.clone()).voiced(options.subtitles || settings.subtitles, seed()));
        let mut fades = Fades::default();
        let mut camera: Option<Camera> = None;
        let mut zoomed = 1.0;
        let (mut accumulator, mut jump, mut action, mut attack, mut throw) = (0.0_f32, false, false, false, false);
        let (mut switch, mut thirsty, mut craft, mut wardrobe, mut journal) = (None, false, false, false, false);
        let (mut quick, mut reprise, mut halt) = (false, false, false);
        let mut presses: Vec<Press> = Vec::new();
        // Souris : position (pixels), mouvement à venir, et qui commande, d'elle ou du clavier.
        let (mut pointer, mut moved, mut swipe, mut mouse) = ((0.0_f32, 0.0_f32), (0.0_f32, 0.0_f32), 0.0_f32, false);
        let (mut click, mut wheel) = (false, 0);
        // Souris directionnelle : le regard, en unités autour du joueur ; et visée de la manette, pour un temps.
        let (mut gaze, mut aimed) = ((if play.as_ref().is_some_and(Play::facing_left) { -5.0 } else { 5.0 }, 0.0), ((0.0_f32, 0.0_f32), 0.0_f32));
        let mut last = Instant::now();
        // Le menu ouvert par-dessus la partie, et le temps qu'il a à rattraper.
        let (mut pause, mut idle): (Option<Menu>, f32) = (None, 0.0);
        let (mut picture, mut vigor) = (None, 0.0_f32);
        let next = 'frames: loop {
            let density = stage.window.size_in_pixels().0 as f32 / stage.window.size().0.max(1) as f32;
            let mut asked = None;
            let mut verbs: Vec<Verb> = vec![];
            for event in hands.events.poll_iter().collect::<Vec<_>>() {
                hands.touched(&event);
                if let (Some(menu), Some(art), false) = (&mut pause, &art, matches!(event, Event::Quit { .. })) {
                    if let Event::MouseMotion { x, y, .. } = event {
                        pointer = (x * density, y * density);
                    }
                    let (w, h) = stage.window.size_in_pixels();
                    menu.grasp(hands.pad);
                    asked = menu_event(menu, &event, density, art, (w as f32, h as f32)).or(asked);
                    continue;
                }
                // Dans une liste ou un dialogue, les touches ont un autre sens ; clics et molette y servent plus bas.
                let free = scene.panel.is_none() && !scene.listening() && scene.tide.chart.is_none();
                let verb = gripped(&event).and_then(|g| settings.keys.verb(g));
                match event {
                    Event::MouseMotion { x, y, xrel, yrel, .. } => {
                        pointer = (x * density, y * density);
                        moved = (moved.0 + xrel, moved.1 + yrel);
                        // Un simple frôlement ne prend pas la main sur le clavier.
                        mouse |= xrel.abs() + yrel.abs() > 3.0;
                    }
                    Event::MouseWheel { .. } if free => verbs.extend(verb),
                    Event::MouseWheel { y, .. } => wheel += if y > 0.0 { 1 } else { -1 },
                    Event::MouseButtonDown { mouse_btn: MouseButton::Right, .. } if scene.panel.is_some() => presses.push(Press::Close),
                    Event::MouseButtonDown { mouse_btn, x, y, .. } => {
                        (pointer, mouse) = ((x * density, y * density), true);
                        click |= mouse_btn == MouseButton::Left;
                        verbs.extend(verb.filter(|_| free));
                    }
                    Event::KeyDown { scancode: Some(key), .. } if scene.panel.is_some() => match key {
                        Scancode::Up | Scancode::W => presses.push(Press::Step(-1)),
                        Scancode::Down | Scancode::S => presses.push(Press::Step(1)),
                        Scancode::Return | Scancode::KpEnter => presses.push(Press::Confirm),
                        Scancode::Tab => presses.push(Press::Swap),
                        Scancode::Escape => presses.push(Press::Close),
                        _ => presses.extend(match verb {
                            Some(Verb::Interact) => Some(Press::Confirm),
                            Some(Verb::Craft | Verb::Armor | Verb::Journal) => Some(Press::Close),
                            _ => None,
                        }),
                    },
                    Event::KeyDown { scancode: Some(key), repeat: false, .. } if scene.listening() => match key {
                        Scancode::Return | Scancode::KpEnter | Scancode::Space => reply(&mut scene, Reply::Next),
                        Scancode::Up | Scancode::W => reply(&mut scene, Reply::Step(-1)),
                        Scancode::Down | Scancode::S => reply(&mut scene, Reply::Step(1)),
                        Scancode::_1 => reply(&mut scene, Reply::Pick(0)),
                        Scancode::_2 => reply(&mut scene, Reply::Pick(1)),
                        Scancode::_3 => reply(&mut scene, Reply::Pick(2)),
                        Scancode::_4 => reply(&mut scene, Reply::Pick(3)),
                        Scancode::Escape => reply(&mut scene, Reply::Skip),
                        _ if verb == Some(Verb::Interact) => reply(&mut scene, Reply::Next),
                        _ => {}
                    },
                    Event::KeyDown { scancode: Some(Scancode::Escape), .. } if play.is_some() && art.is_some() => halt = true,
                    Event::KeyDown { scancode: Some(key), .. } if verb.is_some() => {
                        // J et I, sans la souris : on vise avec les flèches.
                        mouse &= !(matches!(key, Scancode::J | Scancode::I) && matches!(verb, Some(Verb::Attack | Verb::Throw)));
                        verbs.extend(verb);
                    }
                    Event::Quit { .. } | Event::KeyDown { scancode: Some(Scancode::Escape), .. } => break 'level,
                    Event::KeyDown { scancode: Some(Scancode::Home), .. } => (camera, follow) = (None, false),
                    Event::KeyDown { scancode: Some(Scancode::P), repeat: false, .. } => (camera, follow) = (None, true),
                    Event::KeyDown { scancode: Some(Scancode::F3), repeat: false, .. } => collisions = !collisions,
                    Event::KeyDown { scancode: Some(Scancode::L), repeat: false, .. } => lights = !lights,
                    _ => {}
                }
            }
            for tap in hands.taps() {
                let (w, h) = stage.window.size_in_pixels();
                let direction = match tap {
                    Tap::Flick(_, y) => y,
                    Tap::Knob(Knob::Button(Button::DPadUp)) => -1,
                    Tap::Knob(Knob::Button(Button::DPadDown)) => 1,
                    Tap::Knob(_) => 0,
                };
                let button = if let Tap::Knob(Knob::Button(button)) = tap { Some(button) } else { None };
                let verb = if let Tap::Knob(knob) = tap { settings.keys.verb(Grip::Pad(knob)) } else { None };
                if let (Some(menu), Some(art)) = (&mut pause, &art) {
                    menu.grasp(true);
                    asked = menu_tap(menu, tap, art, (w as f32, h as f32)).or(asked);
                } else if button == Some(Button::Start) {
                    halt |= play.is_some();
                } else if scene.panel.is_some() {
                    presses.extend(match button {
                        _ if direction != 0 => Some(Press::Step(direction)),
                        Some(Button::South | Button::West) => Some(Press::Confirm),
                        Some(Button::East | Button::Back) => Some(Press::Close),
                        Some(Button::LeftShoulder | Button::RightShoulder) => Some(Press::Swap),
                        _ => None,
                    });
                } else if scene.listening() || scene.tide.chart.is_some() {
                    match button {
                        _ if direction != 0 => reply(&mut scene, Reply::Step(direction)),
                        Some(Button::South | Button::West) => reply(&mut scene, Reply::Next),
                        Some(Button::East) => reply(&mut scene, Reply::Skip),
                        _ => {}
                    }
                } else {
                    verbs.extend(verb);
                }
            }
            if std::mem::take(&mut halt) && art.is_some() && pause.is_none() {
                let mut menu = Menu::new(options.shelf.clone(), slot, true, names.clone(), settings.clone());
                menu.sizes.clone_from(&sizes);
                menu.grasp(hands.pad);
                (pause, picture) = (Some(menu), None);
                noise::flat("UI_Menu_Click");
            }
            for verb in verbs {
                match verb {
                    Verb::Attack => attack = true,
                    Verb::Throw => throw = true,
                    Verb::Jump => jump = true,
                    Verb::Interact => action = true,
                    Verb::Craft => craft = true,
                    Verb::Armor => wardrobe = true,
                    Verb::Journal => journal = true,
                    Verb::QuickSave => quick = true,
                    Verb::QuickLoad => reprise = true,
                    Verb::Nectar => thirsty = true,
                    Verb::Melee => switch = Some((Tab::Weapon, false)),
                    Verb::Missile => switch = Some((Tab::Arrows, false)),
                    Verb::Bomb => switch = Some((Tab::Bombs, false)),
                    Verb::Item => switch = Some((Tab::Item, false)),
                    Verb::Offhand => switch = Some((Tab::Shield, false)),
                    Verb::NextItem | Verb::PrevItem => switch = Some((keep.bag.current(), verb == Verb::PrevItem)),
                    Verb::NextKind | Verb::PrevKind => switch = keep.bag.beside(verb == Verb::PrevKind).map(|t| (t, false)).or(switch),
                    // Ceux que l'on tient.
                    Verb::Shield | Verb::Look | Verb::Walk | Verb::Up | Verb::Down | Verb::Left | Verb::Right | Verb::Roll => {}
                }
            }
            let now = Instant::now();
            let real = now.duration_since(last).as_secs_f32();
            last = now;

            if let Some(menu) = pause.as_ref().filter(|m| m.settings != settings) {
                settings.clone_from(&menu.settings);
                apply(&settings, &mut desk);
                tune(&settings, &mut stage, slot);
                keep_settings(options.shelf.as_ref(), &settings);
                crowd.iter_mut().for_each(|c| c.captions = options.subtitles || settings.subtitles);
            }
            match asked {
                None => {}
                Some(Act::Quit) => break 'level,
                Some(Act::Home | Act::Bonus(_)) => break 'frames Next::Home,
                Some(Act::Open(_, path)) => match Shelf::open(&path, content) {
                    Ok(save) => break 'frames Next::Resume(save),
                    Err(e) => scene.say(&format!("{} : {e}", path.display())),
                },
                Some(Act::Save(n)) => {
                    pause = None;
                    if let Some(save) = play.as_ref().and_then(|p| save_game(shelf.as_ref().map(|s| (s, Some(n))), &mut scene, p, crowd.as_ref(), &mut keep)) {
                        last_save = save;
                    }
                }
                Some(Act::Apply) => fit(&settings, &mut stage),
                Some(Act::Resume | Act::New(_) | Act::Credits) => pause = None,
            }

            let (width, height) = stage.window.size_in_pixels();
            if width == 0 || height == 0 {
                std::thread::sleep(std::time::Duration::from_millis(50));
                continue;
            }
            let screen = (width as f32, height as f32);
            // Le jeu attend pendant qu'on est au menu ; la musique, elle, continue.
            let dt = if pause.is_some() { 0.0 } else { real };
            if let (Some(menu), Some(art), Some(play)) = (&mut pause, &art, &play) {
                idle = (idle + real).min(0.25);
                while idle >= STEP {
                    idle -= STEP;
                    menu.step(art, screen);
                    let noises = noise::drain();
                    desk.iter_mut().for_each(|d| d.step(noises.clone(), play.body.position, play.under_water(), 0.0));
                }
            }
            zoomed = if camera.is_none() { 1.0 } else { zoomed };
            let view = camera.get_or_insert_with(|| start(&scene.level, hero.as_ref(), screen, follow));
            let keys = hands.events.keyboard_state();
            let buttons = hands.events.mouse_state();
            let held = |k| keys.is_scancode_pressed(k);
            // Dans un menu ou une liste, tenir une touche n'agit pas sur le joueur.
            let holds = |verb| settings.keys.held(verb, |grip| match grip {
                Grip::Key(key) => held(key),
                Grip::Mouse(button) => buttons.is_mouse_button_pressed(button),
                Grip::Wheel(_) => false,
                Grip::Pad(_) => hands.pads.as_ref().is_some_and(|p| p.holds(grip)),
            });
            let label = |verb| settings.keys.of(verb, hands.pad).map_or_else(|| "?".to_string(), |g| g.label().to_uppercase());
            scene.pad = hands.pad;
            scene.taught = [label(Verb::Craft), label(Verb::Journal)];
            // La languette d'une case n'a la place que d'une lettre.
            scene.tags = [Verb::Melee, Verb::Missile, Verb::Bomb, Verb::Item, Verb::Offhand].map(|v| Some(label(v)).filter(|l| l.chars().count() == 1 && l != "?").unwrap_or_default());
            let mut dynamic = Vec::new();
            if let Some(play) = &mut play {
                if std::mem::take(&mut craft) && play.fighter.alive() {
                    open_craft(content, &mut scene, &keep);
                }
                if std::mem::take(&mut wardrobe) && play.fighter.alive() {
                    open_wardrobe(content, &mut scene, &keep);
                }
                if std::mem::take(&mut journal) && play.fighter.alive() {
                    open_journal(content, &mut scene, &mut keep);
                }
                // SaveGame d'un événement : sans un mot, et sauf en plein combat.
                if scene.autosave && play.fighter.alive() && (play.titanic() || scene.refuses(play, crowd.as_ref()).is_none()) {
                    scene.autosave = false;
                    last_save = scene.save(play, crowd.as_ref(), &keep);
                    match shelf.as_ref().map(|s| s.put("auto", &last_save)) {
                        Some(Ok(path)) => scene.snap = Some(path),
                        Some(Err(e)) => scene.say(&phrase("Game not saved: {}", &[&e.to_string()])),
                        None => {}
                    }
                }
                if std::mem::take(&mut quick) {
                    if let Some(save) = quick_save(shelf.as_ref(), &mut scene, play, crowd.as_ref(), &mut keep) {
                        last_save = save;
                    }
                }
                if std::mem::take(&mut reprise) {
                    match shelf.as_ref().map(|s| s.latest(content)) {
                        Some(Ok(save)) => break 'frames Next::Resume(save),
                        Some(Err(e)) => {
                            eprintln!("{e}");
                            scene.say("No saved game");
                        }
                        None => scene.say("No saved game"),
                    }
                }
                let wheel = std::mem::take(&mut wheel);
                if let Some(panel) = &scene.panel {
                    // La souris choisit la ligne qu'elle survole ; un clic ailleurs ne fait rien.
                    let row = Hud::row_at(panel, pointer, screen).filter(|_| click || moved != (0.0, 0.0));
                    presses.extend(row.map(Press::Point));
                    presses.extend((click && (row.is_some() || panel.desk == Desk::Stele)).then_some(Press::Confirm));
                    presses.extend((wheel != 0).then_some(Press::Step(-wheel)));
                } else if let Some(chart) = scene.tide.chart.as_mut() {
                    let row = scene.hud.as_ref().and_then(|h| h.choice_at(chart.choices.len(), pointer, screen)).filter(|_| click || moved != (0.0, 0.0));
                    chart.chosen = row.unwrap_or(chart.chosen);
                    if click && row.is_some() {
                        reply(&mut scene, Reply::Next);
                    }
                } else if let Some(now) = scene.talking.as_mut().filter(|t| t.holds()) {
                    // Un clic passe à la suite, ou choisit la réponse qu'il désigne.
                    let count = now.chat.choices.len();
                    let row = scene.hud.as_ref().filter(|_| now.chat.state == State::Choosing).and_then(|h| h.choice_at(count, pointer, screen));
                    if let Some(row) = row.filter(|_| click || moved != (0.0, 0.0)) {
                        now.chat.chosen = row;
                    }
                    if click && (row.is_some() || now.chat.state == State::Speaking) {
                        reply(&mut scene, Reply::Next);
                    }
                }
                click = false;
                let busy = scene.panel.is_some() || scene.listening() || scene.tide.chart.is_some() || pause.is_some();
                let looking = holds(Verb::Look) && !busy;
                let middle = (screen.0 / 2.0 - scene.lead.0 * view.zoom, screen.1 / 2.0 - scene.lead.1 * view.zoom);
                // MouseControl.Directional : la souris, tenue par la fenêtre, fait tourner le regard à vingt unités du joueur.
                let circling = settings.circling && mouse && !busy && !looking && !hands.pad;
                if circling != sdl.mouse().relative_mouse_mode(&stage.window) {
                    sdl.mouse().set_relative_mouse_mode(&stage.window, circling);
                    if !circling {
                        // La flèche reparaît là où l'on visait.
                        sdl.mouse().warp_mouse_in_window(&stage.window, pointer.0 / density, pointer.1 / density);
                    }
                }
                if circling {
                    let unit = view.zoom * level::UNIT / density;
                    gaze = (gaze.0 + moved.0 / unit, gaze.1 + moved.1 / unit);
                    let far = f32::hypot(gaze.0, gaze.1);
                    if far > CIRCLE {
                        gaze = (gaze.0 / far * CIRCLE, gaze.1 / far * CIRCLE);
                    }
                    let reach = CIRCLE * level::UNIT * view.zoom / far.clamp(0.1, CIRCLE);
                    pointer = (middle.0 + gaze.0 * reach, middle.1 + gaze.1 * reach);
                } else if mouse && !busy {
                    gaze = ((pointer.0 - middle.0) / view.zoom / level::UNIT, (pointer.1 - middle.1) / view.zoom / level::UNIT);
                }
                let (stick, other) = hands.pads.as_ref().map_or(((0.0, 0.0), (0.0, 0.0)), |p| (p.left(), p.right()));
                scene.look = looking.then(|| if hands.pad { (other.0 * 900.0, other.1 * 900.0) } else { look_around(pointer, screen) });
                // À la manette : le stick de droite, qu'on lâche sans perdre sa visée d'une seconde, sinon l'adversaire d'en face.
                aimed.1 -= dt;
                if other.0.hypot(other.1) > 0.85 && !looking {
                    aimed = (other, 1.0);
                }
                let way = if play.on_wall() { 0.8 } else { 0.1 };
                let steer = |lean: f32, least: f32| hands.pad && lean > least;
                let gripping = play.on_wall() || play.under_water();
                let sighted = if aimed.1 > 0.0 {
                    let far = aimed.0 .0.hypot(aimed.0 .1).max(0.1);
                    Some((play.body.position.0 + aimed.0 .0 / far * 30.0, play.body.position.1 + aimed.0 .1 / far * 30.0))
                } else {
                    // Partir de l'autre côté fait lâcher l'adversaire des yeux.
                    let away = stick.0.abs() > 0.1 && (stick.0 < 0.0) != play.facing_left();
                    crowd.as_ref().filter(|_| hands.pad && !away).and_then(|c| c.focus(play, &scene.level.solids))
                };
                // Le joueur est au centre de l'écran.
                let here = (play.body.position.0 + scene.lead.0 / level::UNIT, play.body.position.1 + scene.lead.1 / level::UNIT);
                let toward = ((pointer.0 - screen.0 / 2.0) / view.zoom / level::UNIT, (pointer.1 - screen.1 / 2.0) / view.zoom / level::UNIT);
                let target: Option<Vec2> = if hands.pad { sighted } else { mouse.then_some((here.0 + toward.0, here.1 + toward.1)) };
                let length = toward.0.hypot(toward.1).max(0.1);
                // Part du mouvement perpendiculaire au regard : positive vers le bas.
                let mut across = (toward.0 * moved.1 - toward.1 * moved.0) / length * toward.0.signum();
                moved = (0.0, 0.0);
                // Physique à pas fixe, comme le jeu.
                accumulator = (accumulator + dt * scene.slow).min(0.25);
                let mut reload = false;
                while accumulator >= STEP {
                    accumulator -= STEP;
                    swipe = swipe * 0.5 + std::mem::take(&mut across);
                    let input = Input {
                        left: holds(Verb::Left) || steer(-stick.0, way),
                        right: holds(Verb::Right) || steer(stick.0, way),
                        up: holds(Verb::Up) || steer(-stick.1, if gripping { 0.2 } else { 0.5 }),
                        down: holds(Verb::Down) || steer(stick.1, if gripping { 0.2 } else { 0.3 }),
                        target,
                        // MeleeUp et MeleeDown : le stick de gauche, à la manette.
                        swipe: if hands.pad { stick.1 * 4.0 } else { swipe },
                        walk: holds(Verb::Walk) || (hands.pad && stick.0.abs() < 0.5),
                        jump: std::mem::take(&mut jump),
                        jump_held: holds(Verb::Jump),
                        shield: holds(Verb::Shield),
                        // Un appui bref entre deux pas compte aussi.
                        attack: std::mem::take(&mut attack),
                        throw: std::mem::take(&mut throw),
                        hold: holds(Verb::Attack) || holds(Verb::Throw),
                        roll: holds(Verb::Roll) && !busy,
                        short_hops: hands.pad,
                    };
                    reload |= advance(content, &mut scene, play, crowd.as_mut(), &mut keep, &mut fades, input);
                    listen(&mut desk, &mut band, &mut scene, play, crowd.as_ref(), &keep);
                }
                for geste in presses.drain(..) {
                    reload |= press(content, &mut scene, play, &mut keep, &mut fades, geste);
                }
                if let Some((tab, back)) = switch.take() {
                    reload |= cycle(content, &mut scene, play, &mut keep, &mut fades, tab, back);
                }
                if std::mem::take(&mut thirsty) {
                    drink(play, &mut keep.bag);
                }
                if std::mem::take(&mut action) && play.fighter.alive() {
                    match interact(content, &mut scene, play, crowd.as_mut(), size, &mut keep) {
                        Action::Gained(gain) => receive(play, &mut keep, &mut fades, gain),
                        Action::Taken(_, tab) => {
                            match tab {
                                Tab::Weapon | Tab::Arrows | Tab::Bombs | Tab::Item if keep.bag.current() == tab => fades.weapons = 2.0,
                                Tab::Shield => fades.shields = 2.0,
                                _ => {}
                            }
                            reload |= dress(content, &mut scene, play, &keep.bag);
                        }
                        Action::Travel { to, door } => break 'frames Next::Travel { to, door },
                        Action::None => {}
                    }
                }
                if let Some((to, door)) = scene.exit.take() {
                    break 'frames Next::Travel { to, door };
                }
                if scene.troie.over && hall.is_some() {
                    break 'frames Next::Home;
                }
                if scene.ended() && hall.is_some() && film_path(content, OUTRO).is_some() {
                    break 'frames Next::Credits;
                }
                if play.fighter.death.as_ref().is_some_and(|d| play.fighter.time > d.at + RETRY_DELAY) {
                    break 'frames Next::Resume(last_save.clone());
                }
                if reload {
                    stage.gpu.set_textures(&scene.level.textures);
                }
                view.center = scene.center(play.position());
                view.zoom *= scene.zoom / std::mem::replace(&mut zoomed, scene.zoom);
                dynamic = scene.loot.draw();
                dynamic.extend(play.draw());
                dynamic.extend(scene.shots.draw());
                if collisions {
                    dynamic.extend(play.outline(scene.level.white));
                }
            } else {
                // Vitesse constante à l'écran, quel que soit le zoom.
                let axis = |negative, positive| f32::from(i8::from(held(positive)) - i8::from(held(negative)));
                let step = 600.0 * dt / view.zoom;
                view.center.0 += axis(Scancode::Left, Scancode::Right) * step;
                view.center.1 += axis(Scancode::Up, Scancode::Down) * step;
                if let Some(hero) = hero.as_ref().filter(|h| h.placed) {
                    dynamic = hero.standing(&scene.gear);
                }
            }
            if let Some(crowd) = &mut crowd {
                if play.is_none() {
                    accumulator = (accumulator + dt).min(0.25);
                    while accumulator >= STEP {
                        accumulator -= STEP;
                        crowd.update(&scene.level.solids, None);
                        scene.shots.update(&mut scene.level, None, Some(crowd));
                    }
                }
                let mut all = crowd.draw();
                all.append(&mut dynamic);
                dynamic = all;
            }
            let zoom = i8::from(held(Scancode::PageUp)) - i8::from(held(Scancode::PageDown));
            view.zoom = (view.zoom * 2.0_f32.powf(f32::from(zoom) * dt)).clamp(0.02, 8.0);

            if let Some(menu) = &mut pause {
                show_picture(menu, &mut stage, &mut picture);
            }
            if let Some(play) = &play {
                // Le jeu secoue la manette à chaque coup reçu, et plus longtemps pour une explosion.
                let now = play.fighter.health + play.fighter.armor;
                let lost = std::mem::replace(&mut vigor, now) - now;
                if let Some(pads) = hands.pads.as_mut().filter(|_| hands.pad && lost > 0.5) {
                    pads.rumble(0.5, if lost > 20.0 { 0.7 } else { 0.5 });
                }
            }
            let Some(frame) = stage.frame((width, height))? else { continue };
            let mut quads = scene.level.build(view, screen, collisions, &dynamic);
            // Comme dans le jeu, les particules passent sous la carte de lumière.
            quads.extend(scene.particles.draw(view, screen));
            let mut top = over(&scene, view, screen);
            if let Some(play) = &play {
                let hint = hint(&scene, crowd.as_ref(), play, size, &keep).filter(|_| play.fighter.alive() && scene.panel.is_none() && play.steed().is_none());
                add_speech(&mut top, &scene, crowd.as_ref(), view, screen);
                // « E » laisse la place à la touche choisie.
                let hint = hint.map(|(text, at)| (text.strip_prefix("E  ").map(|t| format!("{}  {t}", label(Verb::Interact))).unwrap_or(text), at));
                add_bubble(&mut top, &scene, hint, play.position().1 - size.1 / 2.0 * level::UNIT, view, screen);
                top.extend(scene.interface(play, crowd.as_ref(), &keep, fades, view, screen));
                if let (Some(menu), Some(art)) = (&pause, &art) {
                    let [r, g, b, _] = scene.level.color;
                    top.extend(menu.draw(art, screen, [r, g, b]));
                }
                let sight = (aimed.1 > 0.0 && hands.pad && pause.is_none()).then(|| {
                    let (p, far) = (play.position(), aimed.0 .0.hypot(aimed.0 .1).max(0.1));
                    let place = |p: f32, lean: f32, center: f32, screen: f32| (p + lean / far * 13.0 * level::UNIT - center) * view.zoom + screen / 2.0;
                    (place(p.0, aimed.0 .0, view.center.0, screen.0), place(p.1, aimed.0 .1, view.center.1, screen.1))
                });
                let pointer = sight.unwrap_or(pointer);
                if let Some(hud) = scene.hud.as_ref().filter(|_| sight.is_some() || (!hands.pad && (mouse || scene.panel.is_some() || pause.is_some()))) {
                    let ranged = play.gear.arms.ranged || play.fighter.aiming().is_some();
                    let kind = if scene.panel.is_some() || pause.is_some() { Pointer::Menu } else if ranged { Pointer::Ranged } else { Pointer::Melee };
                    top.extend(hud.pointer(kind, pointer, screen));
                }
            }
            let light = lights.then(|| scene.level.lighting(view, screen));
            if let Some(path) = scene.snap.take_if(|_| scene.shade < 0.05) {
                let size = (THUMB, (THUMB * height / width).max(1));
                let image = stage.gpu.capture(size, &quads, light.as_ref(), &over(&scene, view, screen));
                if let Err(e) = save_picture(&path.with_extension("png"), size, &image) {
                    eprintln!("image de la partie : {e}");
                }
            }
            stage.gpu.draw_lit(&frame.texture.create_view(&Default::default()), (width, height), &quads, light.as_ref(), &top);
            stage.gpu.queue.present(frame);
        };
        sdl.mouse().set_relative_mouse_mode(&stage.window, false);
        if let (Next::Home | Next::Credits, Some(hall)) = (&next, &mut hall) {
            if matches!(next, Next::Credits) && !hall.watch(&mut stage, &mut hands, &mut desk, &mut band, OUTRO, menu::words().skip_credits)? {
                break 'level;
            }
            desk.iter_mut().for_each(sound::Desk::clear);
            sdl.mouse().show_cursor(true);
            let Some(begun) = hall.welcome(&mut stage, &mut hands, &mut desk, &mut band, &mut settings)? else { break 'level };
            drop((play, crowd));
            Begun { scene, keep, crouched, last_save, slot } = begun;
            continue;
        }
        let (loaded, wanted) = match &next {
            Next::Home | Next::Credits => break 'level,
            Next::Travel { to, door } => {
                scene.conclude(crowd.as_mut(), &mut keep);
                keep.levels.extend([scene.remember(crowd.as_ref(), false)]);
                (Scene::load(content, to, Some((&scene.name, door)), &keep, seed()), to)
            }
            Next::Resume(save) => (Scene::resume(content, save, seed()), &save.level),
        };
        match loaded {
            Ok(mut arrived) => {
                if let Next::Resume(save) = next {
                    (keep, crouched) = (save.keep.clone(), save.crouched);
                    last_save = save;
                } else {
                    crouched = false;
                    last_save = arrival(&arrived, &keep, false);
                    match shelf.as_ref().map(|s| s.put("auto", &last_save)) {
                        Some(Ok(path)) => arrived.snap = Some(path),
                        Some(Err(e)) => arrived.say(&phrase("Game not saved: {}", &[&e.to_string()])),
                        None => {}
                    }
                    // Mourir aussitôt ne condamne pas à recommencer blessé.
                    (last_save.keep.health, last_save.keep.armor) = (None, None);
                }
                stage.window.set_title(&format!("Apotheon - {}", arrived.name))?;
                scene = arrived;
            }
            // Niveau absent : on reste où l'on est.
            Err(e) => {
                eprintln!("Impossible d'ouvrir {wanted} : {e}");
                drop((play, crowd));
                scene.hero = hero;
                scene.level.npcs = npcs;
            }
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    match play(std::env::args().skip(1).collect()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Erreur : {e}");
            ExitCode::FAILURE
        }
    }
}
