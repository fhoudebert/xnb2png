//! Fiches Content/Characters et couleurs Content/Settings/Colors.xml.
use crate::inventory::path;
use crate::chatter::{self, Gaze};
use crate::errands::Follow;
use crate::feuds::{Crime, Feud};
use crate::story::{Fight, Part};
use crate::trade::{Line, Offer};
use roxmltree::Document;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Ce que la fiche dit d'un animal : allure et caractère.
#[derive(Clone, Debug, PartialEq)]
pub struct Wild {
    /// BaseMovementForce, et ses multiplicateurs en l'air et pour freiner.
    pub force: f32,
    pub air: f32,
    pub turn: f32,
    /// Maxspeed_Running, _Walking et _Fly.
    pub run: f32,
    pub walk: f32,
    pub fly: f32,
    /// Monté : Maxspeed_Sprinting, et ce que vaut sa force au trot, au galop et pour sauter (ForceMultiply_Running,
    /// _Sprinting et _Jump).
    pub sprint: f32,
    pub canter: f32,
    pub gallop: f32,
    pub jump: f32,
    /// Maxspeed_Water, ForceMultiply_Water et WaterLinearDrag.
    pub swim: f32,
    pub stroke: f32,
    pub drag: f32,
    pub density: f32,
    pub scale: f32,
    /// AI_AutoJump, AIRetreatProb et AIJumpAttackProb.
    pub auto_jump: bool,
    pub retreat: f32,
    pub pounce: f32,
    /// AIType, en minuscules : rat, squirrel, deer...
    pub species: String,
    /// Il attaque le joueur, ou le fuit ; `calm` : seulement s'il a été blessé.
    pub hunts: bool,
    pub timid: bool,
    pub calm: bool,
}

impl Default for Wild {
    fn default() -> Self {
        Wild { force: 4465.0, air: 0.5, turn: 2.0, run: 15.0, walk: 7.0, fly: 40.0, sprint: 30.0, canter: 1.0, gallop: 0.5, jump: 7.0, swim: 22.0, stroke: 0.5, drag: 1.0, density: 0.5, scale: 1.0, auto_jump: false, retreat: 0.25, pounce: 0.45, species: String::new(), hunts: false, timid: false, calm: false }
    }
}

/// Comment vole un personnage ailé.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wings {
    pub always: bool,
    pub walks: bool,
}

/// Ce que la fiche dit de sa voix et de ses bruits.
#[derive(Clone, Debug, PartialEq)]
pub struct Timbre {
    /// SoundClass, ou RandomSoundClass s'il y en a plusieurs.
    pub classes: Vec<String>,
    /// DialogSoundClass : des cris enregistrés avec les dialogues.
    pub dialog: String,
    /// NextPainSound : répit entre deux plaintes.
    pub pain: f32,
    /// HUMAN, DOG, BIRD... et la fiche, en minuscules.
    pub kind: String,
    pub file: String,
    pub skin: Skin,
    /// NoHitDrums : ni tambour ni accent quand on le frappe.
    pub quiet: bool,
    pub scale: f32,
}

/// HitType : ce que rend un coup.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Skin {
    Flesh,
    Wood,
    /// BONE et STONE.
    Hard,
    Leaves,
}

impl Default for Timbre {
    fn default() -> Self {
        Timbre { classes: vec![], dialog: String::new(), pain: 0.0, kind: String::new(), file: String::new(), skin: Skin::Flesh, quiet: false, scale: 1.0 }
    }
}

