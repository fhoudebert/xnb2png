use xnb2png::xnb;

use std::error::Error;
use std::fs::{self, File};
use std::io::BufWriter;
use std::path::Path;

fn convert(input: &Path, out_dir: &Path) -> Result<(u32, u32), Box<dyn Error>> {
    let mut tex = xnb::read_texture(&fs::read(input)?)?;

    // Le PNG attend un alpha non prémultiplié.
    for px in tex.rgba.chunks_exact_mut(4) {
        let a = u32::from(px[3]);
        if a > 0 {
            for c in &mut px[..3] {
                *c = ((u32::from(*c) * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }

    let name = input.file_stem().ok_or("nom de fichier invalide")?;
    let out = out_dir.join(name).with_extension("png");
    let mut enc = png::Encoder::new(BufWriter::new(File::create(out)?), tex.width, tex.height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header()?;
    writer.write_image_data(&tex.rgba)?;
    writer.finish()?;
    Ok((tex.width, tex.height))
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1);
    let (Some(src), Some(dst)) = (args.next(), args.next()) else {
        return Err("usage : xnb2png <dossier_xnb> <dossier_png>".into());
    };
    fs::create_dir_all(&dst)?;
    let (mut ok, mut failed) = (0, 0);
    for entry in fs::read_dir(src)? {
        let path = entry?.path();
        if path.extension().is_some_and(|e| e == "xnb") {
            match convert(&path, Path::new(&dst)) {
                Ok((w, h)) => {
                    ok += 1;
                    println!("{} : {w}x{h}", path.display());
                }
                Err(e) => {
                    failed += 1;
                    eprintln!("{} : {e}", path.display());
                }
            }
        }
    }
    println!("{ok} convertie(s), {failed} échec(s)");
    Ok(())
}
