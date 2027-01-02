//! Lecture des sons : choix et réglages d'un repère XACT, puis mélange en stéréo, à 44 100 Hz.
use crate::level::UNIT;
use crate::loot::Dice;
use crate::noise::{Bank, Noise, Throat, DEPTH};
use crate::physics::{Vec2, STEP};
use crate::xact::{self, Clip, Knob, Settings, Sound, SoundBank, Wave, WaveBank};
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

pub const RATE: usize = 44100;
/// Hauteur de l'auditeur (listener.Position.Z).
const EAR: f32 = 50.0;
/// EffectsVolume / 50 : réglé à 100, le jeu double le volume, et sature dans les mêlées. On s'arrête à mi-chemin : le rapport entre les sons reste.
const MASTER: f32 = 1.0;
/// En deçà, on n'entend rien.
const FAINT: f32 = 3e-4;

/// Une onde en train d'être jouée.
struct Voice {
    id: u64,
    clip: Option<Clip>,
    /// Échantillons à attendre avant le départ.
    delay: f32,
    /// Position dans l'onde, et bloc décodé.
    at: f64,
    block: usize,
    samples: Vec<f32>,
    step: f64,
    /// Reprises restantes ; None : sans fin.
    loops: Option<u32>,
    gain: (f32, f32),
    goal: (f32, f32),
    /// Fréquence du filtre, et son état par voie.
    cutoff: f32,
    filter: [(f32, f32); 2],
    /// On l'arrête, sans claquement.
    dying: bool,
}

impl Voice {
    /// Échantillon `i` de l'onde, voies gauche et droite.
    fn sample(&mut self, i: usize) -> (f32, f32) {
        let Some(clip) = &self.clip else { return (0.0, 0.0) };
        let (span, n) = (clip.span(), clip.channels);
        if i / span != self.block {
            self.block = i / span;
            clip.decode(self.block, &mut self.samples);
        }
        let k = i % span * n;
        let left = self.samples.get(k).copied().unwrap_or(0.0);
        (left, if n == 2 { self.samples.get(k + 1).copied().unwrap_or(0.0) } else { left })
    }

    /// Ajoute sa part ; faux quand elle est finie.
    fn mix(&mut self, out: &mut [f32]) -> bool {
        let Some(clip) = &self.clip else { return !self.dying };
        let length = (clip.blocks() * clip.span()) as f64;
        let frames = out.len() / 2;
        let skip = (self.delay as usize).min(frames);
        self.delay -= skip as f32;
        let silent = [self.gain, self.goal].iter().all(|g| g.0.max(g.1) < FAINT);
        let left = frames - skip;
        if silent {
            // Trop loin : le temps passe, rien ne se décode.
            self.at += self.step * left as f64;
            self.gain = self.goal;
            return !self.dying && self.turn(length);
        }
        let slide = ((self.goal.0 - self.gain.0) / left.max(1) as f32, (self.goal.1 - self.gain.1) / left.max(1) as f32);
        // Filtre passe-bas à deux pôles de XAudio2.
        let f = (2.0 * (std::f32::consts::PI * self.cutoff.min(7350.0) / RATE as f32).sin()).min(1.0);
        let muffled = self.cutoff < 7000.0;
        for frame in out[skip * 2..].as_chunks_mut::<2>().0 {
            if !self.turn(length) {
                return false;
            }
            let (i, u) = (self.at as usize, self.at.fract() as f32);
            let (a, b) = (self.sample(i), self.sample(if i + 1 < length as usize { i + 1 } else { i }));
            let mut s = [a.0 + (b.0 - a.0) * u, a.1 + (b.1 - a.1) * u];
            if muffled {
                for (s, (low, band)) in s.iter_mut().zip(&mut self.filter) {
                    *low += f * *band;
                    *band += f * (*s - *low - *band);
                    *s = *low;
                }
            }
            self.gain = (self.gain.0 + slide.0, self.gain.1 + slide.1);
            frame[0] += s[0] * self.gain.0;
            frame[1] += s[1] * self.gain.1;
            self.at += self.step;
        }
        !self.dying
    }