/// Ce que la fiche dit du combat (valeurs par défaut de CharacterClass).
#[derive(Clone, Debug, PartialEq)]
pub struct Traits {
    pub health: f32,
    /// Points rendus à chaque pas, tant que la santé est sous 50.
    pub recharge: f32,
    /// Deux personnages de même équipe ne se blessent pas. Le joueur est de l'équipe 1.
    pub team: i32,
    /// IgnoreHits ; en jeu, aussi IngoreHitsUnlessTriggered tant que l'histoire ne l'a pas levé (Crowd::heed).
    pub untouchable: bool,
    pub no_damage: bool,
    pub no_death: bool,
    pub no_head_bonus: bool,
    pub no_block_stun: bool,
    /// AI_NoFireBurn : il ne prend pas feu ; AI_NoFireScare : il ne s'affole pas.
    pub fireproof: bool,
    pub fearless: bool,
    /// AIDelayFireProb, et première FocusDistance de la fiche : pour les sentinelles.
    pub nerve: f32,
    pub sight: f32,
    pub show_health: bool,
    pub hide_health: bool,
    /// TopHealthBar : sa santé s'affiche en haut de l'écran.
    pub top_health: bool,
    /// Distance à laquelle il attaque le joueur à vue ; None s'il faut le provoquer.
    pub attacks_within: Option<f32>,
    /// ItemSpawnType et ItemSpawnTypeDropRate : ce qu'il lâche en mourant.
    pub loot: Option<String>,
    pub loot_rate: f32,
    /// ItemDrop et ItemDrops : ce qu'il lâche toujours, une clé souvent.
    pub drops: Vec<String>,
    /// IgnoreTraps : piques et lames l'épargnent.
    pub nimble: bool,
    /// NoWeaponDrop : son arme disparaît avec lui.
    pub keeps_weapon: bool,
    /// Reform : ReformTime et ReformDistance d'un squelette qui se relève.
    pub reforms: Option<(f32, f32)>,
    /// ShadeDie : mort, il se dissipe.
    pub fades: bool,
    /// AIRollProb, AIRollStateProb et NoRolling : chance, toutes les deux secondes, de passer derrière le joueur en roulant.
    pub rolls: f32,
    /// Il ne court jamais.
    pub walks: bool,
    /// IgnoreWater, et IgnorePoison.
    pub dry: bool,
    /// WaterOnly : il ne quitte pas l'eau, et ne s'en prend qu'à qui s'y trouve (FocusInWater).
    pub aquatic: bool,
    /// IgnoreBoatCollision.
    pub wades: bool,
    /// Ridable : le joueur peut l'enfourcher.
    pub ridable: bool,
    /// DeathAnimation : sa chute, toujours la même.
    pub dies: Option<String>,
    pub immune: bool,
    /// HeadHitOnly : seuls les coups à la tête portent.
    pub head_only: bool,
    /// StartingHealthPercentage : part de santé au départ.
    pub start: f32,
    /// StatueAnimation : il garde cette pose tant qu'on n'approche pas.
    pub statue: Option<String>,
    /// ApolloPowers : la lumière du Soleil le protège.
    pub sunlit: bool,
    /// GodDeath : il meurt en dieu.
    pub divine: bool,
    /// BoneTextureScale : dieux, statues et géants ont des images plus fines.
    pub grain: f32,
    /// PotionType.STATIC : rien ne le déplace.
    pub rooted: bool,
    /// EndGiant : l'un des deux géants du dernier combat.
    pub colossal: bool,
    /// ActivePotions = FLY : ses ailes, s'il les a toujours ouvertes et s'il marche dès qu'il touche terre.
    pub winged: Option<Wings>,
    /// AISearchTime : combien de temps il cherche celui qu'il a perdu de vue.
    pub search: f32,
    /// Il a des plumes, et pas seulement le don de voler (Wings).
    pub feathered: bool,
    pub timbre: Timbre,
    /// NoCombatAreaMusic : ses combats ont leur propre musique.
    pub hushed: bool,
    pub wild: Wild,
}

