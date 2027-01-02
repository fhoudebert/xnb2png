//! Stèles (SIGNPOST) : une citation antique, son image et sa source (SignpostInteract et MessageBoxScreen.Draw).
use crate::font::{quad, Font};
use crate::hud::{wrap, Quad};
use crate::langue::tr;
use crate::scene::Mode;

/// Une stèle posée dans le niveau.
pub struct Stele {
    pub id: i32,
    /// Centre, en pixels, et taille, en unités.
    pub position: (f32, f32),
    pub size: (f32, f32),
    pub text: String,
    pub signature: String,
    /// SignTextureName, puis l'image chargée et sa taille.
    pub picture: String,
    pub image: Option<(usize, (f32, f32))>,
}

/// ScreenManager.textWrap coupe à 75 lettres ; c'est à peu près cette largeur.
const COLUMN: f32 = 830.0;

/// Le cadre noir au milieu de l'écran. `white` : texture unie ; `color` : couleur du niveau.
/// Écart : image et texte grandissent ensemble avec l'écran, et rétrécissent s'ils n'y tiennent pas.
pub fn draw(stele: &Stele, (font, letters): &(Font, usize), white: usize, color: [f32; 4], screen: (f32, f32)) -> Vec<Quad> {
    let lines = wrap(tr(&stele.text), COLUMN, font);
    let signature = tr(&stele.signature);
    let widest = lines.iter().map(|l| font.width(l)).fold(font.width(signature), f32::max);
    let picture = stele.image.map_or((0.0, 0.0), |i| i.1);
    let gap = if stele.image.is_some() { font.line } else { 0.0 };
    // Marges du jeu : 32 et 16 ; la source prend deux lignes, décalée de vingt pixels.
    let wide = widest.max(picture.0) + 64.0 + 20.0;
    let tall = picture.1 + gap + font.line * (lines.len() as f32 + 1.5) + 32.0;
    let scale = (screen.1 / 1080.0).max(0.8).min(screen.1 * 0.95 / tall).min(screen.0 * 0.95 / wide);
    let at = |x: f32, y: f32| (screen.0 / 2.0 + x * scale, screen.1 / 2.0 + (y - tall / 2.0) * scale);
    let ink = [color[0], color[1], color[2]].map(|c| (c * 1.5).min(1.0));
    let ink = [ink[0], ink[1], ink[2], 1.0];
    let (left, top) = at(-wide / 2.0, 0.0);
    let mut quads = vec![quad(white, [left, top, wide * scale, tall * scale], [0.5, 0.5, 0.0, 0.0], screen, [0.0, 0.0, 0.0, 0.9], Mode::Plain)];
    if let Some((image, (w, h))) = stele.image {
        let (x, y) = at(-w / 2.0, 16.0);
        quads.push(quad(image, [x, y, w * scale, h * scale], [0.0, 0.0, 1.0, 1.0], screen, ink, Mode::Plain));
    }
    let first = 16.0 + picture.1 + gap;
    let mut write = |text: &str, x: f32, y: f32| {
        let (x, y) = at(x, y);
        quads.extend(font.write(text, (x.round(), y.round()), screen, scale, *letters, ink, Mode::Hud));
    };
    for (i, line) in lines.iter().enumerate() {
        write(line, -widest / 2.0, first + font.line * i as f32);
    }
    write(signature, widest / 2.0 + 20.0 - font.width(signature), first + font.line * (lines.len() as f32 + 0.25));
    quads
}
