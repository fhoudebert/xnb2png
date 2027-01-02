//! Banques de sons XACT3 du jeu : réglages (.xgs), sons et repères (.xsb), ondes MS-ADPCM (.xwb).
use crate::character::find;
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn bad(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what)
}

/// Lecture petit-boutiste à une position.
struct Bytes<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Bytes<'a> {
    fn new(data: &'a [u8], at: usize) -> Self {
        Bytes { data, at }
    }

    fn take<const N: usize>(&mut self) -> io::Result<[u8; N]> {
        let bytes = self.data.get(self.at..self.at + N).ok_or_else(|| bad("banque tronquée"))?;
        self.at += N;
        bytes.try_into().map_err(|_| bad("banque tronquée"))
    }

    fn u8(&mut self) -> io::Result<u8> {
        Ok(self.take::<1>()?[0])
    }

    fn u16(&mut self) -> io::Result<u16> {
        Ok(u16::from_le_bytes(self.take()?))
    }

    fn i16(&mut self) -> io::Result<i16> {
        Ok(i16::from_le_bytes(self.take()?))
    }

    fn u32(&mut self) -> io::Result<u32> {
        Ok(u32::from_le_bytes(self.take()?))
    }

    fn f32(&mut self) -> io::Result<f32> {
        Ok(f32::from_le_bytes(self.take()?))
    }

    fn offset(&mut self) -> io::Result<usize> {
        Ok(self.u32()? as usize)
    }

    /// `n` noms terminés par un zéro.
    fn names(&mut self, n: usize) -> io::Result<Vec<String>> {
        (0..n)
            .map(|_| {
                let rest = self.data.get(self.at..).ok_or_else(|| bad("banque tronquée"))?;
                let end = rest.iter().position(|b| *b == 0).ok_or_else(|| bad("nom sans fin"))?;
                self.at += end + 1;
                Ok(String::from_utf8_lossy(&rest[..end]).into_owned())
            })
            .collect()
    }
}

/// Volume XACT, un octet, en décibels (courbe de FAudio).
fn decibels(byte: u8) -> f32 {
    const TOP: f32 = 67.738_52;
    if byte == 0 { -96.0 } else { (-96.0 - TOP) / (1.0 + (f32::from(byte) / 80.174_86).powf(0.432_255)) + TOP }
}

/// Ce qu'une courbe fait varier.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Knob {
    /// Centièmes de décibel.
    Volume,
    /// Centièmes de demi-ton.
    Pitch,
    /// Fréquence du filtre, en hertz.
    Filter,
    Other,
}

/// Runtime Parameter Control : une variable commande un réglage, point par point.
#[derive(Debug)]
pub struct Curve {
    pub variable: String,
    pub knob: Knob,
    /// Abscisse, valeur, et allure jusqu'au point suivant.
    points: Vec<(f32, f32, u8)>,
}

impl Curve {
    pub fn at(&self, x: f32) -> f32 {
        let Some(first) = self.points.first() else { return 0.0 };
        if x <= first.0 {
            return first.1;
        }
        let found = self.points.windows(2).find(|w| x <= w[1].0 && w[1].0 > w[0].0);
        found.map_or_else(
            || self.points[self.points.len() - 1].1,
            |w| {
                let (t, rise) = ((x - w[0].0) / (w[1].0 - w[0].0), w[1].1 - w[0].1);
                // Comme FAudio : droite, vive, lente, ou en quart de cercle.
                let u = match w[0].2 {
                    1 => 1.0 - (1.0 - t.powf(1.0 / 1.5)).powf(1.5),
                    2 => 1.0 - (1.0 - t.powf(1.5)).powf(1.0 / 1.5),
                    3 if rise > 0.0 => 1.0 - (1.0 - t.sqrt()).powi(2),
                    3 => 1.0 - (1.0 - t * t).sqrt(),
                    _ => t,
                };
                w[0].1 + rise * u
            },
        )
    }
}

