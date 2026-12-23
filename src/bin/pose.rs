
use xnb2png::render::{self, Sprite};
use xnb2png::{anim, tdict, xnb};
use std::collections::HashMap;
use std::error::Error;
use std::fs::{self, File};
use std::io::BufWriter;
use std::path::{Path, PathBuf};

const FPS: u16 = 30;

/// Charge les pièces : découpes de l'atlas, ou textures séparées hors dictionnaire.
fn load_sprites(
    anim: &anim::Animation,
    dictionary: &Path,
    textures_dir: &Path,
) -> Result<HashMap<String, Sprite>, Box<dyn Error>> {
    let dict = tdict::read(&fs::read(dictionary)?)?;
    let atlas_path = dictionary.with_file_name(format!("{}.xnb", dict.atlas));
    let atlas = xnb::read_texture(&fs::read(atlas_path)?)?;
    let mut sprites = HashMap::new();
    for r in &anim.textures {
        let sprite = if r.in_dictionary {
            let b = dict.entries.get(&r.name).ok_or_else(|| format!("absente du dictionnaire : {}", r.name))?;
            let image = atlas.crop(b.rect).ok_or_else(|| format!("découpe hors atlas : {}", r.name))?;
            Sprite { image, origin: b.origin }
        } else {
            let Ok(data) = fs::read(textures_dir.join(format!("{}.xnb", r.name))) else {
                eprintln!("texture absente : {}", r.name);
                continue;
            };
            let image = xnb::read_texture(&data)?;
            // Comme DeminaRuntime : centre, en division entière.
            let origin = ((image.width / 2) as f32, (image.height / 2) as f32);
            Sprite { image, origin }
        };
        sprites.insert(r.name.clone(), sprite);
    }
    Ok(sprites)
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let [animation, dictionary, textures_dir, output] = &args[..] else {
        return Err("usage : pose <animation.xnb> <tdict.xnb> <dossier_textures> <sortie.png>".into());
    };
    let anim = anim::read(&fs::read(animation)?)?;
    let sprites = load_sprites(&anim, dictionary, textures_dir)?;

    // Plusieurs images clés : PNG animé, sinon image fixe.
    let frames = if anim.keyframes.len() > 1 {
        (anim.duration() * f32::from(FPS)).round().max(1.0) as u32
    } else {
        1
    };
    let size = render::SIZE as u32;
    let mut enc = png::Encoder::new(BufWriter::new(File::create(output)?), size, size);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    if frames > 1 {
        enc.set_animated(frames, 0)?;
        enc.set_frame_delay(1, FPS)?;
    }
    let mut writer = enc.write_header()?;
    for f in 0..frames {
        writer.write_image_data(&render::render(&anim, f as f32 / f32::from(FPS), &sprites))?;
    }
    writer.finish()?;
    println!("{} os, {} image(s) clé(s), {frames} image(s) rendue(s)", anim.keyframes[0].bones.len(), anim.keyframes.len());
    Ok(())
}
