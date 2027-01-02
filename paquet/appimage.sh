#!/bin/bash
# Construit Apotheon-x86_64.AppImage : le programme, son icône et nos scènes bonus, sans aucun fichier du jeu.
#   paquet/appimage.sh [icône.png]      (par défaut paquet/apotheon.png, que git ignore)
set -euo pipefail
ici=$(cd "$(dirname "$0")" && pwd)
projet=$(dirname "$ici")
icone=$(realpath "${1:-$ici/apotheon.png}")
machine=$(uname -m)
travail=$projet/target/appimage
outil=$travail/appimagetool
moteur=$travail/runtime-$machine
sortie=$projet/target/Apotheon-$machine.AppImage

[ -f "$icone" ] || { echo "icône absente : $icone" >&2; exit 1; }
mkdir -p "$travail"
telecharge() { [ -s "$1" ] || { curl -fL --retry 3 -o "$1.part" "$2"; mv "$1.part" "$1"; }; }
telecharge "$outil" "https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-$machine.AppImage"
telecharge "$moteur" "https://github.com/AppImage/type2-runtime/releases/download/continuous/runtime-$machine"
chmod +x "$outil"

(cd "$projet" && cargo build --release --bin apotheon)

dossier=$travail/Apotheon.AppDir
rm -rf "$dossier"
install -D "$projet/target/release/apotheon" "$dossier/usr/bin/apotheon"
strip "$dossier/usr/bin/apotheon"
install -Dm644 "$ici/apotheon.desktop" "$dossier/apotheon.desktop"
install -Dm644 "$ici/apotheon.desktop" "$dossier/usr/share/applications/apotheon.desktop"
install -Dm644 "$icone" "$dossier/apotheon.png"
install -Dm644 "$icone" "$dossier/usr/share/icons/hicolor/512x512/apps/apotheon.png"
mkdir -p "$dossier/usr/share/apotheon"
cp -r "$projet/Bonus" "$dossier/usr/share/apotheon/Bonus"
ln -s apotheon.png "$dossier/.DirIcon"
ln -s usr/bin/apotheon "$dossier/AppRun"

# Le portage n'embarque rien du jeu : mieux vaut s'arrêter que d'en publier un morceau.
if find "$dossier" -iname '*.xnb' -o -iname '*.xwb' -o -iname '*.xsb' -o -iname '*.ogv' | grep -q .; then
    echo "des fichiers du jeu se sont glissés dans $dossier" >&2
    exit 1
fi

# --appimage-extract-and-run : l'outil marche aussi sans FUSE.
ARCH=$machine "$outil" --appimage-extract-and-run --no-appstream --runtime-file "$moteur" "$dossier" "$sortie"
chmod +x "$sortie"
echo "$sortie"
