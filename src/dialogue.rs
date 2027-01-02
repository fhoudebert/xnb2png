//! Conversations du dossier Dialog (DialoguePipeline.Dialogue) : des branches de répliques, reliées par des
//! carrefours où le joueur choisit la suite. Un carrefour inconnu (DLG_END, DLG_NULL) clôt la conversation.
use crate::character::{find, overlaid};
use crate::langue::tr;
use crate::xnb::{self, bad, Reader};
use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// SpeechLine.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// CharacterID : 0 celui qui parle, 1 le joueur, 2 et plus ses compagnons (OtherCharacterIDs).
    pub who: usize,
    pub text: String,
    /// SoundSource, sinon le nom du fichier et celui de la réplique : repères possibles dans la banque des voix.
    pub sounds: Vec<String>,
    /// Durée fixée, en secondes ; 0 : selon la longueur du texte.
    pub duration: f32,
    /// Geste, sa première image, puis celui qui le prolonge.
    pub animation: String,
    pub start: usize,
    pub then: String,
    /// PrintOutSpeed.
    pub speed: f32,
    pub command: String,
}

/// DialogueBranch.
#[derive(Clone, Debug, PartialEq)]
pub struct Branch {
    pub lines: Vec<String>,
    pub hub: String,
    /// Ce qu'affiche le choix qui y mène ; vide, il n'y a rien à choisir.
    pub preview: String,
    pub consequences: Vec<(String, String)>,
    pub preconditions: Vec<(String, String)>,
}

#[derive(Clone, Debug, Default)]
pub struct Dialogue {
    pub lines: HashMap<String, Line>,
    pub branches: HashMap<String, Branch>,
    /// Carrefours : position de chaque choix sur la roue (BranchPosition) et branche.
    pub hubs: HashMap<String, Vec<(i32, String)>>,
    pub start: String,
}

/// Objet de type référence : son type d'abord, 0 pour null.
fn some(r: &mut Reader) -> io::Result<bool> {
    Ok(r.varint()? != 0)
}

fn string(r: &mut Reader) -> io::Result<String> {
    if some(r)? { r.string() } else { Ok(String::new()) }
}

fn count(r: &mut Reader) -> io::Result<usize> {
    usize::try_from(r.i32()?).map_err(|_| bad("nombre négatif"))
}

fn list(r: &mut Reader) -> io::Result<Vec<String>> {
    let n = if some(r)? { count(r)? } else { 0 };
    (0..n).map(|_| string(r)).collect()
}

fn pairs(r: &mut Reader) -> io::Result<Vec<(String, String)>> {
    let n = if some(r)? { count(r)? } else { 0 };
    (0..n).map(|_| Ok((string(r)?, string(r)?))).collect()
}

/// Dictionnaire dont les valeurs sont des objets, que lit `value`.
fn table<T>(r: &mut Reader, value: impl Fn(&mut Reader) -> io::Result<T>) -> io::Result<HashMap<String, T>> {
    let n = if some(r)? { count(r)? } else { 0 };
    let mut out = HashMap::new();
    for _ in 0..n {
        let key = string(r)?;
        if some(r)? {
            out.insert(key, value(r)?);
        }
    }
    Ok(out)
}

pub fn read(file: &[u8]) -> io::Result<Dialogue> {
    let (readers, body) = xnb::open(file)?;
    if !readers.first().is_some_and(|n| n.contains("DialoguePipeline.Dialogue,")) {
        return Err(bad("pas une conversation"));
    }
    parse(&body)
}

