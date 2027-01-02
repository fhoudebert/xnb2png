//! Lecteur minimal de textures XNB (XNA / FNA / MonoGame).
use lzxd::{Lzxd, WindowSize};
use std::io::{self, Error, ErrorKind};

pub struct Texture {
    pub width: u32,
    pub height: u32,
    /// RGBA 8 bits, alpha prémultiplié (tel que stocké par XNA).
    pub rgba: Vec<u8>,
}

/// Décompresse DXT1, DXT3 ou DXT5 (BC1 à BC3).
fn dxt(data: &[u8], width: usize, height: usize, kind: u8) -> Vec<u8> {
    let mut out = vec![0; width * height * 4];
    let size = if kind == 1 { 8 } else { 16 };
    let across = width.div_ceil(4);
    for (i, block) in data.chunks_exact(size).enumerate() {
        let (bx, by) = (i % across * 4, i / across * 4);
        let colors = &block[size - 8..];
        let c0 = u16::from_le_bytes([colors[0], colors[1]]);
        let c1 = u16::from_le_bytes([colors[2], colors[3]]);
        let rgb = |c: u16| [u32::from(c >> 11) * 255 / 31, u32::from(c >> 5 & 63) * 255 / 63, u32::from(c & 31) * 255 / 31];
        let (a, b) = (rgb(c0), rgb(c1));
        let mix = |x: u32, y: u32| [0, 1, 2].map(|k| (a[k] * x + b[k] * y) / (x + y));
        // En DXT1, c0 <= c1 donne une couleur moyenne et un pixel transparent.
        let punch = kind == 1 && c0 <= c1;
        let palette = if punch { [a, b, mix(1, 1), [0; 3]] } else { [a, b, mix(2, 1), mix(1, 2)] };
        let indices = u32::from_le_bytes([colors[4], colors[5], colors[6], colors[7]]);
        let alpha_bits = if kind == 1 { 0 } else { u64::from_le_bytes(block[..8].try_into().unwrap()) };
        for p in 0..16 {
            let (x, y) = (bx + p % 4, by + p / 4);
            if x >= width || y >= height {
                continue;
            }
            let index = (indices >> (2 * p) & 3) as usize;
            let alpha = match kind {
                3 => (alpha_bits >> (4 * p) & 15) as u32 * 17,
                5 => {
                    let (a0, a1) = (u32::from(block[0]), u32::from(block[1]));
                    match (alpha_bits >> (16 + 3 * p) & 7) as u32 {
                        0 => a0,
                        1 => a1,
                        n if a0 > a1 => ((8 - n) * a0 + (n - 1) * a1) / 7,
                        6 => 0,
                        7 => 255,
                        n => ((6 - n) * a0 + (n - 1) * a1) / 5,
                    }
                }
                _ if punch && index == 3 => 0,
                _ => 255,
            };
            let [r, g, b] = palette[index];
            out[(y * width + x) * 4..][..4].copy_from_slice(&[r as u8, g as u8, b as u8, alpha as u8]);
        }
    }
    out
}

impl Texture {
    /// Copie le rectangle [x, y, largeur, hauteur], ou None s'il dépasse l'image.
    pub fn crop(&self, rect: [i32; 4]) -> Option<Texture> {
        let [x, y, w, h] = rect.map(|v| u32::try_from(v).ok());
        let (x, y, width, height) = (x?, y?, w?, h?);
        if x.checked_add(width)? > self.width || y.checked_add(height)? > self.height {
            return None;
        }
        let mut rgba = Vec::new();
        for row in y..y + height {
            let start = (row as usize * self.width as usize + x as usize) * 4;
            rgba.extend_from_slice(&self.rgba[start..start + width as usize * 4]);
        }
        Some(Texture { width, height, rgba })
    }
}

pub(crate) fn bad(msg: impl Into<String>) -> Error {
    Error::new(ErrorKind::InvalidData, msg.into())
}

/// Curseur de lecture : chaque accès est vérifié, un fichier tronqué donne une erreur.
pub(crate) struct Reader<'a> {
    pub(crate) data: &'a [u8],
}

impl<'a> Reader<'a> {
    pub(crate) fn bytes(&mut self, n: usize) -> io::Result<&'a [u8]> {
        if n > self.data.len() {
            return Err(bad("fichier tronqué"));
        }
        let (head, tail) = self.data.split_at(n);
        self.data = tail;
        Ok(head)
    }
    pub(crate) fn u8(&mut self) -> io::Result<u8> {
        Ok(self.bytes(1)?[0])
    }
    fn u16_be(&mut self) -> io::Result<usize> {
        Ok(u16::from_be_bytes(self.bytes(2)?.try_into().unwrap()) as usize)
    }
    pub(crate) fn u32(&mut self) -> io::Result<u32> {
        Ok(u32::from_le_bytes(self.bytes(4)?.try_into().unwrap()))
    }
    /// Chaîne .NET : longueur en 7 bits puis UTF-8.
    pub(crate) fn string(&mut self) -> io::Result<String> {
        let len = self.varint()? as usize;
        String::from_utf8(self.bytes(len)?.to_vec()).map_err(|_| bad("chaîne non UTF-8"))
    }
    pub(crate) fn i32(&mut self) -> io::Result<i32> {
        Ok(self.u32()? as i32)
    }
    pub(crate) fn f32(&mut self) -> io::Result<f32> {
        Ok(f32::from_bits(self.u32()?))
    }
    pub(crate) fn i64(&mut self) -> io::Result<i64> {
        Ok(i64::from_le_bytes(self.bytes(8)?.try_into().unwrap()))
    }
    pub(crate) fn f64(&mut self) -> io::Result<f64> {
        Ok(f64::from_bits(self.i64()? as u64))
    }
    pub(crate) fn bool(&mut self) -> io::Result<bool> {
        Ok(self.u8()? != 0)
    }
    /// Entier « 7 bits » de .NET.
    pub(crate) fn varint(&mut self) -> io::Result<u32> {
        let mut value = 0;
        for shift in (0..35).step_by(7) {
            let b = self.u8()?;
            value |= u32::from(b & 0x7F) << shift;
            if b & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err(bad("entier 7 bits invalide"))
    }
}

