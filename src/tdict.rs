//! Dictionnaire de textures Demina : découpes d'un atlas et leurs origines.
use crate::xnb::{self, bad, Reader};
use std::collections::HashMap;
use std::io;

pub struct Bounds {
    /// Rectangle dans l'atlas : x, y, largeur, hauteur.
    pub rect: [i32; 4],
    /// Point de rotation, relatif au rectangle découpé.
    pub origin: (f32, f32),
    /// Taille annoncée de l'image avant découpe.
    pub original: (f32, f32),
}

pub struct TextureDictionary {
    /// Nom de l'atlas, relatif au dossier du dictionnaire.
    pub atlas: String,
    pub entries: HashMap<String, Bounds>,
}

pub fn read(file: &[u8]) -> io::Result<TextureDictionary> {
    let (readers, body) = xnb::open(file)?;
    if !readers.first().is_some_and(|n| n.starts_with("Demina.TextureDictionaryReader")) {
        return Err(bad("pas un dictionnaire de textures"));
    }
    let mut r = Reader { data: &body };
    r.varint()?; // type de l'objet principal
    let _version = r.string()?;
    let atlas = r.string()?;
    r.varint()?; // type Dictionary
    let mut entries = HashMap::new();
    for _ in 0..r.i32()? {
        r.varint()?; // type String
        let name = r.string()?;
        r.varint()?; // type TextureBounds
        r.varint()?; // type Rectangle
        let rect = [r.i32()?, r.i32()?, r.i32()?, r.i32()?];
        let origin = (r.f32()?, r.f32()?);
        let original = (r.f32()?, r.f32()?);
        entries.insert(name, Bounds { rect, origin, original });
    }
    if !r.data.is_empty() {
        return Err(bad(format!("{} octet(s) non lus", r.data.len())));
    }
    Ok(TextureDictionary { atlas, entries })
}