/// AudioEngine : catégories, et courbes rangées par leur adresse dans le fichier.
pub struct Settings {
    /// Nom et volume, en décibels.
    pub categories: Vec<(String, f32)>,
    pub curves: HashMap<u32, Curve>,
    /// Valeurs de départ des variables.
    pub variables: HashMap<String, f32>,
}

impl Settings {
    pub fn read(data: &[u8]) -> io::Result<Settings> {
        if !data.starts_with(b"XGSF") {
            return Err(bad("pas des réglages XACT"));
        }
        let mut r = Bytes::new(data, 19);
        let counts = [(); 7].map(|()| r.u16().map(usize::from));
        let [categories, variables, _, _, curves, _, _] = counts;
        let (categories, variables, curves) = (categories?, variables?, curves?);
        let offsets: Vec<usize> = (0..9).map(|_| r.offset()).collect::<io::Result<_>>()?;
        let names = Bytes::new(data, offsets[6]).names(categories)?;
        let words = Bytes::new(data, offsets[7]).names(variables)?;
        let category = |(i, name): (usize, String)| Ok((name, decibels(Bytes::new(data, offsets[0] + i * 10 + 8).u8()?)));
        let initial = |(i, name): (usize, &String)| Ok((name.clone(), Bytes::new(data, offsets[1] + i * 13 + 1).f32()?));
        let mut r = Bytes::new(data, offsets[8]);
        let mut table = HashMap::new();
        for _ in 0..curves {
            let code = r.at as u32;
            let (variable, n, knob) = (usize::from(r.u16()?), r.u8()?, r.u16()?);
            let points = (0..n).map(|_| Ok((r.f32()?, r.f32()?, r.u8()?))).collect::<io::Result<_>>()?;
            let knob = match knob {
                0 => Knob::Volume,
                1 => Knob::Pitch,
                3 => Knob::Filter,
                _ => Knob::Other,
            };
            table.insert(code, Curve { variable: words.get(variable).cloned().unwrap_or_default(), knob, points });
        }
        Ok(Settings {
            categories: names.into_iter().enumerate().map(category).collect::<io::Result<_>>()?,
            variables: words.iter().enumerate().map(initial).collect::<io::Result<_>>()?,
            curves: table,
        })
    }
}

/// Une onde parmi d'autres : banque (rang dans SoundBank::banks), onde, et son poids au tirage.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wave {
    pub bank: u8,
    pub index: u16,
    weight: u8,
}

/// Ordre des variations.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Order {
    /// L'une après l'autre, depuis la première, ou depuis une autre tirée au sort.
    Ordered,
    FromRandom,
    Random,
    /// Au sort, jamais deux fois de suite la même.
    NoRepeat,
}

impl Order {
    fn read(code: u16) -> Order {
        match code & 7 {
            0 => Order::Ordered,
            1 => Order::FromRandom,
            2 => Order::Random,
            _ => Order::NoRepeat,
        }
    }
}

/// PlayWave, avec ou sans variations.
#[derive(Clone, Debug)]
pub struct Play {
    /// Départ, en millisecondes.
    pub delay: u32,
    /// Reprises : 255 pour toujours.
    pub loops: u8,
    pub waves: Vec<Wave>,
    pub order: Order,
    /// À chaque reprise, une autre onde : la musique se compose de phrases.
    pub renews: bool,
    /// Écarts tirés au hasard : centièmes de demi-ton, décibels.
    pub pitch: (i16, i16),
    pub volume: (f32, f32),
}

#[derive(Clone, Debug)]
pub struct Track {
    pub volume: f32,
    pub plays: Vec<Play>,
    pub curves: Vec<u32>,
}

#[derive(Clone, Debug)]
pub struct Sound {
    pub category: usize,
    pub volume: f32,
    pub pitch: i16,
    pub curves: Vec<u32>,
    pub tracks: Vec<Track>,
}