fn parse(body: &[u8]) -> io::Result<Dialogue> {
    let mut r = Reader { data: body };
    some(&mut r)?;
    let lines = table(&mut r, |r| {
        string(r)?;
        let who = count(r)?;
        let text = string(r)?;
        let sound = string(r)?;
        let duration = (r.i64()? as f64 / 1e7) as f32;
        let (animation, command, start, then) = (string(r)?, string(r)?, count(r)?, string(r)?);
        let (_transition, speed) = (r.f64()?, r.f64()? as f32);
        Ok(Line { who, sounds: vec![sound], text, duration, animation, start, then, speed, command })
    })?;
    let branches = table(&mut r, |r| {
        string(r)?;
        Ok(Branch { lines: list(r)?, hub: string(r)?, consequences: pairs(r)?, preconditions: pairs(r)?, preview: string(r)? })
    })?;
    let hubs = table(&mut r, |r| {
        string(r)?;
        let n = if some(r)? { count(r)? } else { 0 };
        let choices = (0..n).map(|_| Ok((r.i32()?, string(r)?))).collect::<io::Result<Vec<_>>>()?;
        list(r)?; // InvestigateTopics
        Ok(choices)
    })?;
    let start = string(&mut r)?;
    string(&mut r)?; // VoiceType
    if !r.data.is_empty() {
        return Err(bad(format!("{} octet(s) non lus", r.data.len())));
    }
    Ok(Dialogue { lines, branches, hubs, start })
}

/// Le dossier Dialog, à côté de Content comme dans le jeu, ou dedans.
pub fn folder(content: &Path) -> Option<PathBuf> {
    let beside = content.parent().map(|p| if p.as_os_str().is_empty() { Path::new(".") } else { p });
    [beside, Some(content)].into_iter().flatten().find_map(|p| find(p, "Dialog"))
}

/// Nos conversations, en clair :
///
///     = accueil               une branche ; la première ouvre la conversation
///     0 Halt! | Halte !       une réplique, et qui la dit (CharacterID)
///     + gardes-payés          un déclencheur, une fois la branche dite
///     > Pay | Payer -> payer  un choix, et la branche où il mène
fn script(text: &str) -> Dialogue {
    let speak = |t: &str| tr(t).trim().to_string();
    let mut talk = Dialogue::default();
    let mut previews = Vec::new();
    let mut name = String::new();
    for (i, line) in text.lines().enumerate().filter(|(_, l)| !l.trim().is_empty() && !l.starts_with('#')) {
        let (mark, rest) = line.split_once(' ').unwrap_or((line, ""));
        if mark == "=" {
            name = rest.trim().to_string();
            if talk.start.is_empty() {
                talk.start.clone_from(&name);
            }
            let end = Branch { lines: vec![], hub: "DLG_END".to_string(), preview: String::new(), consequences: vec![], preconditions: vec![] };
            talk.branches.insert(name.clone(), end);
            continue;
        }
        let Some(branch) = talk.branches.get_mut(&name) else { continue };
        match mark {
            "+" => branch.consequences.push((format!("trigger {}", rest.trim()), String::new())),
            ">" => {
                let Some((text, to)) = rest.rsplit_once("->") else { continue };
                branch.hub = format!("hub-{name}");
                let list = talk.hubs.entry(branch.hub.clone()).or_default();
                list.push((list.len() as i32, to.trim().to_string()));
                previews.push((to.trim().to_string(), speak(text)));
            }
            _ => {
                branch.lines.push(i.to_string());
                let line = Line { who: mark.parse().unwrap_or(0), sounds: vec![], text: speak(rest), duration: 0.0, animation: String::new(), start: 0, then: String::new(), speed: 0.8, command: String::new() };
                talk.lines.insert(i.to_string(), line);
            }
        }
    }
    for (to, text) in previews {
        talk.branches.get_mut(&to).into_iter().for_each(|b| b.preview.clone_from(&text));
    }
    talk
}

/// Une conversation, d'après le champ Dialog d'une fiche. « bonus/… » : l'une des nôtres, dans Bonus/Dialog.
pub fn load(folder: &Path, name: &str) -> Option<Dialogue> {
    if let Some(ours) = name.strip_prefix("bonus/") {
        return fs::read_to_string(overlaid()?.join(format!("Dialog/{ours}.txt"))).ok().map(|t| script(&t));
    }
    let path = find(folder, &format!("{name}.xnb"))?;
    let data = fs::read(&path).ok()?;
    let mut dialogue = read(&data).map_err(|e| eprintln!("{} : {e}", path.display())).ok()?;
    let file = path.file_stem()?.to_string_lossy();
    for (key, line) in &mut dialogue.lines {
        // Le temps d'écrire une réplique vient de son texte français.
        line.text = tr(&line.text).to_string();
        line.sounds.retain(|s| !s.is_empty());
        line.sounds.extend([format!("{file}-{key}"), format!("{file}_{key}"), format!("{file}-{key}").to_lowercase(), format!("{file}_{key}").to_lowercase()]);
    }
    Some(dialogue)
}

