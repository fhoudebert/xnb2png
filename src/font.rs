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

    /// Avance fixée à la main, pour une lettre dont la queue passe sous la suivante.
    pub fn tuck(&mut self, c: char, advance: f32) {
        if let Some(i) = self.chars.iter().position(|&x| x == c) {
            let k = &mut self.glyphs[i].kerning;
            k[1] = advance - k[0] - k[2] - self.spacing;
        }
    }

    /// Dessine les lettres accentuées du français qui manquent à cette police, sous les autres dans
    /// la texture : la lettre nue, et les traits de son accent.
    pub fn accent(&mut self, texture: &mut Texture) {
        type Stroke = [(f32, f32); 2];
        // Du milieu de la lettre, en part de la hauteur laissée à l'accent ; la cédille est dessous.
        const ACUTE: &[Stroke] = &[[(-0.2, 0.65), (0.35, 0.15)]];
        const GRAVE: &[Stroke] = &[[(0.2, 0.65), (-0.35, 0.15)]];
        const HAT: &[Stroke] = &[[(-0.5, 0.65), (0.0, 0.15)], [(0.0, 0.15), (0.5, 0.65)]];
        const HOOK: &[Stroke] = &[[(0.0, 0.0), (-0.05, 0.3)], [(-0.05, 0.3), (0.25, 0.5)], [(0.25, 0.5), (-0.25, 0.75)]];
        const LETTERS: [(char, char, &[Stroke]); 22] = [
            ('É', 'E', ACUTE), ('È', 'E', GRAVE), ('Ê', 'E', HAT), ('À', 'A', GRAVE), ('Â', 'A', HAT), ('Î', 'I', HAT), ('Ô', 'O', HAT), ('Ù', 'U', GRAVE), ('Û', 'U', HAT), ('Ç', 'C', HOOK), ('Ï', 'I', HAT),
            ('é', 'e', ACUTE), ('è', 'e', GRAVE), ('ê', 'e', HAT), ('à', 'a', GRAVE), ('â', 'a', HAT), ('î', 'i', HAT), ('ô', 'o', HAT), ('ù', 'u', GRAVE), ('û', 'u', HAT), ('ç', 'c', HOOK), ('ï', 'i', HAT),
        ];
        let width = texture.width as usize;
        let mut at = (0, texture.height as usize);
        let mut bottom = at.1;
        for (c, plain, strokes) in LETTERS {
            let Some(i) = self.chars.iter().position(|&x| x == plain).filter(|_| !self.chars.contains(&c)) else { continue };
            let g = &self.glyphs[i];
            let [x, y, w, h] = g.rect.map(|v| v as usize);
            let (below, room) = (strokes.len() == 3, (h as f32 * 0.4).ceil());
            // Le chapeau dépasse d'une lettre aussi mince que le I.
            let side = (room * 0.7 - w as f32 / 2.0).max(0.0).ceil();
            let (wide, tall) = (w + 2 * side as usize, h + room as usize);
            if at.0 + wide > width {
                at = (0, bottom);
            }
            bottom = bottom.max(at.1 + tall + 1);
            texture.rgba.resize(width * bottom * 4, 0);
            let (top, skip) = (if below { h as f32 } else { 0.0 }, if below { 0 } else { room as usize });
            for row in 0..h {
                let from = ((y + row) * width + x) * 4;
                let to = ((at.1 + skip + row) * width + at.0 + side as usize) * 4;
                texture.rgba.copy_within(from..from + w * 4, to);
            }
            let (middle, thick) = (wide as f32 / 2.0, h as f32 * 0.055);
            for (py, px) in (0..tall).flat_map(|py| (0..wide).map(move |px| (py, px))) {
                let p = (px as f32 + 0.5, py as f32 + 0.5);
                let near = strokes.iter().map(|s| {
                    let [a, b] = s.map(|(x, y)| (middle + x * room, top + y * room));
                    let (d, v) = ((b.0 - a.0, b.1 - a.1), (p.0 - a.0, p.1 - a.1));
                    let t = ((v.0 * d.0 + v.1 * d.1) / (d.0 * d.0 + d.1 * d.1)).clamp(0.0, 1.0);
                    (v.0 - t * d.0).hypot(v.1 - t * d.1)
                });
                let ink = ((thick + 0.5 - near.fold(f32::MAX, f32::min)).clamp(0.0, 1.0) * 255.0) as u8;
                let to = ((at.1 + py) * width + at.0 + px) * 4;
                texture.rgba[to..to + 4].iter_mut().for_each(|v| *v = (*v).max(ink));
            }
            let crop = [g.crop[0] - side, g.crop[1] - skip as f32, g.crop[2], g.crop[3]];
            self.chars.push(c);
            self.glyphs.push(Glyph { rect: [at.0 as f32, at.1 as f32, wide as f32, tall as f32], crop, kerning: g.kerning });
            at.0 += wide + 1;
        }
        texture.height = bottom as u32;
        self.size.1 = bottom as f32;
    }

    /// La police du jeu n'a pas toujours les accents : on retombe sur la lettre nue. Une espace
    /// insécable a la largeur d'une espace.
    fn glyph(&self, c: char) -> Option<&Glyph> {
        let plain = match c {
            'é' | 'è' | 'ê' => 'e',
            'É' | 'È' | 'Ê' => 'E',
            'à' | 'â' => 'a',
            'À' | 'Â' => 'A',
            'Î' => 'I',
            'Ç' => 'C',
            'î' | 'ï' => 'i',
            'ô' => 'o',
            'ù' | 'û' => 'u',
            'ç' => 'c',
            '’' => '\'',
            '\u{a0}' => ' ',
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