/// Un repère : un son, ou plusieurs qui se relaient d'une fois à l'autre.
#[derive(Clone, Debug)]
pub struct Cue {
    pub order: Order,
    pub sounds: Vec<Sound>,
}

pub struct SoundBank {
    pub banks: Vec<String>,
    pub cues: HashMap<String, Cue>,
}

impl SoundBank {
    pub fn read(data: &[u8]) -> io::Result<SoundBank> {
        if !data.starts_with(b"SDBK") {
            return Err(bad("pas une banque de sons"));
        }
        let mut r = Bytes::new(data, 19);
        let (simple, complex) = (usize::from(r.u16()?), usize::from(r.u16()?));
        r.at += 4;
        let banks = usize::from(r.u8()?);
        r.at += 6;
        let offsets: Vec<usize> = (0..10).map(|_| r.offset()).collect::<io::Result<_>>()?;
        let names = Bytes::new(data, offsets[2]).names(simple + complex)?;
        let banks = (0..banks).map(|i| Ok(Bytes::new(data, offsets[6] + 64 * i).names(1)?.remove(0))).collect::<io::Result<_>>()?;
        let mut cues = HashMap::new();
        for (i, name) in names.into_iter().enumerate() {
            let at = if i < simple { offsets[0] + i * 5 } else { offsets[1] + (i - simple) * 15 };
            let mut r = Bytes::new(data, at);
            let (flags, code) = (r.u8()?, r.offset()?);
            if flags & 4 != 0 {
                cues.insert(name, Cue { order: Order::Ordered, sounds: vec![sound(data, code)?] });
                continue;
            }
            let mut r = Bytes::new(data, code);
            let (n, kind) = (r.u16()?, r.u16()?);
            r.at += 4;
            // Variations de sons entiers ; le jeu n'en a pas d'autres.
            if kind >> 3 & 7 == 1 {
                let sounds = (0..n).map(|_| {
                    let code = r.offset()?;
                    r.at += 2;
                    sound(data, code)
                });
                cues.insert(name, Cue { order: Order::read(kind), sounds: sounds.collect::<io::Result<_>>()? });
            }
        }
        Ok(SoundBank { banks, cues })
    }
}

fn sound(data: &[u8], at: usize) -> io::Result<Sound> {
    let mut r = Bytes::new(data, at);
    let (flags, category, volume, pitch) = (r.u8()?, usize::from(r.u16()?), decibels(r.u8()?), r.i16()?);
    r.at += 3;
    let plain = |waves| Play { delay: 0, loops: 0, order: Order::Ordered, renews: false, waves, pitch: (0, 0), volume: (0.0, 0.0) };
    let mut tracks: Vec<Track> = if flags & 1 != 0 {
        vec![Track { volume: 0.0, plays: vec![], curves: vec![] }; usize::from(r.u8()?)]
    } else {
        let (index, bank) = (r.u16()?, r.u8()?);
        vec![Track { volume: 0.0, plays: vec![plain(vec![Wave { bank, index, weight: 255 }])], curves: vec![] }]
    };
    let mut curves = vec![];
    if flags & 0x0E != 0 {
        let end = r.at + usize::from(Bytes::new(data, r.at).u16()?);
        r.at += 2;
        let list = |r: &mut Bytes| (0..r.u8()?).map(|_| r.u32()).collect::<io::Result<Vec<u32>>>();
        if flags & 2 != 0 {
            curves = list(&mut r)?;
        }
        if flags & 4 != 0 {
            for track in &mut tracks {
                track.curves = list(&mut r)?;
            }
        }
        r.at = end;
    }
    if flags & 0x10 != 0 {
        r.at += usize::from(Bytes::new(data, r.at).u16()?);
    }
    if flags & 1 != 0 {
        for track in &mut tracks {
            track.volume = decibels(r.u8()?);
            let code = r.offset()?;
            // Le filtre n'agit que par les courbes.
            r.at += 4;
            track.plays = plays(data, code)?;
        }
    }
    Ok(Sound { category, volume, pitch, curves, tracks })
}

