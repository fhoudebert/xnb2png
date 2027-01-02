//! Ce que le jeu demande à entendre (Engine.PlaySound). Les coups, les pas et les objets sonnent de partout dans le code :
//! plutôt que de faire suivre une liste à chaque fonction, tout s'écrit dans une file propre au fil d'exécution,
//! que la boucle du jeu vide à chaque pas.
use crate::physics::Vec2;
use std::cell::{Cell, RefCell};

/// D'où vient un son : SoundBank, SoundBank_Vocals, SoundBank_Ambient et SoundBank_dialog.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Bank {
    Effects,
    Vocals,
    Ambient,
    Voices,
    Music,
}

/// Une gorge ne dit qu'une chose à la fois (CharacterSound et LastGesture).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Throat {
    pub id: u32,
    /// Se tait si son propriétaire est en train de parler.
    pub polite: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Noise {
    /// Un son bref : le premier de ces repères qui existe. Sans lieu, il s'entend partout (Stereo).
    Cue { bank: Bank, names: Vec<String>, at: Option<Vec2>, throat: Option<Throat> },
    /// Un bruit du décor, à son volume et à sa profondeur (SoundEffectEnt).
    Far { bank: Bank, name: String, at: Option<Vec2>, volume: f32, depth: f32 },
    /// Un son qui dure tant qu'on le redemande à chaque pas sous la même clé (EaseCue, ObjectSoundUpdate).
    Hold { key: u64, bank: Bank, name: String, at: Option<Vec2>, volume: f32, pitch: Option<f32>, depth: f32 },
    /// Cette gorge se tait.
    Hush(u32),
}

thread_local! {
    static QUEUE: RefCell<Vec<Noise>> = const { RefCell::new(Vec::new()) };
    static THROATS: Cell<u32> = const { Cell::new(0) };
}

pub fn push(noise: Noise) {
    QUEUE.with_borrow_mut(|q| {
        // Un script sans oreille ne doit pas l'allonger sans fin.
        if q.len() < 4096 {
            q.push(noise);
        }
    });
}

pub fn drain() -> Vec<Noise> {
    QUEUE.take()
}

/// Engine.PlaySound.
pub fn cue(name: impl Into<String>, at: Vec2) {
    push(Noise::Cue { bank: Bank::Effects, names: vec![name.into()], at: Some(at), throat: None });
}

/// SoundCueList.Contains : le premier qui existe.
pub fn first(names: Vec<String>, at: Vec2) {
    push(Noise::Cue { bank: Bank::Effects, names, at: Some(at), throat: None });
}

/// PlaySound en Stereo, et PlayCue de l'interface.
pub fn flat(name: &str) {
    push(Noise::Cue { bank: Bank::Effects, names: vec![name.to_string()], at: None, throat: None });
}

/// Un son qui dure.
pub fn hold(key: u64, bank: Bank, name: &str, at: Vec2, volume: f32) {
    push(Noise::Hold { key, bank, name: name.to_string(), at: Some(at), volume, pitch: None, depth: DEPTH });
}

/// AudioZDistance.
pub const DEPTH: f32 = 250.0;

/// Un numéro de gorge, qui sert aussi de tirage au sort entre plusieurs voix.
pub fn throat() -> u32 {
    THROATS.with(|n| {
        n.set(n.get() + 1);
        n.get()
    })
}