impl Default for Traits {
    fn default() -> Self {
        Traits {
            health: 50.0,
            recharge: 0.0,
            team: 0,
            untouchable: false,
            no_damage: false,
            no_death: false,
            no_head_bonus: false,
            no_block_stun: false,
            fireproof: false,
            fearless: false,
            nerve: 0.5,
            sight: 70.0,
            show_health: false,
            hide_health: false,
            top_health: false,
            attacks_within: None,
            loot: None,
            loot_rate: 1.0,
            keeps_weapon: false,
            reforms: None,
            fades: false,
            rolls: 0.0,
            walks: false,
            dry: false,
            aquatic: false,
            wades: false,
            ridable: false,
            dies: None,
            immune: false,
            head_only: false,
            start: 1.0,
            statue: None,
            sunlit: false,
            divine: false,
            grain: 1.0,
            rooted: false,
            colossal: false,
            winged: None,
            search: 13.0,
            feathered: false,
            drops: vec![],
            nimble: false,
            timbre: Timbre::default(),
            hushed: false,
            wild: Wild::default(),
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct Character {
    pub traits: Traits,
    /// Ce que les déclencheurs changent.
    pub part: Part,
    /// HUMAN, GIANT, DOG... : détermine le dossier des apparences et des animations.
    pub kind: String,
    /// ActionsFromOwner.
    pub follows_owner: bool,
    /// Apparences possibles, relatives à Content/Skins/<type>, avec des « / ».
    /// Le jeu en tire une au hasard dans RandomSkins, sinon prend Skinfile.
    pub skins: Vec<String>,
    pub color: String,
    /// AnimationScale.
    pub scale: f32,
    /// AnimationScaleRandom.
    pub spread: f32,
    /// DefaultItems : classes d'objets portés.
    pub items: Vec<String>,
    /// BaseHands : l'arme qui fait partie du corps.
    pub hands: Option<String>,
    /// RandomItems à RandomItems4 : le jeu tire un objet dans chaque liste. Un nom vide : rien.
    pub choices: Vec<Vec<String>>,
    /// ItemBuys d'un marchand ; vide si ce n'en est pas un, ou s'il offre (FreeItemBuy : cadeaux de l'histoire).
    pub sells: Vec<Offer>,
    /// Ce qu'il offre au cours d'un dialogue (ItemBuys avec FreeItemBuy).
    pub gifts: Vec<Offer>,
    /// ArmorUpgradeBuy ou WeaponUpgradeBuy, et le niveau le plus haut vendu (...UpgradeMaxLevel).
    pub teaches: Option<(Line, u32)>,
    /// ResetOnReEnter : il reprend sa place et ses marchandises à chaque visite.
    pub resets: bool,
    /// Name, montré au-dessus de la boutique.
    pub name: String,
    /// Geste continu (ConstantUse) du personnage au repos.
    pub habit: Option<String>,
    /// RandomStatueAnimations : poses d'une statue, une par personnage.
    pub poses: Vec<String>,
}

fn invalid(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

/// Champs de Traits lus dans la fiche ou, à défaut, dans ses parents.
const TRAITS: [&str; 74] = [
    "AIRollProb", "AIRollStateProb", "NoRolling",
    "AISearchTime",
    "Wings",
    "NoCombatAreaMusic",    "SoundClass", "DialogSoundClass", "NextPainSound", "HitType", "NoHitDrums",
    "EndGiant",    "ActivePotions_AIState", "Fly_GroundWalk",    "ActionsFromOwner",
    "Ridable", "Maxspeed_Sprinting", "ForceMultiply_Running", "ForceMultiply_Sprinting", "ForceMultiply_Jump",
    "Maxspeed_Water", "ForceMultiply_Water", "WaterLinearDrag", "WaterOnly", "IgnoreBoatCollision", "DeathAnimation",
    "ActivePotions", "BoneTextureScale", "HeadHitOnly", "StartingHealthPercentage", "StatueAnimation", "ApolloPowers", "GodDeath",
    "Reform", "ReformTime", "ReformDistance", "ShadeDie", "NymphDie", "IgnoreWater", "IgnorePoison",
    "BaseMovementForce", "ForceMultiply_Air", "TurnMultiply", "Maxspeed_Running", "Maxspeed_Walking", "Maxspeed_Fly", "Density", "AI_AutoJump",
    "AIRetreatProb", "AIJumpAttackProb", "AIType",
    "IgnoreTraps", "ItemDrop",
    "AI_NoFireBurn", "AI_NoFireScare", "AIDelayFireProb", "FocusDistance", "BaseHands",
    "ItemSpawnType", "ItemSpawnTypeDropRate", "NoWeaponDrop",
    "Health", "HealthRecharge", "Team", "IgnoreHits", "IngoreHitsUnlessTriggered", "NoDamage", "NoDeath", "NoDeathUnlessTriggered",
    "NoExtraHeadDamage", "NoBlockStun", "DisplayHealth", "NeverDisplayHealth", "TopHealthBar",
];

/// Content, et le dossier Bonus qui le complète.
static OVERLAY: OnceLock<(PathBuf, PathBuf)> = OnceLock::new();

/// Désormais, `find` cherche d'abord dans `bonus` ce qu'on lui demande sous `content`.
pub fn overlay(content: &Path, bonus: PathBuf) {
    _ = OVERLAY.set((content.to_path_buf(), bonus));
}

/// Le dossier Bonus, s'il y en a un pour ce jeu.
pub fn bonus(content: &Path) -> Option<&'static Path> {
    OVERLAY.get().filter(|(c, _)| c == content).map(|(_, b)| b.as_path())
}

/// Le dossier Bonus en service, quel que soit le jeu.
pub fn overlaid() -> Option<&'static Path> {
    OVERLAY.get().map(|(_, b)| b.as_path())
}

/// Retrouve `relative` sous `root` sans tenir compte de la casse : le jeu vient de Windows.
/// Un fichier du dossier Bonus passe avant ; ses images y sont en PNG.
pub fn find(root: &Path, relative: &str) -> Option<PathBuf> {
    let extra = OVERLAY.get().and_then(|(content, bonus)| {
        let root = bonus.join(root.strip_prefix(content).ok()?);
        let picture = || search(&root, &format!("{}.png", relative.strip_suffix(".xnb")?));
        search(&root, relative).or_else(picture).filter(|p| p.is_file())
    });
    extra.or_else(|| search(root, relative))
}

fn search(root: &Path, relative: &str) -> Option<PathBuf> {
    relative.split(['\\', '/']).filter(|p| !p.is_empty()).try_fold(root.to_path_buf(), |dir, part| {
        if part == ".." {
            return None;
        }
        let exact = dir.join(part);
        if exact.exists() {
            return Some(exact);
        }
        fs::read_dir(&dir)
            .ok()?
            .flatten()
            .find(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(part))
            .map(|e| e.path())
    })
}

pub fn without_comments(xml: &str) -> String {
    let mut parts = xml.split("<!--");
    let mut out = parts.next().unwrap_or("").to_string();
    for part in parts {
        out.push_str(part.split_once("-->").map_or("", |(_, after)| after));
    }
    out
}

/// Texte du premier élément <tag> non vide.
fn element<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    let (_, rest) = xml.split_once(&format!("<{tag}>"))?;
    let value = rest.split_once('<')?.0.trim();
    (!value.is_empty()).then_some(value)
}

/// Les <string> de <RandomSkins>, ou None si la fiche n'en définit pas.
fn string_list(xml: &str, tag: &str) -> Option<Vec<String>> {
    let list = xml.split_once(&format!("<{tag}>"))?.1.split_once(&format!("</{tag}>"))?.0;
    let names = list.split("<string>").skip(1).filter_map(|s| s.split_once('<'));
    Some(names.map(|(name, _)| name.trim().replace('\\', "/")).collect())
}

/// ItemBuys : une recette se vend une fois, le reste sans limite quand Amount manque.
fn offers(xml: &str) -> Option<Vec<Offer>> {
    let list = xml.split_once("<ItemBuys>")?.1.split_once("</ItemBuys>")?.0;
    let offer = |block: &str| {
        let recipe = element(block, "Recipe") == Some("true");
        let amount = element(block, "Amount").and_then(|t| t.parse().ok()).filter(|n| *n > 0);
        Some(Offer { classfile: path(element(block, "Classfile")?), amount: if recipe { Some(1) } else { amount }, recipe })
    };
    Some(list.split("<ItemBuy>").skip(1).filter_map(offer).collect())
}

/// Animation des <GestureType> tenus en permanence à l'arrêt : le marchand à son établi.
fn constant_gesture(xml: &str) -> Option<String> {
    let gestures = xml.split("<GestureType>").skip(1).filter_map(|g| g.split_once("</GestureType>"));
    let held = gestures.map(|g| g.0).find(|g| element(g, "ConstantUse") == Some("true") && element(g, "Animation").is_some_and(|a| !a.starts_with("torso")))?;
    element(held, "Animation").map(str::to_string)
}

/// Distance d'attaque à vue d'une liste de CharacterAction. Les actions soumises à une condition
/// (déclencheur, zone, état de l'IA...) ne comptent pas.
fn attacks_within(xml: &str) -> Option<f32> {
    const GATES: [&str; 11] = [
        "<Is", "<In", "<Has", "<NoAttackers", "<MinHealth", "<MaxHealth", "<FocusState", "<FocusAIState", "<notAIState", "<Special", "<Probability",
    ];
    let attack = |b: &&str| {
        element(b, "Attack") == Some("true")
            && element(b, "AIType").is_some_and(|t| t.split_whitespace().any(|w| w == "PLAYER"))
            && !GATES.iter().any(|g| b.contains(g))
    };
    xml.split("<CharacterAction>").skip(1).filter_map(|b| b.split("</CharacterAction>").next()).filter(attack).map(|b| element(b, "FocusDistance").and_then(|d| d.parse().ok()).unwrap_or(0.0)).reduce(f32::max)
}

/// AIType de la fiche, hors des listes où ce mot désigne quelqu'un d'autre.
fn species(xml: &str) -> Option<String> {
    let mut own = xml.to_string();
    for list in ["CharacterActions", "Dialogs", "StateBehavoirs", "Gestures"] {
        let (open, close) = (format!("<{list}>"), format!("</{list}>"));
        while let Some((before, rest)) = own.split_once(&open) {
            own = format!("{before}{}", rest.split_once(&close).map_or("", |r| r.1));
        }
    }
    element(&own, "AIType").map(str::to_string)
}

/// StateBehavoir à ForceWalk, sans condition ni but : il marche toujours.
fn walks(xml: &str) -> bool {
    let plain = |b: &&str| !b.contains("<Is") && !b.contains("<GoTo") && !b.contains("<AIState");
    xml.split("<StateBehavoir>").skip(1).filter_map(|b| b.split("</StateBehavoir>").next()).filter(plain).any(|b| element(b, "ForceWalk") == Some("true"))
}

/// Le joueur l'effraie-t-il ? Some(true) s'il faut d'abord l'attaquer (IsAttacker).
fn scared(xml: &str) -> Option<bool> {
    let fears = |b: &&str| element(b, "Scared") == Some("true") && element(b, "AIType").is_some_and(|t| t.split_whitespace().any(|w| w == "PLAYER"));
    xml.split("<CharacterAction>").skip(1).filter(fears).map(|b| element(b, "IsAttacker") == Some("true")).reduce(|a, b| a && b)
}

/// Charge une fiche et ses parents (BaseFile) : la valeur de l'enfant l'emporte.
pub fn load(characters: &Path, name: &str) -> io::Result<Character> {
    let (mut skinfile, mut color, mut next) = (None, None, Some(name.to_string()));
    let (mut random, mut kind, mut scale, mut items) = (None, None, None, None);
    let mut fields: Vec<(&str, Option<String>)> = TRAITS.iter().map(|&t| (t, None)).collect();
    let mut choices: [Option<Vec<String>>; 4] = Default::default();
    let (mut sells, mut display, mut habit, mut free) = (None, None, None, None);
    let (mut teaches, mut resets, mut poses) = (None, None, None);
    let (mut attacks, mut drops, mut walks) = (None, None, false);
    let (mut fears, mut spread, mut voices) = (None, None, None);
    let (mut part, mut silent) = (Part::default(), false);
    for _ in 0..16 {
        let Some(current) = next.take() else { break };
        let path = find(characters, &format!("{current}.xml"))
            .ok_or_else(|| invalid(format!("fiche introuvable : {current}")))?;
        let xml = without_comments(&fs::read_to_string(path)?);
        skinfile = skinfile.or_else(|| element(&xml, "Skinfile").map(|s| s.replace('\\', "/")));
        color = color.or_else(|| element(&xml, "CharacterColor").map(str::to_string));
        random = random.or_else(|| string_list(&xml, "RandomSkins"));
        voices = voices.or_else(|| string_list(&xml, "RandomSoundClass"));
        items = items.or_else(|| string_list(&xml, "DefaultItems"));
        for (list, tag) in choices.iter_mut().zip(["RandomItems", "RandomItems2", "RandomItems3", "RandomItems4"]) {
            *list = list.take().or_else(|| string_list(&xml, tag));
        }
        teaches = teaches.or_else(|| {
            let line = |line, buy: &str, most: &str, default| {
                (element(&xml, buy) == Some("true")).then(|| (line, element(&xml, most).and_then(|t| t.parse().ok()).unwrap_or(default)))
            };
            line(Line::Armor, "ArmorUpgradeBuy", "ArmorUpgradeMaxLevel", 8).or_else(|| line(Line::Skill, "WeaponUpgradeBuy", "WeaponUpgradeMaxLevel", 4))
        });
        resets = resets.or_else(|| element(&xml, "ResetOnReEnter").map(|t| t == "true"));
        poses = poses.or_else(|| string_list(&xml, "RandomStatueAnimations"));
        walks |= self::walks(&xml);
        drops = drops.or_else(|| string_list(&xml, "ItemDrops"));
        sells = sells.or_else(|| offers(&xml));
        display = display.or_else(|| element(&xml, "Name").map(str::to_string));
        free = free.or_else(|| element(&xml, "FreeItemBuy").map(|t| t == "true"));
        habit = habit.or_else(|| constant_gesture(&xml));
        fears = fears.into_iter().chain(scared(&xml)).reduce(|a: bool, b| a && b);
        spread = spread.or_else(|| element(&xml, "AnimationScaleRandom").and_then(|s| s.parse().ok()));
        kind = kind.or_else(|| element(&xml, "Type").map(str::to_string));
        scale = scale.or_else(|| element(&xml, "AnimationScale").and_then(|s| s.parse().ok()));
        for (tag, value) in fields.iter_mut().filter(|f| f.1.is_none()) {
            // AIType : le sien, pas celui que vise une de ses actions.
            *value = if *tag == "AIType" { species(&xml) } else { element(&xml, tag).map(str::to_string) };
        }
        // Les actions de BaseActions s'ajoutent à celles de la fiche.
        let base = element(&xml, "BaseActions").and_then(|b| find(characters, &format!("{b}.xml"))).and_then(|p| fs::read_to_string(p).ok());
        let (mut own, mut gazes, mut crimes) = (Vec::new(), Vec::new(), Vec::new());
        for xml in [base.as_deref(), Some(xml.as_str())].into_iter().flatten() {
            if let Ok(doc) = Document::parse(xml.trim_start_matches('\u{feff}')) {
                part.fights.extend(Fight::list(doc.root_element()));
                part.follows.extend(Follow::list(doc.root_element()));
                own.extend(Feud::list(doc.root_element()));
                gazes.extend(Gaze::list(doc.root_element()));
                crimes.extend(Crime::list(doc.root_element()));
            }
        }
        // BaseDialog et BaseBehavoir : dialogues et buts pris à une autre fiche.
        for base in ["BaseDialog", "BaseBehavoir"].iter().filter_map(|b| element(&xml, b)) {
            let lent = find(characters, &format!("{base}.xml")).and_then(|p| fs::read_to_string(p).ok()).map(|x| without_comments(&x));
            if let Some(Ok(doc)) = lent.as_deref().map(|x| Document::parse(x.trim_start_matches('\u{feff}'))) {
                part.borrow(doc.root_element());
            }
        }
        // Celles des parents viennent avant celles de l'enfant.
        part.feuds.splice(0..0, own);
        part.gazes.splice(0..0, gazes);
        part.crimes.splice(0..0, crimes);
        // Classes.cs : sans parent, BaseGestures remplace les siens.
        let lent = element(&xml, "BaseGestures").filter(|_| element(&xml, "BaseFile").is_none());
        let lent = lent.and_then(|b| Some((b.to_string(), without_comments(&fs::read_to_string(find(characters, &format!("{b}.xml"))?).ok()?))));
        let (source, speech) = lent.as_ref().map_or((current.as_str(), &xml), |(b, x)| (b.as_str(), x));
        if let Some(Ok(doc)) = (!silent).then(|| Document::parse(speech.trim_start_matches('\u{feff}'))) {
            part.lines.splice(0..0, chatter::Line::list(doc.root_element(), source));
        }
        silent |= element(&xml, "NoBaseGestures") == Some("true");
        part.voices = Some(part.voices).filter(|v| *v > 0).or_else(|| element(speech, "VoiceAmount")?.parse().ok()).unwrap_or(0);
        if let Ok(doc) = Document::parse(xml.trim_start_matches('\u{feff}')) {
            part.merge(doc.root_element());
        }
        let base = base.and_then(|xml| attacks_within(&without_comments(&xml)));
        attacks = attacks.into_iter().chain(attacks_within(&xml)).chain(base).reduce(f32::max);
        next = element(&xml, "BaseFile").map(str::to_string);
    }
    if next.is_some() {
        return Err(invalid(format!("chaîne BaseFile trop longue ou circulaire : {name}")));
    }
    // CFunc : "Green" quand aucune fiche ne précise la couleur.
    let skins = match random {
        Some(list) if list.iter().any(|n| !n.is_empty()) => list.into_iter().filter(|n| !n.is_empty()).collect(),
        _ => skinfile.into_iter().collect(),
    };
    let field = |tag: &str| fields.iter().find(|f| f.0 == tag).and_then(|f| f.1.as_deref());
    let flag = |tag| field(tag) == Some("true");
    let number = |tag| field(tag).and_then(|v| v.parse::<f32>().ok());
    let plain = Wild::default();
    let wild = Wild {
        force: number("BaseMovementForce").unwrap_or(plain.force),
        // Classes.cs : qui saute de soi-même se dirige mieux en l'air.
        air: number("ForceMultiply_Air").filter(|a| *a >= 1.0).unwrap_or(if flag("AI_AutoJump") { 2.0 } else { plain.air }),
        turn: number("TurnMultiply").unwrap_or(plain.turn),
        run: number("Maxspeed_Running").unwrap_or(plain.run),
        walk: number("Maxspeed_Walking").unwrap_or(plain.walk),
        fly: number("Maxspeed_Fly").unwrap_or(plain.fly),
        sprint: number("Maxspeed_Sprinting").unwrap_or(plain.sprint),
        canter: number("ForceMultiply_Running").unwrap_or(plain.canter),
        gallop: number("ForceMultiply_Sprinting").unwrap_or(plain.gallop),
        jump: number("ForceMultiply_Jump").unwrap_or(plain.jump),
        swim: number("Maxspeed_Water").unwrap_or(plain.swim),
        stroke: number("ForceMultiply_Water").unwrap_or(plain.stroke),
        drag: number("WaterLinearDrag").unwrap_or(plain.drag),
        density: number("Density").unwrap_or(plain.density),
        scale: scale.unwrap_or(1.0),
        auto_jump: flag("AI_AutoJump"),
        retreat: number("AIRetreatProb").unwrap_or(plain.retreat),
        pounce: number("AIJumpAttackProb").unwrap_or(plain.pounce),
        species: field("AIType").unwrap_or("").to_lowercase(),
        hunts: attacks.is_some() || !part.fights.is_empty(),
        timid: fears.is_some(),
        calm: fears == Some(true),
    };
    let traits = Traits {
        wild,
        health: number("Health").unwrap_or(50.0),
        recharge: number("HealthRecharge").unwrap_or(0.0),
        team: number("Team").unwrap_or(0.0) as i32,
        untouchable: flag("IgnoreHits"),
        no_damage: flag("NoDamage"),
        no_death: flag("NoDeath"),
        no_head_bonus: flag("NoExtraHeadDamage"),
        no_block_stun: flag("NoBlockStun"),
        fireproof: flag("AI_NoFireBurn"),
        fearless: flag("AI_NoFireScare"),
        nerve: number("AIDelayFireProb").unwrap_or(0.5),
        sight: number("FocusDistance").unwrap_or(70.0),
        show_health: flag("DisplayHealth"),
        top_health: flag("TopHealthBar"),
        hide_health: flag("NeverDisplayHealth") || flag("TopHealthBar"),
        attacks_within: attacks,
        loot: field("ItemSpawnType").map(str::to_string),
        loot_rate: number("ItemSpawnTypeDropRate").unwrap_or(1.0),
        keeps_weapon: flag("NoWeaponDrop"),
        drops: field("ItemDrop").filter(|d| !d.is_empty()).map(str::to_string).into_iter().chain(drops.unwrap_or_default()).collect(),
        reforms: flag("Reform").then(|| (number("ReformTime").unwrap_or(7.5), number("ReformDistance").unwrap_or(0.0))),
        fades: flag("ShadeDie") || flag("NymphDie"),
        rolls: if flag("NoRolling") { 0.0 } else { number("AIRollStateProb").filter(|p| *p != 0.0).or(number("AIRollProb")).unwrap_or(0.0) },
        walks,
        dry: flag("IgnoreWater"),
        aquatic: flag("WaterOnly") || kind.as_deref() == Some("FISH"),
        wades: flag("IgnoreBoatCollision"),
        ridable: flag("Ridable"),
        dies: field("DeathAnimation").filter(|d| !d.is_empty()).map(str::to_string),
        immune: flag("IgnorePoison"),
        head_only: flag("HeadHitOnly"),
        start: number("StartingHealthPercentage").unwrap_or(1.0),
        statue: field("StatueAnimation").map(str::to_string),
        sunlit: flag("ApolloPowers"),
        divine: flag("GodDeath"),
        winged: field("ActivePotions").filter(|p| p.contains("FLY") && !flag("ApolloPowers")).map(|_| Wings { always: field("ActivePotions_AIState").is_none(), walks: flag("Fly_GroundWalk") }),
        search: number("AISearchTime").unwrap_or(13.0),
        feathered: flag("Wings"),
        colossal: flag("EndGiant"),
        rooted: field("ActivePotions").is_some_and(|p| p.contains("STATIC")),
        grain: number("BoneTextureScale").unwrap_or(1.0),
        nimble: flag("IgnoreTraps"),
        hushed: flag("NoCombatAreaMusic"),
        timbre: Timbre {
            classes: voices.filter(|v: &Vec<String>| v.iter().any(|n| !n.is_empty())).unwrap_or_else(|| field("SoundClass").map(str::to_string).into_iter().collect()).into_iter().filter(|n| !n.is_empty()).collect(),
            dialog: field("DialogSoundClass").unwrap_or("").to_string(),
            pain: number("NextPainSound").unwrap_or(0.0),
            kind: kind.clone().unwrap_or_else(|| "HUMAN".to_string()),
            file: name.to_lowercase(),
            skin: match field("HitType") {
                Some("WOOD") => Skin::Wood,
                Some("BONE" | "STONE") => Skin::Hard,
                Some("LEAVES") => Skin::Leaves,
                _ => Skin::Flesh,
            },
            quiet: flag("NoHitDrums"),
            scale: scale.unwrap_or(1.0),
        },
    };
    Ok(Character {
        traits,
        part,
        follows_owner: flag("ActionsFromOwner"),
        kind: kind.unwrap_or_else(|| "HUMAN".to_string()),
        skins,
        color: color.unwrap_or_else(|| "Green".to_string()),
        scale: scale.unwrap_or(1.0),
        spread: spread.unwrap_or(0.0),
        items: items.unwrap_or_default().into_iter().filter(|n| !n.is_empty()).collect(),
        hands: field("BaseHands").map(str::to_string),
        gifts: sells.clone().filter(|_| free == Some(true)).unwrap_or_default(),
        sells: sells.filter(|_| free != Some(true)).unwrap_or_default(),
        teaches,
        resets: resets == Some(true),
        name: display.unwrap_or_else(|| name.to_string()),
        habit,
        poses: poses.unwrap_or_default(),
        choices: choices.into_iter().flatten().filter(|l| !l.is_empty()).collect(),
    })
}

/// Couleur d'un nom dans la section PlayerColors de Colors.xml.
/// Accepte les composantes R, G, B ou la valeur XNA PackedValue (R en poids faible).
pub fn player_color(xml: &str, name: &str) -> Option<[u8; 3]> {
    let section = xml.split_once("<PlayerColors>")?.1.split("</PlayerColors>").next()?;
    let block = section.split("</ColorSetting>").find(|b| element(b, "Name") == Some(name))?;
    let channel = |tag| element(block, tag)?.parse::<u8>().ok();
    match (channel("R"), channel("G"), channel("B")) {
        (Some(r), Some(g), Some(b)) => Some([r, g, b]),
        _ => {
            let [r, g, b, _] = element(block, "PackedValue")?.parse::<u32>().ok()?.to_le_bytes();
            Some([r, g, b])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heritage_et_casse() {
        let dir = std::env::temp_dir().join(format!("xnb2png-fiches-{}", std::process::id()));
        fs::create_dir_all(dir.join("Zone")).unwrap();
        fs::write(dir.join("Zone/base.xml"), "<C><Skinfile>a\\b</Skinfile><CharacterColor>Red</CharacterColor></C>").unwrap();
        fs::write(dir.join("fils.xml"), "<C><!-- <Skinfile>non</Skinfile> --><BaseFile>zone\\Base</BaseFile><CharacterColor>Blue</CharacterColor></C>").unwrap();
        let c = load(&dir, "fils").unwrap();
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(c, Character { traits: Traits { timbre: Timbre { kind: "HUMAN".into(), file: "fils".into(), ..Timbre::default() }, ..Traits::default() }, part: Part::default(), follows_owner: false, kind: "HUMAN".into(), skins: vec!["a/b".into()], color: "Blue".into(), scale: 1.0, spread: 0.0, items: vec![], hands: None, choices: vec![], sells: vec![], gifts: vec![], teaches: None, resets: false, name: "fils".into(), habit: None, poses: vec![] });
    }

    #[test]
    fn sorte_et_cible() {
        let action = "<CharacterActions><CharacterAction><AIType>PLAYER</AIType></CharacterAction></CharacterActions>";
        assert_eq!(species(&format!("<C>{action}<AIType>DOG</AIType></C>")).as_deref(), Some("DOG"));
        assert_eq!(species(&format!("<C>{action}</C>")), None);
    }

    #[test]
    fn attaque_a_vue() {
        let action = |gate: &str| format!("<CharacterAction><AIType>PLAYER NPC</AIType>{gate}<FocusDistance>30</FocusDistance><Attack>true</Attack></CharacterAction>");
        assert_eq!(attacks_within(&action("")), Some(30.0));
        assert_eq!(attacks_within(&action("<IsTriggered>fight</IsTriggered>")), None);
        assert_eq!(attacks_within("<CharacterAction><AIType>PLAYER</AIType></CharacterAction>"), None);
        // Les conditions d'un dialogue qui suit ne regardent pas l'attaque.
        assert_eq!(attacks_within(&(action("") + "<DialogType><IsTriggered>fight</IsTriggered></DialogType>")), Some(30.0));
    }

    #[test]
    fn couleurs() {
        let xml = "<PlayerColors><ColorSetting><Name>Red</Name><Color><PackedValue>4278200490</PackedValue></Color></ColorSetting></PlayerColors>";
        assert_eq!(player_color(xml, "Red"), Some([170, 40, 0]));
        assert_eq!(player_color(xml, "Blue"), None);
    }
}