fn plays(data: &[u8], at: usize) -> io::Result<Vec<Play>> {
    let mut r = Bytes::new(data, at);
    let mut out = vec![];
    for _ in 0..r.u8()? {
        let (info, _random) = (r.u32()?, r.u16()?);
        let kind = info & 31;
        r.at += 2;
        let varies = matches!(kind, 3 | 6);
        let mut waves = vec![];
        if matches!(kind, 1 | 4) {
            let (index, bank) = (r.u16()?, r.u8()?);
            waves.push(Wave { bank, index, weight: 255 });
        } else if !varies {
            // Les autres événements (arrêt, volume) n'apparaissent pas dans ces banques.
            return Err(bad("événement inconnu"));
        }
        let loops = r.u8()?;
        r.at += 4;
        let (mut pitch, mut volume) = ((0, 0), (0.0, 0.0));
        if matches!(kind, 4 | 6) {
            let (low, high) = (r.i16()?, r.i16()?);
            let (soft, loud) = (decibels(r.u8()?), decibels(r.u8()?));
            r.at += 16;
            let flags = r.u16()?;
            if flags & 0x1000 != 0 {
                pitch = (low, high);
            }
            if flags & 0x2000 != 0 {
                volume = (soft, loud);
            }
        }
        let mut order = 0;
        if varies {
            let n = r.u16()?;
            order = r.u16()?;
            r.at += 4;
            for _ in 0..n {
                let (index, bank, low, high) = (r.u16()?, r.u8()?, r.u8()?, r.u8()?);
                waves.push(Wave { bank, index, weight: high.saturating_sub(low).max(1) });
            }
        }
        out.push(Play { delay: info >> 5 & 0xFFFF, loops, order: Order::read(order), renews: order & 64 != 0, waves, pitch, volume });
    }
    Ok(out)
}

/// Choisit une onde selon leur ordre et leurs poids.
pub fn pick(waves: &[Wave], order: Order, last: Option<Wave>, roll: f32) -> Option<Wave> {
    let after = last.and_then(|l| waves.iter().position(|w| *w == l)).map(|i| (i + 1) % waves.len());
    if let (Order::Ordered, _) | (Order::FromRandom, Some(_)) = (order, after) {
        return waves.get(after.unwrap_or(0)).copied();
    }
    let open = || waves.iter().filter(|w| order != Order::NoRepeat || waves.len() < 2 || Some(**w) != last);
    let total: f32 = open().map(|w| f32::from(w.weight)).sum();
    let mut left = roll * total;
    open().find(|w| {
        left -= f32::from(w.weight);
        left < 0.0
    }).or_else(|| open().last()).copied()
}

/// Données d'une onde, encore compressées.
#[derive(Clone)]
pub struct Clip {
    pub data: Arc<[u8]>,
    pub rate: f32,
    pub channels: usize,
    block: usize,
}

/// WaveBank : les ondes se lisent une à une, quand elles servent.
pub struct WaveBank {
    path: PathBuf,
    pub name: String,
    /// Format, adresse et longueur.
    entries: Vec<(u32, u64, usize)>,
    loaded: HashMap<u16, Clip>,
}