impl Dialogue {
    /// Tous les gestes qu'elle demande.
    pub fn gestures(&self) -> impl Iterator<Item = &str> {
        self.lines.values().flat_map(|l| [l.animation.as_str(), l.then.as_str()]).filter(|a| !a.is_empty())
    }
}

/// Lettres par seconde. DialoguePlayer n'est pas fourni : cette allure et la pause qui suit sont un choix.
const LETTERS: f32 = 32.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum State {
    Speaking,
    /// Le joueur choisit parmi `choices`.
    Choosing,
    /// ITEMBUY et ITEMSELL : la boutique, ou les cadeaux, prennent la main.
    Trading,
    Selling,
    Over,
}

/// Une conversation en cours.
pub struct Chat {
    dialogue: Dialogue,
    lines: Vec<Line>,
    at: usize,
    /// Temps passé sur la réplique.
    time: f32,
    hub: String,
    pub state: State,
    /// Branche et texte de chaque choix.
    pub choices: Vec<(String, String)>,
    pub chosen: usize,
    /// Mots que répliques et choix déclenchent (commande « trigger »).
    pub words: Vec<String>,
    /// Une réplique vient de commencer.
    pub fresh: bool,
    /// Sa voix dure encore : on attend qu'elle finisse.
    pub voiced: bool,
}

impl Chat {
    /// `start` : StartingBranch de la fiche. `random` : RandomBranch, et un tirage.
    pub fn new(dialogue: Dialogue, start: Option<&str>, random: Option<usize>) -> Chat {
        let mut names: Vec<&String> = dialogue.branches.iter().filter(|(_, b)| !b.lines.is_empty()).map(|(k, _)| k).collect();
        names.sort();
        let drawn = random.and_then(|n| names.get(n % names.len().max(1)).copied());
        let known = |name: &&str| dialogue.branches.contains_key(*name);
        let first = drawn.map(String::as_str).or(start.filter(known)).or(Some(dialogue.start.as_str()).filter(known)).or(names.first().map(|n| n.as_str()));
        let first = first.unwrap_or_default().to_string();
        let mut chat = Chat { dialogue, lines: vec![], at: 0, time: 0.0, hub: String::new(), state: State::Over, choices: vec![], chosen: 0, words: vec![], fresh: false, voiced: false };
        chat.follow(first);
        chat
    }

    /// Joue une branche ; sans réplique, passe à la suivante.
    fn follow(&mut self, mut name: String) {
        self.choices.clear();
        for _ in 0..32 {
            let Some(branch) = self.dialogue.branches.get(&name) else { break };
            self.words.extend(branch.consequences.iter().filter_map(|(c, _)| trigger(c)));
            // Certaines branches citent des répliques coupées au montage.
            self.lines = branch.lines.iter().filter_map(|l| self.dialogue.lines.get(l)).cloned().collect();
            (self.hub, self.at, self.time) = (branch.hub.clone(), 0, 0.0);
            if !self.lines.is_empty() {
                (self.state, self.fresh) = (State::Speaking, true);
                self.words.extend(trigger(&self.lines[0].command));
                return;
            }
            match self.branch_off() {
                Some(next) => name = next,
                None => return,
            }
        }
        self.state = State::Over;
    }

    /// Fin de branche : la suivante s'il n'y a rien à choisir, sinon None et le nouvel état.
    fn branch_off(&mut self) -> Option<String> {
        self.state = match self.hub.as_str() {
            "ITEMBUY" => State::Trading,
            "ITEMSELL" => State::Selling,
            _ => State::Over,
        };
        if self.state != State::Over {
            return None;
        }
        self.cross()
    }