/// Décompresse le flux LZX découpé en blocs propre à XNB.
fn decompress(data: &[u8], size: usize) -> io::Result<Vec<u8>> {
    let mut input = Reader { data };
    let mut lzx = Lzxd::new(WindowSize::KB64);
    let mut out = Vec::new();
    while out.len() < size {
        // En-tête : 0xFF, taille décodée, taille compressée ; sinon taille compressée seule.
        let (frame, block) = if input.data.first() == Some(&0xFF) {
            input.u8()?;
            (input.u16_be()?, input.u16_be()?)
        } else {
            (0x8000, input.u16_be()?)
        };
        if frame == 0 || block == 0 {
            break;
        }
        let chunk = input.bytes(block)?;
        let decoded = lzx
            .decompress_next(chunk, frame)
            .map_err(|e| bad(format!("LZX : {e:?}")))?;
        out.extend_from_slice(decoded);
    }
    if out.len() != size {
        return Err(bad(format!("taille décompressée {} au lieu de {size}", out.len())));
    }
    Ok(out)
}

/// Ouvre un XNB : renvoie la table des lecteurs de types et les données qui la suivent.
pub fn open(file: &[u8]) -> io::Result<(Vec<String>, Vec<u8>)> {
    let mut header = Reader { data: file };
    if header.bytes(3)? != b"XNB" {
        return Err(bad("ce n'est pas un fichier XNB"));
    }
    let _platform = header.u8()?;
    let version = header.u8()?;
    let flags = header.u8()?;
    if version != 5 {
        return Err(bad(format!("version XNB {version} non gérée")));
    }
    let _file_size = header.u32()?;

    let body = if flags & 0x80 != 0 {
        let size = header.u32()? as usize;
        decompress(header.data, size)?
    } else if flags & 0x40 != 0 {
        return Err(bad("compression LZ4 non gérée"));
    } else {
        header.data.to_vec()
    };

    let mut r = Reader { data: &body };
    let mut readers = Vec::new();
    for _ in 0..r.varint()? {
        readers.push(r.string()?);
        r.u32()?; // version du lecteur
    }
    let _shared_resources = r.varint()?;
    Ok((readers, r.data.to_vec()))
}

/// Une image de notre dossier Bonus : PNG, 8 bits par canal ; l'alpha est prémultiplié, comme dans les XNB.
fn read_png(file: &[u8]) -> io::Result<Texture> {
    let mut decoder = png::Decoder::new(io::Cursor::new(file));
    decoder.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut reader = decoder.read_info()?;
    let mut data = vec![0; reader.output_buffer_size().ok_or_else(|| bad("PNG trop grand"))?];
    let info = reader.next_frame(&mut data)?;
    let step = info.color_type.samples();
    let rgba = data[..info.buffer_size()].chunks_exact(step).flat_map(|p| {
        let a = p[step - 1];
        let c = |v: u8| (u16::from(v) * u16::from(a) / 255) as u8;
        if step == 4 { [c(p[0]), c(p[1]), c(p[2]), a] } else { [c(p[0]), c(p[0]), c(p[0]), a] }
    }).collect();
    Ok(Texture { width: info.width, height: info.height, rgba })
}

pub fn read_texture(file: &[u8]) -> io::Result<Texture> {
    if file.starts_with(b"\x89PNG") {
        return read_png(file);
    }
    let (readers, body) = open(file)?;
    if !readers.first().is_some_and(|n| n.contains("Texture2DReader")) {
        return Err(bad("ce XNB ne contient pas une texture 2D"));
    }
    let mut r = Reader { data: &body };
    if r.varint()? == 0 {
        return Err(bad("objet principal vide"));
    }
    let format = r.u32()?;
    let width = r.u32()?;
    let height = r.u32()?;
    let _mip_count = r.u32()?;
    let len = r.u32()? as usize; // premier niveau de mipmap seulement
    if width == 0 || height == 0 || width > 16384 || height > 16384 {
        return Err(bad("dimensions de texture invalides"));
    }
    let data = r.bytes(len)?;
    let (w, h) = (width as usize, height as usize);
    let blocks = w.div_ceil(4) * h.div_ceil(4);
    let rgba = match format {
        0 if len == w * h * 4 => data.to_vec(),
        4 if len == blocks * 8 => dxt(data, w, h, 1),
        5 if len == blocks * 16 => dxt(data, w, h, 3),
        6 if len == blocks * 16 => dxt(data, w, h, 5),
        _ => return Err(bad(format!("format de surface {format} ou taille non gérés"))),
    };
    Ok(Texture { width, height, rgba })
}