impl WaveBank {
    pub fn open(path: &Path) -> io::Result<WaveBank> {
        let mut file = File::open(path)?;
        let mut head = vec![0; 52];
        file.read_exact(&mut head)?;
        if !head.starts_with(b"WBND") {
            return Err(bad("pas une banque d'ondes"));
        }
        let mut r = Bytes::new(&head, 12);
        let info = r.offset()?;
        r.at += 4;
        let list = r.offset()?;
        r.at += 20;
        let waves = u64::from(r.u32()?);
        let mut about = vec![0; 96];
        file.seek(SeekFrom::Start(info as u64))?;
        file.read_exact(&mut about)?;
        let mut r = Bytes::new(&about, 4);
        let n = r.offset()?;
        let name = r.names(1)?.remove(0);
        let size = Bytes::new(&about, 72).offset()?;
        if size < 16 {
            return Err(bad("banque compacte"));
        }
        let mut table = vec![0; n.checked_mul(size).filter(|t| *t < 1 << 24).ok_or_else(|| bad("trop d'ondes"))?];
        file.seek(SeekFrom::Start(list as u64))?;
        file.read_exact(&mut table)?;
        let entry = |i| {
            let mut r = Bytes::new(&table, i * size + 4);
            Ok((r.u32()?, waves + u64::from(r.u32()?), r.offset()?))
        };
        Ok(WaveBank { path: path.to_path_buf(), name, entries: (0..n).map(entry).collect::<io::Result<_>>()?, loaded: HashMap::new() })
    }

    pub fn clip(&mut self, index: u16) -> io::Result<Clip> {
        if let Some(clip) = self.loaded.get(&index) {
            return Ok(clip.clone());
        }
        // Ce que plus personne n'écoute s'oublie quand la mémoire gonfle.
        if self.loaded.values().map(|c| c.data.len()).sum::<usize>() > 48 << 20 {
            self.loaded.retain(|_, c| Arc::strong_count(&c.data) > 1);
        }
        let &(format, at, length) = self.entries.get(usize::from(index)).ok_or_else(|| bad("onde inconnue"))?;
        if format & 3 != 2 {
            return Err(bad("onde d'un format inattendu"));
        }
        let channels = (format >> 2 & 7) as usize;
        let mut data = vec![0; length];
        let mut file = File::open(&self.path)?;
        file.seek(SeekFrom::Start(at))?;
        file.read_exact(&mut data)?;
        let clip = Clip { data: data.into(), rate: (format >> 5 & 0x3_FFFF) as f32, channels, block: ((format >> 23 & 255) as usize + 22) * channels };
        if !(1..=2).contains(&channels) {
            return Err(bad("onde à trop de voies"));
        }
        self.loaded.insert(index, clip.clone());
        Ok(clip)
    }
}

/// Coefficients de prédiction du MS-ADPCM, et adaptation du pas.
const FIRST: [i32; 7] = [256, 512, 0, 192, 240, 460, 392];
const SECOND: [i32; 7] = [0, -256, 0, 64, 0, -208, -232];
const ADAPT: [i32; 16] = [230, 230, 230, 230, 307, 409, 512, 614, 768, 614, 512, 409, 307, 230, 230, 230];

impl Clip {
    /// Échantillons par bloc et par voie.
    pub fn span(&self) -> usize {
        (self.block / self.channels - 7) * 2 + 2
    }

    pub fn blocks(&self) -> usize {
        self.data.len().div_ceil(self.block)
    }

    pub fn seconds(&self) -> f32 {
        (self.blocks() * self.span()) as f32 / self.rate
    }

    /// Décode le bloc `i` : voies entrelacées, de -1 à 1.
    pub fn decode(&self, i: usize, out: &mut Vec<f32>) {
        out.clear();
        let n = self.channels;
        let data = &self.data[(i * self.block).min(self.data.len())..((i + 1) * self.block).min(self.data.len())];
        if data.len() < 7 * n {
            return;
        }
        let word = |at: usize| i32::from(i16::from_le_bytes([data[at], data[at + 1]]));
        let mut voice = [(0usize, 0i32, 0i32, 0i32); 2];
        for (c, v) in voice.iter_mut().enumerate().take(n) {
            *v = (usize::from(data[c]).min(6), word(n + 2 * c), word(3 * n + 2 * c), word(5 * n + 2 * c));
        }
        let float = |s: i32| s as f32 / 32768.0;
        out.extend(voice[..n].iter().map(|v| float(v.3)));
        out.extend(voice[..n].iter().map(|v| float(v.2)));
        let mut c = 0;
        for byte in &data[7 * n..] {
            for code in [byte >> 4, byte & 15] {
                let (k, step, one, two) = voice[c];
                let signed = i32::from(code) - if code > 7 { 16 } else { 0 };
                let next = ((one * FIRST[k] + two * SECOND[k]) / 256 + signed * step).clamp(-32768, 32767);
                voice[c] = (k, (ADAPT[usize::from(code)] * step / 256).max(16), next, one);
                out.push(float(next));
                c = (c + 1) % n;
            }
        }
    }
}