    /// Ce qui suit le carrefour où l'on est.
    fn cross(&mut self) -> Option<String> {
        self.state = State::Over;
        let mut ways = self.dialogue.hubs.get(&self.hub)?.clone();
        ways.sort();
        let text = |b: &String| self.dialogue.branches.get(b).map(|b| b.preview.trim().to_string()).unwrap_or_default();
        let named: Vec<(String, String)> = ways.iter().map(|(_, b)| (b.clone(), text(b))).filter(|(_, t)| !t.is_empty()).collect();
        if named.is_empty() {
            return ways.into_iter().next().map(|w| w.1);
        }
        (self.choices, self.chosen, self.state) = (named, 0, State::Choosing);
        None
    }

    /// Temps d'écriture de la réplique en cours.
    fn writing(line: &Line) -> f32 {
        line.text.chars().count() as f32 / (LETTERS * if line.speed > 0.0 { line.speed / 0.8 } else { 1.0 })
    }

    pub fn step(&mut self, dt: f32) {
        if self.state != State::Speaking {
            return;
        }
        self.time += dt;
        let line = &self.lines[self.at];
        let total = if line.duration > 0.0 { line.duration } else { Self::writing(line) + 1.0 + line.text.len() as f32 * 0.025 };
        if self.time > total && !self.voiced {
            self.turn_page();
        }
    }

    fn turn_page(&mut self) {
        (self.at, self.time) = (self.at + 1, 0.0);
        if let Some(line) = self.lines.get(self.at) {
            self.fresh = true;
            self.words.extend(trigger(&line.command));
        } else if let Some(next) = self.branch_off() {
            self.follow(next);
        }
    }

    /// Le joueur presse la touche : la réplique s'écrit d'un coup, puis laisse place à la suivante ; un choix est validé.
    pub fn press(&mut self) {
        match self.state {
            State::Speaking => {
                let whole = Self::writing(&self.lines[self.at]);
                if self.time < whole {
                    self.time = whole;
                } else {
                    self.turn_page();
                }
            }
            State::Choosing => {
                let name = self.choices[self.chosen].0.clone();
                self.follow(name);
            }
            _ => {}
        }
    }

    /// Passe toutes les répliques, jusqu'au prochain choix ou à la boutique.
    pub fn skip(&mut self) {
        // Une boucle dans le fichier ne doit pas nous retenir.
        for _ in 0..200 {
            if self.state != State::Speaking {
                return;
            }
            self.turn_page();
        }
        self.state = State::Over;
    }

    pub fn select(&mut self, by: i32) {
        if self.state == State::Choosing {
            self.chosen = (self.chosen as i32 + by).rem_euclid(self.choices.len() as i32) as usize;
        }
    }

    /// La boutique est refermée.
    pub fn resume(&mut self) {
        if let Some(next) = self.cross() {
            self.follow(next);
        }
    }

    /// Les répliques de la branche déjà dites, et le début de celle en cours.
    pub fn spoken(&self) -> Vec<&str> {
        let Some(line) = self.line() else { return vec![] };
        let said = self.lines[..self.at].iter().filter(|l| l.who == line.who).map(|l| l.text.as_str());
        let part = self.time / Self::writing(line).max(0.01);
        let letters = (line.text.chars().count() as f32 * part) as usize;
        let end = line.text.char_indices().nth(letters).map_or(line.text.len(), |(i, _)| i);
        // Deux répliques au plus restent au-dessus.
        let mut all: Vec<&str> = said.filter(|t| !t.is_empty()).collect();
        all.drain(..all.len().saturating_sub(2));
        all.extend(Some(&line.text[..end]).filter(|t| !t.is_empty()));
        all
    }

    pub fn line(&self) -> Option<&Line> {
        self.lines.get(self.at).filter(|_| self.state == State::Speaking)
    }

    /// Geste du moment : `length` donne la durée d'une animation.
    pub fn gesture(&self, length: impl Fn(&str) -> f32) -> Option<&str> {
        let line = self.line()?;
        let second = !line.then.is_empty() && self.time > length(&line.animation);
        // TalkingAnimations : sans geste, « torso-talk-neutral ».
        Some(if second { line.then.as_str() } else if line.animation.is_empty() { "torso-talk-neutral" } else { line.animation.as_str() })
    }
}

