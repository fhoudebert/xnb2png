//! SpriteFont XNA (Content/font.xnb) et info-bulles.
use crate::scene::{Mode, Vertex};
use crate::xnb::{self, bad, Reader, Texture};
use std::io;

pub struct Glyph {
    /// Rectangle dans la texture, puis décalage et taille de la case.
    rect: [f32; 4],
    crop: [f32; 4],
    kerning: [f32; 3],
}

pub struct Font {
    pub line: f32,
    spacing: f32,
    chars: Vec<char>,
    glyphs: Vec<Glyph>,
    size: (f32, f32),
}

/// Décompresse DXT3 (BC2) : 4 bits d'alpha par pixel puis deux couleurs RGB565.
fn dxt3(data: &[u8], width: usize, height: usize) -> Vec<u8> {
    let mut out = vec![0; width * height * 4];
    for (i, block) in data.chunks_exact(16).enumerate() {
        let (bx, by) = (i % width.div_ceil(4) * 4, i / width.div_ceil(4) * 4);
        let alpha = u64::from_le_bytes(block[..8].try_into().unwrap());
        let color = |o: usize| {
            let c = u16::from_le_bytes([block[o], block[o + 1]]);
            [(c >> 11) as u32 * 255 / 31, (c >> 5 & 63) as u32 * 255 / 63, (c & 31) as u32 * 255 / 31]
        };
        let (a, b) = (color(8), color(10));
        let mix = |x: u32, y: u32| [0, 1, 2].map(|k| (a[k] * x + b[k] * y) / 3);
        let palette = [a, b, mix(2, 1), mix(1, 2)];
        let indices = u32::from_le_bytes(block[12..].try_into().unwrap());
        for p in 0..16 {
            let (x, y) = (bx + p % 4, by + p / 4);
            if x < width && y < height {
                let [r, g, bl] = palette[(indices >> (2 * p) & 3) as usize];
                let a = (alpha >> (4 * p) & 15) as u32 * 17;
                out[(y * width + x) * 4..][..4].copy_from_slice(&[r as u8, g as u8, bl as u8, a as u8]);
            }
        }
    }
    out
}

fn character(r: &mut Reader) -> io::Result<char> {
    let first = r.u8()?;
    let extra = match first {
        0..=0x7F => 0,
        0xC0..=0xDF => 1,
        0xE0..=0xEF => 2,
        _ => 3,
    };
    let mut bytes = vec![first];
    bytes.extend_from_slice(r.bytes(extra)?);
    std::str::from_utf8(&bytes).ok().and_then(|s| s.chars().next()).ok_or_else(|| bad("caractère invalide"))
}

/// Lit la police et la texture de ses lettres.
pub fn read(file: &[u8]) -> io::Result<(Font, Texture)> {
    let (readers, body) = xnb::open(file)?;
    if !readers.first().is_some_and(|n| n.contains("SpriteFontReader")) {
        return Err(bad("ce XNB n'est pas une police"));
    }
    let mut r = Reader { data: &body };
    r.varint()?; // SpriteFont
    r.varint()?; // Texture2D
    let format = r.u32()?;
    let (width, height) = (r.u32()?, r.u32()?);
    let mips = r.u32()?;
    let mut pixels = None;
    for _ in 0..mips {
        let len = r.u32()? as usize;
        let data = r.bytes(len)?;
        pixels.get_or_insert(data);
    }
    let data = pixels.ok_or_else(|| bad("police sans image"))?;
    if width == 0 || height == 0 || width > 4096 || height > 4096 {
        return Err(bad("dimensions de police invalides"));
    }
    let rgba = match format {
        0 if data.len() == (width * height * 4) as usize => data.to_vec(),
        5 => dxt3(data, width as usize, height as usize),
        _ => return Err(bad(format!("format de police {format} non géré"))),
    };
    let list = |r: &mut Reader| -> io::Result<i32> {
        r.varint()?;
        r.i32()
    };
    let rects = |r: &mut Reader| -> io::Result<Vec<[f32; 4]>> {
        (0..list(r)?).map(|_| Ok([r.i32()? as f32, r.i32()? as f32, r.i32()? as f32, r.i32()? as f32])).collect()
    };
    let (boxes, crops) = (rects(&mut r)?, rects(&mut r)?);
    let chars = (0..list(&mut r)?).map(|_| character(&mut r)).collect::<io::Result<Vec<_>>>()?;
    let line = r.i32()? as f32;
    let spacing = r.f32()?;
    let kerning = (0..list(&mut r)?).map(|_| Ok([r.f32()?, r.f32()?, r.f32()?])).collect::<io::Result<Vec<_>>>()?;
    if boxes.len() != chars.len() || crops.len() != chars.len() || kerning.len() != chars.len() {
        return Err(bad("tables de police incohérentes"));
    }
    let glyphs = boxes.into_iter().zip(crops).zip(kerning).map(|((rect, crop), kerning)| Glyph { rect, crop, kerning }).collect();
    let size = (width as f32, height as f32);
    Ok((Font { line, spacing, chars, glyphs, size }, Texture { width, height, rgba }))
}

impl Font {
    /// Une police sans lettres, pour les essais.
    #[cfg(test)]
    pub(crate) fn blank(line: f32) -> Font {
        Font { line, spacing: 0.0, chars: vec![], glyphs: vec![], size: (1.0, 1.0) }
    }

