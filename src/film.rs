//! Les vidéos du jeu (PlayVideo.cs) : images Theora et son Vorbis, entrelacés dans un fichier Ogg.
use crate::sound::{Reel, RATE};
use crate::xnb::Texture;
use lewton::audio::{read_audio_packet_generic, PreviousWindowRight};
use lewton::header::{read_header_ident, read_header_setup, IdentHeader, SetupHeader};
use lewton::samples::InterleavedSamples;
use ogg::reading::PacketReader;
use std::collections::VecDeque;
use std::error::Error;
use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use theora_rs::{DecoderContext, HeaderParser, OggPacket};

/// Son décodé d'avance, en secondes.
const AHEAD: f64 = 0.5;

pub struct Film {
    reader: PacketReader<BufReader<File>>,
    /// Tout le fichier est lu.
    dry: bool,
    image: u32,
    decoder: DecoderContext,
    /// Images encore comprimées, et combien on en a décodé.
    frames: VecDeque<OggPacket>,
    shown: u32,
    /// Durée d'une image, et temps écoulé.
    each: f64,
    clock: f64,
    voice: Option<Voice>,
}

struct Voice {
    serial: u32,
    ident: IdentHeader,
    setup: SetupHeader,
    before: PreviousWindowRight,
    /// Secondes de son déjà données, place dans le son entre deux échantillons, et le dernier.
    given: f64,
    at: f64,
    last: [f32; 2],
}

impl Voice {
    /// Décode un paquet, à la cadence du mélangeur.
    fn feed(&mut self, data: &[u8], reel: &mut Reel) -> Result<(), Box<dyn Error>> {
        let heard: InterleavedSamples<f32> = read_audio_packet_generic(&self.ident, &self.setup, data, &mut self.before)?;
        let (rate, channels) = (f64::from(self.ident.audio_sample_rate), heard.channel_count.max(1));
        let step = rate / RATE as f64;
        for frame in heard.samples.chunks_exact(channels) {
            let now = [frame[0], frame[channels.min(2) - 1]];
            while self.at < 1.0 {
                let u = self.at as f32;
                reel.samples.push_back([0, 1].map(|i| self.last[i] + (now[i] - self.last[i]) * u));
                self.at += step;
            }
            self.at -= 1.0;
            self.last = now;
        }
        self.given += (heard.samples.len() / channels) as f64 / rate;
        Ok(())
    }
}

impl Film {
    pub fn open(path: &Path) -> Result<Film, Box<dyn Error>> {
        let mut reader = PacketReader::new(BufReader::new(File::open(path)?));
        let (mut parser, mut image, mut sound) = (HeaderParser::new(), None, None);
        let (mut ident, mut setup): (Option<IdentHeader>, Option<SetupHeader>) = (None, None);
        let mut heard = 0;
        // Les en-têtes des deux flux précèdent toute image et tout son.
        while !parser.is_ready() || (sound.is_some() && setup.is_none()) {
            let packet = reader.read_packet()?.ok_or("vidéo sans image")?;
            let serial = packet.stream_serial();
            if packet.data.starts_with(b"\x80theora") && image.is_none() {
                image = Some(serial);
            } else if packet.data.starts_with(b"\x01vorbis") && sound.is_none() {
                sound = Some(serial);
            }
            if Some(serial) == image {
                parser.push(&wrap(packet))?;
            } else if Some(serial) == sound {
                heard += 1;
                match (heard, &ident) {
                    (1, _) => ident = Some(read_header_ident(&packet.data)?),
                    (3, Some(i)) => setup = Some(read_header_setup(&packet.data, i.audio_channels, (i.blocksize_0, i.blocksize_1))?),
                    _ => {}
                }
            }
        }
        let info = &parser.info;
        let each = f64::from(info.fps_denominator.max(1)) / f64::from(info.fps_numerator.max(1));
        let voice = sound.zip(ident).zip(setup).map(|((serial, ident), setup)| Voice { serial, ident, setup, before: PreviousWindowRight::new(), given: 0.0, at: 0.0, last: [0.0; 2] });
        Ok(Film { reader, dry: false, image: image.ok_or("vidéo sans image")?, decoder: parser.decoder()?, frames: VecDeque::new(), shown: 0, each, clock: 0.0, voice })
    }

    /// Avance de tant de secondes. Rend la nouvelle image, s'il en faut une ; le son part dans `reel`.
    pub fn advance(&mut self, seconds: f64, reel: &mut Reel) -> Result<Option<Texture>, Box<dyn Error>> {
        self.clock += seconds;
        let due = (self.clock / self.each) as u32 + 1;
        while !self.dry && ((self.frames.len() as u32) < due.saturating_sub(self.shown) || self.voice.as_ref().is_some_and(|v| v.given < self.clock + AHEAD)) {
            let Some(packet) = self.reader.read_packet()? else {
                self.dry = true;
                break;
            };
            if packet.stream_serial() == self.image {
                self.frames.push_back(wrap(packet));
            } else if let Some(voice) = self.voice.as_mut().filter(|v| v.serial == packet.stream_serial()) {
                voice.feed(&packet.data, reel)?;
            }
        }
        // En retard, on décode tout (chaque image part de la précédente) et l'on ne montre que la dernière.
        let mut fresh = false;
        while self.shown < due {
            let Some(packet) = self.frames.pop_front() else { break };
            self.shown += 1;
            // Un paquet vide répète l'image d'avant.
            fresh |= !packet.packet.is_empty();
            self.decoder.packetin(&packet)?;
        }
        if fresh { self.picture().map(Some) } else { Ok(None) }
    }

    /// Plus rien à montrer.
    pub fn over(&self) -> bool {
        self.dry && self.frames.is_empty() && self.clock >= f64::from(self.shown) * self.each
    }

    /// YUVToRGBAEffect de FNA : BT.709, de 16 à 235.
    fn picture(&self) -> Result<Texture, Box<dyn Error>> {
        let info = &self.decoder.info;
        let (left, top, width, height) = (info.pic_x as usize, info.pic_y as usize, info.pic_width as usize, info.pic_height as usize);
        let planes = self.decoder.ycbcr_ref()?;
        // Les plans de couleur sont souvent deux fois plus petits.
        let shift = |p: usize| (usize::from(planes[p].width < planes[0].width), usize::from(planes[p].height < planes[0].height));
        let row = |p: usize, y: usize| {
            let (x, y) = (left >> shift(p).0, (y + top) >> shift(p).1);
            let plane = &planes[p];
            &plane.data[(plane.data_offset as isize + y as isize * plane.stride as isize) as usize + x..]
        };
        let half = shift(1).0;
        let mut rgba = Vec::with_capacity(width * height * 4);
        for y in 0..height {
            let (luma, blue, red) = (row(0, y), row(1, y), row(2, y));
            for x in 0..width {
                // En 16.16.
                let l = (i32::from(luma[x]) - 16) * 76309 + 32768;
                let (u, v) = (i32::from(blue[x >> half]) - 128, i32::from(red[x >> half]) - 128);
                let clip = |c: i32| (c >> 16).clamp(0, 255) as u8;
                rgba.extend_from_slice(&[clip(l + 117504 * v), clip(l - 13959 * u - 34931 * v), clip(l + 138412 * u), 255]);
            }
        }
        Ok(Texture { width: width as u32, height: height as u32, rgba })
    }
}

fn wrap(packet: ogg::Packet) -> OggPacket {
    OggPacket { b_o_s: packet.first_in_stream(), e_o_s: packet.last_in_stream(), granulepos: packet.absgp_page() as i64, packetno: 0, packet: packet.data }
}