    /// Passé la fin, elle reprend s'il lui reste des tours.
    fn turn(&mut self, length: f64) -> bool {
        while self.at >= length {
            self.at -= length;
            self.block = usize::MAX;
            match &mut self.loops {
                None => {}
                Some(0) => return false,
                Some(n) => *n -= 1,
            }
        }
        true
    }
}

/// Ce que le fil du son mélange.
#[derive(Default)]
pub struct Mixer {
    voices: Vec<Voice>,
}

impl Mixer {
    /// Remplit `out` : gauche et droite entrelacées.
    pub fn render(&mut self, out: &mut [f32]) {
        out.fill(0.0);
        self.voices.retain_mut(|v| v.mix(out));
        for s in out {
            // Au-delà de 0,7, on plie au lieu d'écrêter.
            let over = s.abs() - 0.7;
            if over > 0.0 {
                *s = (0.7 + 0.3 * (over / 0.3).tanh()).copysign(*s);
            }
        }
    }
}

/// Un repère joué : ce qu'il faut pour suivre ses réglages.
struct Live {
    id: u64,
    bank: Bank,
    at: Option<Vec2>,
    depth: f32,
    /// Volume_Cue et Pitch_Cue.
    volume: f32,
    pitch: f32,
    /// Bref : trop loin quand il part, on ne l'entendra jamais.
    brief: bool,
    category: usize,
    /// Par onde : volume et hauteur propres, courbes qui s'y appliquent.
    parts: Vec<(u64, f32, f32, Vec<u32>, Wave)>,
}

/// Un son qui dure : son repère, son volume du moment.
struct Held {
    live: u64,
    name: String,
    volume: f32,
}

/// Les moteurs XACT : un pour les bruits, un pour les voix des dialogues.
struct Engine {
    settings: Settings,
    sounds: Vec<SoundBank>,
    waves: Vec<WaveBank>,
}

impl Engine {
    fn load(folder: &Path, settings: &str, sounds: &[&str], waves: &[&str]) -> io::Result<Engine> {
        let (settings, sounds, waves) = xact::open(folder, settings, sounds, waves)?;
        Ok(Engine { settings, sounds, waves })
    }
}

pub struct Desk {
    effects: Option<Engine>,
    voices: Option<Engine>,
    mixer: Arc<Mutex<Mixer>>,
    live: Vec<Live>,
    held: HashMap<u64, Held>,
    /// Ce que dit chaque gorge, et si ce sont des paroles.
    throats: HashMap<u32, (u64, bool)>,
    last: HashMap<String, Wave>,
    dice: Dice,
    next: u64,
    /// InWaterSound.
    water: f32,
    /// Noms des sons joués, pour les vérifications.
    pub log: Option<Vec<String>>,
}