    /// La police du jeu n'a pas toujours les accents : on retombe sur la lettre nue.
    fn glyph(&self, c: char) -> Option<&Glyph> {
        let plain = match c {
            'é' | 'è' | 'ê' => 'e',
            'É' | 'È' => 'E',
            'à' | 'â' => 'a',
            'î' | 'ï' => 'i',
            'ô' => 'o',
            'ù' | 'û' => 'u',
            'ç' => 'c',
            '’' => '\'',
            other => other,
        };
        let find = |c| self.chars.iter().position(|&x| x == c).map(|i| &self.glyphs[i]);
        find(c).or_else(|| find(plain))
    }

    /// Lettres placées : (glyphe, abscisse de sa case) et largeur totale, en pixels de police.
    fn layout(&self, text: &str) -> (Vec<(&Glyph, f32)>, f32) {
        let mut x = 0.0;
        let letters = text
            .chars()
            .filter_map(|c| self.glyph(c))
            .map(|g| {
                let at = x + g.kerning[0];
                x = at + g.kerning[1] + g.kerning[2] + self.spacing;
                (g, at)
            })
            .collect();
        (letters, x)
    }

    pub fn width(&self, text: &str) -> f32 {
        self.layout(text).1
    }

    /// Lettres dessinées à partir de `at` (pixels d'écran, coin haut-gauche).
    pub fn write(&self, text: &str, at: (f32, f32), screen: (f32, f32), scale: f32, image: usize, color: [f32; 4], mode: Mode) -> Vec<(usize, [Vertex; 6])> {
        let letter = |(g, x): (&Glyph, f32)| {
            let [rx, ry, rw, rh] = g.rect;
            let place = [at.0 + (x + g.crop[0]) * scale, at.1 + g.crop[1] * scale, rw * scale, rh * scale];
            let uv = [rx / self.size.0, ry / self.size.1, rw / self.size.0, rh / self.size.1];
            quad(image, place, uv, screen, color, mode)
        };
        self.layout(text).0.into_iter().map(letter).collect()
    }
}

pub(crate) fn quad(image: usize, [x, y, w, h]: [f32; 4], [u, v, uw, vh]: [f32; 4], screen: (f32, f32), color: [f32; 4], mode: Mode) -> (usize, [Vertex; 6]) {
    let corner = |cx: f32, cy: f32| Vertex {
        position: [(x + w * cx) / screen.0 * 2.0 - 1.0, 1.0 - (y + h * cy) / screen.1 * 2.0],
        uv: [u + uw * cx, v + vh * cy],
        color,
        mode: mode as u32,
    };
    let q = [corner(0.0, 0.0), corner(1.0, 0.0), corner(0.0, 1.0), corner(1.0, 1.0)];
    (image, [q[0], q[1], q[2], q[2], q[1], q[3]])
}

/// Bulle centrée au-dessus de `anchor` (DrawGameText). `white` : texture unie de 1 pixel.
pub fn bubble(
    font: &Font,
    text: &str,
    anchor: (f32, f32),
    screen: (f32, f32),
    scale: f32,
    image: usize,
    white: usize,
) -> Vec<(usize, [Vertex; 6])> {
    let (w, h) = ((font.width(text) + 10.0) * scale, (font.line + 2.0) * scale);
    let left = (anchor.0 - w / 2.0).clamp(0.0, (screen.0 - w).max(0.0)).round();
    let top = (anchor.1 - h - 8.0 * scale).clamp(0.0, (screen.1 - h).max(0.0)).round();
    // Un fond noir translucide, sans cadre (couleurs prémultipliées).
    let mut quads = vec![quad(white, [left, top, w, h], [0.5, 0.5, 0.0, 0.0], screen, [0.0, 0.0, 0.0, 0.65], Mode::Plain)];
    quads.extend(font.write(text, (left + 5.0 * scale, top + 2.0 * scale), screen, scale, image, [1.0; 4], Mode::Hud));
    quads
}

/// Répliques au-dessus de celui qui parle, sans cacher son visage. Seule la dernière est encore en train de s'écrire.
pub fn speech(font: &Font, lines: &[String], anchor: (f32, f32), screen: (f32, f32), scale: f32, image: usize, white: usize) -> Vec<(usize, [Vertex; 6])> {
    let Some(widest) = lines.iter().map(|l| font.width(l)).reduce(f32::max).filter(|w| *w > 0.0) else { return vec![] };
    let line = font.line * scale;
    let (w, h) = ((widest + 12.0) * scale, line * lines.len() as f32 + 6.0 * scale);
    let left = (anchor.0 - w / 2.0).clamp(0.0, (screen.0 - w).max(0.0)).round();
    let top = (anchor.1 - h - 14.0 * scale).clamp(0.0, (screen.1 - h).max(0.0)).round();
    let mut quads = vec![quad(white, [left, top, w, h], [0.5, 0.5, 0.0, 0.0], screen, [0.0, 0.0, 0.0, 0.7], Mode::Plain)];
    for (i, text) in lines.iter().enumerate() {
        let at = (left + 6.0 * scale, top + 3.0 * scale + line * i as f32);
        quads.extend(font.write(text, at, screen, scale, image, [1.0; 4], Mode::Hud));
    }
    quads
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bloc_dxt3() {
        // Alpha plein, couleur 0 blanche, tous les pixels sur la couleur 0.
        let mut block = [0_u8; 16];
        block[..10].fill(0xFF);
        assert_eq!(dxt3(&block, 4, 4), vec![255; 64]);
    }
}