/// Les trois fichiers d'un dossier : réglages, puis chaque banque de sons et d'ondes présente.
pub fn open(folder: &Path, settings: &str, sounds: &[&str], waves: &[&str]) -> io::Result<(Settings, Vec<SoundBank>, Vec<WaveBank>)> {
    let path = |name: &str| find(folder, name).ok_or_else(|| bad(&format!("{name} introuvable dans {}", folder.display())));
    Ok((
        Settings::read(&std::fs::read(path(settings)?)?)?,
        sounds.iter().map(|n| SoundBank::read(&std::fs::read(path(n)?)?)).collect::<io::Result<_>>()?,
        waves.iter().map(|n| WaveBank::open(&path(n)?)).collect::<io::Result<_>>()?,
    ))
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn clip(data: Vec<u8>) -> Clip {
        Clip { data: data.into(), rate: 44100.0, channels: 1, block: 70 }
    }

    #[test]
    fn volume_en_decibels() {
        assert!(decibels(180).abs() < 0.1);
        assert_eq!(decibels(0), -96.0);
        assert!((decibels(214) - 3.0).abs() < 0.1);
    }

    #[test]
    fn courbe_point_par_point() {
        let c = Curve { variable: "Distance".into(), knob: Knob::Volume, points: vec![(0.0, 0.0, 0), (100.0, -1000.0, 0), (200.0, -9600.0, 0), (200.0, -9600.0, 0)] };
        assert_eq!([-5.0, 50.0, 100.0, 900.0].map(|x| c.at(x)), [0.0, -500.0, -1000.0, -9600.0]);
        // Volume_Cue : à mi-course, le son n'a presque rien perdu.
        let c = Curve { points: vec![(0.0, -9600.0, 3), (1.0, 100.0, 0), (2.0, 600.0, 2)], ..c };
        assert!((c.at(0.5) + 732.0).abs() < 1.0);
    }

    #[test]
    fn tirage_sans_reprise() {
        let w = |index| Wave { bank: 0, index, weight: 255 };
        let waves = [w(1), w(2), w(3)];
        assert_eq!(pick(&waves, Order::NoRepeat, Some(w(1)), 0.0), Some(w(2)));
        assert_eq!(pick(&waves, Order::NoRepeat, Some(w(3)), 0.99), Some(w(2)));
        assert_eq!(pick(&waves[..1], Order::NoRepeat, Some(w(1)), 0.5), Some(w(1)));
        assert_eq!(pick(&waves, Order::Random, Some(w(1)), 0.0), Some(w(1)));
        assert_eq!((pick(&waves, Order::Ordered, None, 0.9), pick(&waves, Order::FromRandom, Some(w(3)), 0.9)), (Some(w(1)), Some(w(1))));
    }

    #[test]
    fn un_bloc_silencieux() {
        // Pas de 16, échantillons de départ 100 puis 200, écarts nuls.
        let mut data = vec![0u8, 16, 0, 200, 0, 100, 0];
        data.extend([0; 63]);
        let clip = clip(data);
        let mut out = vec![];
        clip.decode(0, &mut out);
        assert_eq!((out.len(), clip.span()), (128, 128));
        assert_eq!((out[0], out[1], out[127]), (100.0 / 32768.0, 200.0 / 32768.0, 200.0 / 32768.0));
    }
}