fn grip(mixer: &Mutex<Mixer>) -> MutexGuard<'_, Mixer> {
    mixer.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Desk {
    /// Content/AudioCompiled, et VoiceCompiled du dossier Dialog. Ce qui manque reste muet.
    pub fn load(content: &Path, dialogs: Option<&Path>, seed: u64) -> Desk {
        let folder = |root: Option<&Path>, name: &str| root.and_then(|r| crate::character::find(r, name)).ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("dossier {name} introuvable")));
        let tell = |what: &str, r: io::Result<Engine>| r.map_err(|e| eprintln!("{what} : {e}")).ok();
        let effects = folder(Some(content), "AudioCompiled").and_then(|f| Engine::load(&f, "Sound.xgs", &["Sound Bank.xsb", "Vocals_Action.xsb", "Ambient.xsb"], &["Wave Bank.xwb", "Vocals_Action.xwb", "Ambient.xwb"]));
        let voices = folder(dialogs, "VoiceCompiled").and_then(|f| Engine::load(&f, "voice.xgs", &["Voices.xsb"], &["Voices.xwb"]));
        Desk {
            effects: tell("sons", effects),
            voices: tell("voix", voices),
            mixer: Arc::default(),
            live: vec![],
            held: HashMap::new(),
            throats: HashMap::new(),
            last: HashMap::new(),
            dice: Dice::new(seed),
            next: 0,
            water: 0.0,
            log: None,
        }
    }

    pub fn mixer(&self) -> Arc<Mutex<Mixer>> {
        self.mixer.clone()
    }

    fn sound(&self, bank: Bank, name: &str) -> Option<&Sound> {
        let (engine, i) = match bank {
            Bank::Effects => (&self.effects, 0),
            Bank::Vocals => (&self.effects, 1),
            Bank::Ambient => (&self.effects, 2),
            Bank::Voices => (&self.voices, 0),
        };
        engine.as_ref()?.sounds.get(i)?.cues.get(name)
    }

    /// Dure-t-il encore ?
    pub fn playing(&self, id: u64) -> bool {
        self.live.iter().any(|l| l.id == id)
    }

    /// Joue ce repère ; None s'il n'existe pas.
    fn play(&mut self, bank: Bank, name: &str, at: Option<Vec2>, depth: f32, volume: f32) -> Option<u64> {
        let sound = self.sound(bank, name)?.clone();
        self.next += 1;
        let id = self.next;
        let mut parts = vec![];
        for (t, track) in sound.tracks.iter().enumerate() {
            for (e, play) in track.plays.iter().enumerate() {
                let key = format!("{name} {t} {e}");
                let Some(wave) = xact::pick(&play.waves, self.last.get(&key).copied(), self.dice.roll()) else { continue };
                self.last.insert(key, wave);
                let (roll, turn) = (self.dice.roll(), self.dice.roll());
                let loud = sound.volume + track.volume + play.volume.0 + (play.volume.1 - play.volume.0) * roll;
                let pitch = f32::from(sound.pitch) + f32::from(play.pitch.0) + f32::from(play.pitch.1 - play.pitch.0) * turn;
                self.next += 1;
                let curves = sound.curves.iter().chain(&track.curves).copied().collect();
                parts.push((self.next, loud, pitch, curves, wave));
                let loops = (play.loops < 255).then_some(u32::from(play.loops));
                let delay = play.delay as f32 * RATE as f32 / 1000.0;
                let voice = Voice { id: self.next, clip: None, delay, at: 0.0, block: usize::MAX, samples: vec![], step: 1.0, loops, gain: (-1.0, -1.0), goal: (0.0, 0.0), cutoff: 20000.0, filter: [(0.0, 0.0); 2], dying: false };
                grip(&self.mixer).voices.push(voice);
            }
        }
        self.live.push(Live { id, bank, at, depth, volume, pitch: 50.0, brief: true, category: sound.category, parts });
        if let Some(log) = &mut self.log {
            log.push(name.to_string());
        }
        Some(id)
    }

    fn stop(&mut self, id: u64) {
        let Some(i) = self.live.iter().position(|l| l.id == id) else { return };
        let gone = self.live.swap_remove(i);
        for voice in grip(&self.mixer).voices.iter_mut().filter(|v| gone.parts.iter().any(|p| p.0 == v.id)) {
            (voice.dying, voice.goal) = (true, (0.0, 0.0));
        }
    }

    /// Change de niveau : ce qui dure et ceux qui parlent se taisent ; un bruit déjà parti s'achève.
    pub fn clear(&mut self) {
        let held: Vec<u64> = self.held.drain().map(|(_, h)| h.live).chain(self.throats.drain().map(|(_, t)| t.0)).collect();
        held.into_iter().for_each(|id| self.stop(id));
    }

    /// Cette gorge prononce-t-elle des paroles ?
    pub fn speaks(&self, throat: u32) -> bool {
        self.throats.get(&throat).is_some_and(|(live, words)| *words && self.playing(*live))
    }

    /// Un pas du jeu : les sons demandés, puis les réglages de tous. `ear` : où l'on écoute, `wet` : la tête sous l'eau,
    /// `loud` : volume du jeu, nul quand il est suspendu.
    pub fn step(&mut self, noises: Vec<Noise>, ear: Vec2, wet: bool, loud: f32) {
        self.water += (if wet { 96.0 } else { 0.0 } - self.water) * 0.1;
        let mut asked = HashSet::new();
        for noise in noises {
            match noise {
                Noise::Cue { bank, names, at, throat } => {
                    let Some(name) = names.iter().find(|n| self.sound(bank, n).is_some()).cloned() else {
                        // Un « ? » signale ce que la banque n'a pas.
                        self.log.iter_mut().for_each(|l| l.extend(names.first().filter(|n| !n.is_empty()).map(|n| format!("?{n}"))));
                        continue;
                    };
                    if let Some(Throat { id, polite }) = throat {
                        let busy = self.throats.get(&id).copied().filter(|(live, _)| self.playing(*live));
                        if polite && busy.is_some_and(|b| b.1) {
                            continue;
                        }
                        if let Some((live, _)) = busy {
                            self.stop(live);
                        }
                        if let Some(live) = self.play(bank, &name, at, DEPTH, 1.0) {
                            self.throats.insert(id, (live, bank == Bank::Voices));
                        }
                    } else {
                        self.play(bank, &name, at, DEPTH, 1.0);
                    }
                }
                Noise::Far { bank, name, at, volume, depth } => _ = self.play(bank, &name, at, depth, volume),
                Noise::Hold { key, bank, name, at, volume, pitch, depth } => {
                    asked.insert(key);
                    let fresh = self.held.get(&key).is_none_or(|h| h.name != name || !self.playing(h.live));
                    if fresh {
                        if let Some(old) = self.held.remove(&key).filter(|h| h.name != name) {
                            self.stop(old.live);
                        }
                        let Some(live) = self.play(bank, &name, at, depth, 0.0) else { continue };
                        self.held.insert(key, Held { live, name, volume: 0.0 });
                    }
                    let Some(held) = self.held.get_mut(&key) else { continue };
                    held.volume += (volume - held.volume).clamp(-0.02, 0.02);
                    if let Some(live) = self.live.iter_mut().find(|l| l.id == held.live) {
                        (live.at, live.volume, live.pitch, live.brief) = (at, held.volume, pitch.unwrap_or(live.pitch), false);
                    }
                }
                Noise::Hush(id) => {
                    if let Some((live, _)) = self.throats.remove(&id) {
                        self.stop(live);
                    }
                }
            }
        }
        // Ce qu'on ne demande plus s'éteint.
        let mut over = vec![];
        for (key, held) in self.held.iter_mut().filter(|(k, _)| !asked.contains(k)) {
            held.volume -= 0.02;
            if let Some(live) = self.live.iter_mut().find(|l| l.id == held.live) {
                live.volume = held.volume;
            }
            if held.volume <= 0.0 {
                over.push((*key, held.live));
            }
        }
        for (key, live) in over {
            self.held.remove(&key);
            self.stop(live);
        }
        self.tune(ear, loud);
    }

    /// Variables, courbes, volumes : ce que le mélangeur doit viser.
    fn tune(&mut self, ear: Vec2, loud: f32) {
        let mixer = self.mixer.clone();
        let mut mixer = grip(&mixer);
        let places: HashMap<u64, usize> = mixer.voices.iter().enumerate().map(|(i, v)| (v.id, i)).collect();
        for live in &mut self.live {
            live.parts.retain(|p| places.contains_key(&p.0));
            let engine = if live.bank == Bank::Voices { &mut self.voices } else { &mut self.effects };
            let Some(Engine { settings, sounds, waves }) = engine else { continue };
            let offset = live.at.map(|at| ((at.0 - ear.0) * UNIT, (at.1 - ear.1) * UNIT, live.depth - EAR));
            let distance = offset.map_or(0.0, |(x, y, z)| (x * x + y * y + z * z).sqrt());
            let (category, base) = settings.categories.get(live.category).map_or(("", 0.0), |c| (c.0.as_str(), c.1));
            // L'interface s'entend même quand le jeu est suspendu.
            let loud = if category == "Default" { loud } else { 1.0 };
            for (id, volume, pitch, curves, wave) in &live.parts {
                let voice = &mut mixer.voices[places[id]];
                let (mut volume, mut pitch, mut cutoff) = (volume + base, *pitch, 20000.0_f32);
                for curve in curves.iter().filter_map(|c| settings.curves.get(c)) {
                    let x = match curve.variable.as_str() {
                        "Distance" => distance,
                        "InWater" => self.water,
                        "Volume_Cue" => live.volume,
                        "Pitch_Cue" => live.pitch,
                        other => settings.variables.get(other).copied().unwrap_or(0.0),
                    };
                    match curve.knob {
                        Knob::Volume => volume += curve.at(x) / 100.0,
                        Knob::Pitch => pitch += curve.at(x),
                        Knob::Filter => cutoff = cutoff.min(curve.at(x)),
                        Knob::Other => {}
                    }
                }
                let gain = if volume <= -90.0 { 0.0 } else { 10.0_f32.powf(volume / 20.0) * loud * MASTER };
                // Panoramique à puissance constante, selon l'angle sous lequel on l'entend.
                let side = offset.map_or(0.0, |(x, ..)| if distance > 0.0 { x / distance } else { 0.0 });
                let angle = (side + 1.0) * std::f32::consts::FRAC_PI_4;
                let spread = std::f32::consts::SQRT_2;
                voice.goal = if offset.is_some() { (gain * angle.cos() * spread, gain * angle.sin() * spread) } else { (gain, gain) };
                voice.cutoff = cutoff;
                if voice.gain.0 < 0.0 {
                    voice.gain = voice.goal;
                }
                let rate = voice.clip.as_ref().map(|c| c.rate);
                let unheard = gain * spread < FAINT;
                if unheard && voice.clip.is_none() {
                    voice.dying |= live.brief;
                } else if voice.clip.is_none() {
                    let names = match live.bank {
                        Bank::Effects | Bank::Voices => sounds.first(),
                        Bank::Vocals => sounds.get(1),
                        Bank::Ambient => sounds.get(2),
                    };
                    let name = names.and_then(|s| s.banks.get(usize::from(wave.bank)));
                    let clip = name.and_then(|n| waves.iter_mut().find(|w| w.name == *n)).map(|w| w.clip(wave.index));
                    match clip {
                        Some(Ok(clip)) => voice.clip = Some(clip),
                        Some(Err(e)) => {
                            eprintln!("onde {} : {e}", wave.index);
                            voice.dying = true;
                        }
                        None => voice.dying = true,
                    }
                }
                let rate = rate.or(voice.clip.as_ref().map(|c| c.rate)).unwrap_or(RATE as f32);
                voice.step = f64::from(rate / RATE as f32 * 2.0_f32.powf(pitch / 1200.0));
            }
        }
        self.live.retain(|l| !l.parts.is_empty());
    }

    /// Repères en cours, et combien s'entendent.
    pub fn count(&self) -> (usize, usize) {
        let heard = grip(&self.mixer).voices.iter().filter(|v| v.goal.0.max(v.goal.1) >= FAINT).count();
        (self.live.len(), heard)
    }
}

