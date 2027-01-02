//! Où est le jeu : l'application trouve toute seule le dossier Content d'une copie installée, et s'en souvient.
use crate::character::find;
use std::fs;
use std::path::{Path, PathBuf};

/// Ce dossier est-il bien celui du jeu ?
pub fn complete(content: &Path) -> bool {
    ["Levels", "Characters", "GameObjects", "UI", "Settings/Singleplayer.xml"].iter().all(|n| find(content, n).is_some())
}

/// Content, à partir du dossier qu'on désigne : lui-même, ou celui du jeu, d'un cran ou deux plus haut.
pub fn within(folder: &Path) -> Option<PathBuf> {
    let mut all = vec![folder.to_path_buf()];
    all.extend(["Content", "game/Content", "Apotheon/Content", "src/Content"].iter().filter_map(|n| find(folder, n)));
    all.into_iter().find(|p| complete(p))
}

/// Les bibliothèques Steam, d'après libraryfolders.vdf : `"path"  "/mnt/jeux"`.
fn libraries(steam: &Path) -> Vec<PathBuf> {
    let text = fs::read_to_string(steam.join("steamapps/libraryfolders.vdf")).unwrap_or_default();
    let path = |line: &str| {
        let mut words = line.split('"').skip(1).step_by(2);
        (words.next()? == "path").then(|| words.next().map(|p| PathBuf::from(p.replace("\\\\", "\\"))))?
    };
    std::iter::once(steam.to_path_buf()).chain(text.lines().filter_map(path)).collect()
}

/// Où chercher, dans l'ordre : à côté du programme, puis là où Steam, GOG et les autres installent les jeux.
fn places(beside: &[PathBuf], home: Option<&Path>) -> Vec<PathBuf> {
    let mut all = beside.to_vec();
    if let Some(home) = home {
        for steam in [".steam/steam", ".local/share/Steam", ".steam/root", ".var/app/com.valvesoftware.Steam/.local/share/Steam", "snap/steam/common/.local/share/Steam"] {
            all.extend(libraries(&home.join(steam)).into_iter().map(|l| l.join("steamapps/common/Apotheon")));
        }
        let shops = ["GOG Games/Apotheon", "Games/Apotheon", "Games/apotheon", "Jeux/Apotheon", "Apotheon", ".local/share/Apotheon", "Games/Heroic/Apotheon"];
        all.extend(shops.iter().map(|d| home.join(d)));
    }
    all.extend(["/opt/Apotheon", "/opt/GOG Games/Apotheon", "/usr/local/games/Apotheon", "/usr/share/games/apotheon"].map(PathBuf::from));
    all
}

/// Le fichier qui retient le dossier choisi.
fn memo(data: &Path) -> PathBuf {
    data.join("dossier-du-jeu")
}

pub fn remember(data: &Path, content: &Path) {
    // Un lien reste un lien : Dialog est à côté de lui, pas forcément à côté de sa cible.
    let content = std::path::absolute(content).unwrap_or_else(|_| content.to_path_buf());
    if let Err(e) = fs::create_dir_all(data).and_then(|()| fs::write(memo(data), content.to_string_lossy().as_bytes())) {
        eprintln!("dossier du jeu non retenu : {e}");
    }
}

/// Cherche Content : la variable APOTHEON_CONTENT, le dossier retenu, puis les endroits habituels.
pub fn search(data: Option<&Path>) -> Option<PathBuf> {
    let set = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    if let Some(told) = set("APOTHEON_CONTENT") {
        return within(&told);
    }
    let kept = data.and_then(|d| fs::read_to_string(memo(d)).ok()).map(|p| PathBuf::from(p.trim()));
    // Dans une AppImage, le programme tourne depuis un dossier passager : c'est l'image elle-même qui compte.
    let program = set("APPIMAGE").or_else(|| std::env::current_exe().ok());
    let mut beside: Vec<PathBuf> = kept.into_iter().collect();
    beside.extend(program.iter().filter_map(|p| p.parent()).map(Path::to_path_buf));
    beside.extend(std::env::current_dir());
    places(&beside, set("HOME").as_deref()).iter().find_map(|p| within(p))
}

/// Le dossier de nos scènes : la variable APOTHEON_BONUS, à côté de Content, du programme ou du projet, dans l'AppImage, ou ici.
pub fn bonus(content: &Path) -> Option<PathBuf> {
    let set = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let program = std::env::current_exe().ok();
    let beside = |p: &Path| p.parent().map(|d| d.join("Bonus"));
    let shared = program.as_deref().and_then(|p| Some(p.parent()?.parent()?.join("share/apotheon/Bonus")));
    let here = std::env::current_dir().ok().map(|d| d.join("Bonus"));
    // cargo range le programme dans target/release, deux dossiers sous le projet.
    let project = program.as_deref().and_then(|p| Some(p.ancestors().nth(3)?.join("Bonus")));
    let all = [set("APOTHEON_BONUS"), beside(content), program.as_deref().and_then(beside), shared, here, project];
    all.into_iter().flatten().find(|p| p.join("scenes.txt").is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(content: &Path) {
        for dir in ["Levels", "Characters", "GameObjects", "UI", "Settings"] {
            fs::create_dir_all(content.join(dir)).unwrap();
        }
        fs::write(content.join("Settings/Singleplayer.xml"), "").unwrap();
    }

    #[test]
    fn trouve_la_bibliotheque_steam() {
        let root = std::env::temp_dir().join(format!("apotheon-dossier-{}", std::process::id()));
        let (home, disk) = (root.join("home"), root.join("disque"));
        fs::create_dir_all(home.join(".steam/steam/steamapps")).unwrap();
        fs::write(home.join(".steam/steam/steamapps/libraryfolders.vdf"), format!("\"libraryfolders\"\n{{\n\t\"1\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n}}\n", disk.display())).unwrap();
        let all = places(&[], Some(&home));
        assert!(all.iter().find_map(|p| within(p)).is_none());
        let content = disk.join("steamapps/common/Apotheon/Content");
        game(&content);
        assert_eq!(all.iter().find_map(|p| within(p)), Some(content.clone()));
        // Désigner le dossier du jeu ou Content revient au même ; un dossier incomplet ne trompe pas.
        assert_eq!(within(content.parent().unwrap()), Some(content.clone()));
        fs::remove_dir(content.join("Levels")).unwrap();
        assert_eq!(within(&content), None);
        // Il s'en souvient.
        remember(&root, &content);
        assert_eq!(fs::read_to_string(memo(&root)).unwrap(), content.to_string_lossy());
        fs::remove_dir_all(&root).unwrap();
    }
}
