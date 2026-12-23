# xnb2png

Portage d’étude en Rust, sous Linux. Les fichiers du jeu ne sont pas fournis.

## Prérequis
Rust récent (testé avec 1.97), cmake, paquets de développement X11 (ou Wayland).

## Commandes
    cargo run --release -- <dossier_xnb> <dossier_png>
    cargo run --release --bin pose -- <anim.xnb> <tdict.xnb> <dossier_textures> <sortie.png>
    cargo run --release --bin view -- <dossier_Human> <tdict.xnb> [--skins <dossier_ou_xml>] [--color R,G,B] [--character <Content> <fiche>]

Dans `view` : flèches pour marcher, Maj pour courir, Tab pour changer d’apparence, Espace pour lever le bouclier, Échap pour quitter.
L’atlas doit se trouver à côté du dictionnaire.

Forme courte : `cargo run --release --bin view -- Content Player`, avec

    Content/Characters, Content/Skins, Content/Settings
    Content/Human (ou Content/Animations/Human)
    Content/tdict_packed_human_dict.xnb
    Content/packed_human_dict_texture.xnb

`--character` attend le chemin du dossier qui contient `Characters`, `Skins` et `Settings`,
relatif au dossier où la commande est lancée (par exemple `src/Content`). Rien à copier dans `target`.

## Reste à faire
Niveaux (Content/Levels, Prefabs), couleur du niveau, fissures, ailes, échelle des
personnages, cas spéciaux de DrawBone.
