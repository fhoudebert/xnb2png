//! L'application : trouve le jeu toute seule, et ouvre l'écran d'accueil.
//! apotheon [<dossier du jeu>] [--continue] [--mute] [--saves <dossier>]
#[allow(dead_code)] // son main à lui
#[path = "level.rs"]
mod level;

use sdl3::dialog::{show_open_folder_dialog, DialogError};
use sdl3::messagebox::{show_message_box, show_simple_message_box, ButtonData, ClickedButton, MessageBoxButtonFlag, MessageBoxFlag};
use std::error::Error;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::mpsc;
use std::time::Duration;
use xnb2png::install;
use xnb2png::menu::words;
use xnb2png::save::Shelf;

/// Demande au joueur où est son jeu ; None s'il renonce.
fn ask() -> Result<Option<PathBuf>, Box<dyn Error>> {
    let sdl = sdl3::init()?;
    let _video = sdl.video()?;
    let mut events = sdl.event_pump()?;
    let mut message = words().lost.to_string();
    let buttons = [
        ButtonData { flags: MessageBoxButtonFlag::ESCAPEKEY_DEFAULT, button_id: 0, text: words().leave },
        ButtonData { flags: MessageBoxButtonFlag::RETURNKEY_DEFAULT, button_id: 1, text: words().choose },
    ];
    loop {
        match show_message_box(MessageBoxFlag::INFORMATION, &buttons, "Apotheon", &message, None, None)? {
            ClickedButton::CustomButton(b) if b.button_id == 1 => {}
            _ => return Ok(None),
        }
        let (tell, told) = mpsc::channel();
        show_open_folder_dialog(std::env::var_os("HOME").filter(|h| Path::new(h).to_str().is_some()), false, None, Box::new(move |answer, _| _ = tell.send(answer)));
        // Le sélecteur ne répond que si l'on écoute les événements.
        let answer = loop {
            events.pump_events();
            match told.recv_timeout(Duration::from_millis(20)) {
                Ok(answer) => break answer,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break Err(DialogError::Canceled),
            }
        };
        message = match answer {
            Ok(folders) => match folders.first() {
                Some(folder) => match install::within(folder) {
                    Some(content) => return Ok(Some(content)),
                    None => format!("{}\n{}\n\n{}", words().wrong, folder.display(), words().lost),
                },
                None => words().lost.to_string(),
            },
            Err(DialogError::Canceled) => words().lost.to_string(),
            Err(_) => return Err(words().by_hand.into()),
        };
    }
}

fn start() -> Result<(), Box<dyn Error>> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let shelf = Shelf::home();
    level::langue(shelf.as_ref()).speak();
    let data = shelf.as_ref().map(Shelf::place);
    let content = if args.first().is_some_and(|a| !a.starts_with("--")) {
        let told = PathBuf::from(args.remove(0));
        install::within(&told).ok_or_else(|| format!("{}\n{}", words().wrong, told.display()))?
    } else if let Some(content) = install::search(data) {
        content
    } else if let Some(content) = ask()? {
        data.iter().for_each(|d| install::remember(d, &content));
        content
    } else {
        return Ok(());
    };
    println!("jeu : {}", content.display());
    args.insert(0, content.to_str().ok_or("nom de dossier illisible")?.to_string());
    level::play(args)
}

fn main() -> ExitCode {
    let Err(e) = start() else { return ExitCode::SUCCESS };
    eprintln!("Erreur : {e}");
    // Lancé depuis le bureau, personne ne lit le terminal.
    _ = show_simple_message_box(MessageBoxFlag::ERROR, "Apotheon", &e.to_string(), None);
    ExitCode::FAILURE
}