/// Commande de console « trigger mot ».
fn trigger(command: &str) -> Option<String> {
    command.strip_prefix("trigger ").map(|w| w.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str, command: &str) -> Line {
        Line { who: 0, sounds: vec![], text: text.into(), duration: 0.0, animation: "a".into(), start: 0, then: "b".into(), speed: 0.8, command: command.into() }
    }

    fn sample() -> Dialogue {
        let branch = |lines: &[&str], hub: &str, preview: &str, cost: &str| Branch {
            lines: lines.iter().map(|l| l.to_string()).collect(),
            hub: hub.into(),
            preview: preview.into(),
            consequences: if cost.is_empty() { vec![] } else { vec![(cost.to_string(), String::new())] },
            preconditions: vec![],
        };
        Dialogue {
            lines: [("1", line("Halte !", "")), ("2", line("Payez.", "trigger halte")), ("3", line("Bien.", ""))].map(|(k, l)| (k.to_string(), l)).into(),
            branches: [
                ("debut", branch(&["1", "perdue", "2"], "choix", "", "")),
                ("payer", branch(&["3"], "ITEMBUY", "Payer", "")),
                ("fuir", branch(&[], "DLG_END", "Fuir", "trigger fuite")),
                ("adieu", branch(&[], "DLG_END", "", "")),
            ]
            .map(|(k, b)| (k.to_string(), b))
            .into(),
            hubs: [("choix", vec![(1, "fuir".to_string()), (0, "payer".to_string())]), ("ITEMBUY", vec![(0, "adieu".to_string())])].map(|(k, h)| (k.to_string(), h)).into(),
            start: "debut".into(),
        }
    }

    #[test]
    fn repliques_choix_et_boutique() {
        let mut chat = Chat::new(sample(), None, None);
        assert_eq!(chat.spoken(), Vec::<&str>::new());
        chat.press();
        assert_eq!(chat.spoken(), ["Halte !"]);
        chat.press();
        chat.press();
        // La réplique absente du fichier est passée.
        assert_eq!((chat.spoken(), chat.words.clone()), (vec!["Halte !", "Payez."], vec!["halte".to_string()]));
        chat.press();
        assert_eq!((chat.state, chat.choices[0].1.as_str(), chat.choices.len()), (State::Choosing, "Payer", 2));
        chat.press();
        chat.skip();
        assert_eq!(chat.state, State::Trading);
        chat.resume();
        assert_eq!(chat.state, State::Over);
    }

    #[test]
    fn suite_sans_le_joueur() {
        let mut chat = Chat::new(sample(), Some("payer"), None);
        assert_eq!(chat.gesture(|_| 1.0), Some("a"));
        for _ in 0..90 {
            chat.step(1.0 / 60.0);
        }
        assert_eq!(chat.state, State::Trading);
        let mut chat = Chat::new(sample(), None, None);
        chat.skip();
        chat.select(-1);
        chat.press();
        assert_eq!((chat.state, chat.words.as_slice()), (State::Over, &["halte".to_string(), "fuite".to_string()][..]));
    }

    #[test]
    fn conversation_en_clair() {
        let talk = script("# Aux portes\n= debut\n0 Halt! | Halte !\n+ halte\n> Pay | Payer -> payer\n> Flee | Fuir -> fuir\n= payer\n2 Good.\n= fuir\n+ fuite");
        let mut chat = Chat::new(talk, None, None);
        chat.press();
        assert_eq!(chat.spoken(), ["Halt!"]);
        chat.press();
        assert_eq!((chat.state, chat.choices.len(), chat.choices[1].1.as_str()), (State::Choosing, 2, "Flee"));
        chat.select(1);
        chat.press();
        assert_eq!((chat.state, chat.words.as_slice()), (State::Over, &["halte".to_string(), "fuite".to_string()][..]));
    }

    #[test]
    fn fichier_tronque() {
        assert!(parse(&[1, 2, 9, 0, 0, 0, 3]).is_err());
    }
}
