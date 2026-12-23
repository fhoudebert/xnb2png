//! Lecteur minimal de textures XNB (XNA / FNA / MonoGame).
use lzxd::{Lzxd, WindowSize};
use std::io::{self, Error, ErrorKind};

pub struct Texture {
    pub width: u32,
    pub height: u32,
    /// RGBA 8 bits, alpha prémultiplié (tel que stocké par XNA).
    pub rgba: Vec<u8>,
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

pub fn read_texture(file: &[u8]) -> io::Result<Texture> {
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
    if format != 0 {
        return Err(bad(format!("format de surface {format} non géré (seul Color l'est)")));
    }
    let len = r.u32()? as usize; // premier niveau de mipmap seulement
    if u64::from(width) * u64::from(height) * 4 != len as u64 {
        return Err(bad("dimensions incohérentes"));
    }
    Ok(Texture { width, height, rgba: r.bytes(len)?.to_vec() })
}