/// Échantillons d'un pas du jeu, pour un script.
pub const FRAME: usize = (RATE as f32 * STEP) as usize;

#[cfg(test)]
mod tests {
    use super::*;

    fn voice(loops: Option<u32>) -> Voice {
        // Deux blocs constants : 200 puis 200.
        let mut block = vec![0u8, 16, 0, 200, 0, 200, 0];
        block.extend([0; 63]);
        let clip = xact::tests::clip([block.clone(), block].concat());
        Voice { id: 1, clip: Some(clip), delay: 0.0, at: 0.0, block: usize::MAX, samples: vec![], step: 1.0, loops, gain: (1.0, 0.5), goal: (1.0, 0.5), cutoff: 20000.0, filter: [(0.0, 0.0); 2], dying: false }
    }

    #[test]
    fn une_onde_finit_ou_reprend() {
        let mut out = vec![0.0; 2 * 300];
        let mut mixer = Mixer { voices: vec![voice(Some(0))] };
        mixer.render(&mut out);
        let value = 200.0 / 32768.0;
        assert_eq!((out[0], out[1], out[2 * 255], out[2 * 256]), (value, value / 2.0, value, 0.0));
        assert!(mixer.voices.is_empty());
        let mut mixer = Mixer { voices: vec![voice(None)] };
        mixer.render(&mut out);
        assert_eq!((out[2 * 299], mixer.voices.len()), (value, 1));
    }

    #[test]
    fn un_son_arrete_s_efface_sans_claquer() {
        let mut quiet = voice(None);
        (quiet.dying, quiet.goal) = (true, (0.0, 0.0));
        let mut mixer = Mixer { voices: vec![quiet] };
        let mut out = vec![0.0; 2 * 100];
        mixer.render(&mut out);
        assert!(out[0] > out[100] && out[100] > out[198] && out[198].abs() < 1e-4);
        assert!(mixer.voices.is_empty());
    }
}
