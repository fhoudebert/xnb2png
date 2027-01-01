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
    Content/Animation/Human (ou Content/Human)
    Content/tdict_packed_human_dict.xnb
    Content/packed_human_dict_texture.xnb

`--character` attend le chemin du dossier qui contient `Characters`, `Skins` et `Settings`,
relatif au dossier où la commande est lancée (par exemple `src/Content`). Rien à copier dans `target`.

## Niveaux (brosses, objets, personnages humains)
    cargo run --release --bin level -- Content Forest-hunterhouse [--capture <sortie.png>]

Flèches pour déplacer la caméra, Page haut / Page bas pour zoomer, Origine pour recadrer,
P pour cadrer le joueur, C pour voir les collisions (rouge : brosses, jaune : échelles,
cyan : objets, blanc : personnages). Options : --collisions, --player.

Avec `--play`, le joueur tombe et se déplace : flèches pour courir, Maj pour marcher,
Espace pour sauter, Bas pour s’accroupir, Haut et Bas pour escalader, Bas + Espace pour
descendre d’une plateforme, E pour ouvrir une porte, changer de niveau ou ramasser une arme ou un bouclier, J pour frapper
(tenir puis relâcher), K pour lever le bouclier. `--weapon Weapons/doru --shield Shields/Hoplon`
équipe le joueur au départ. La physique (src/physics.rs) reprend la partie de Farseer utile à un
corps sans rotation sur un décor statique ; pas d’objets mobiles.
Il faut Content/Levels, Content/Settings/Colors.xml, Content/packed_brushes_dict.xnb
et Content/packed_brushes_dict_texture.xnb.
Les objets demandent Content/GameObjects (classes XML et textures).
Content/Brushes est utilisé s’il est présent ; sinon les textures viennent de l’atlas.

## Reste à faire
Éclairage des niveaux, armes et animations des personnages du niveau, animaux, objets cassés, cordes, crochetage et portes scellées, état des portes conservé d’un niveau à l’autre, objets mobiles (dont les bateaux), brosses polygonales, couleur du niveau, fissures, ailes, échelle des
personnages, cas spéciaux de DrawBone.

En jeu, garder une direction fait accélérer jusqu’au sprint. Les info-bulles demandent Content/font.xnb.

Éclairage : plans LIGHTMAP et halos comme dans Krypton (L ou --no-light pour le couper), sans ombres
portées ni flou. Vignettage : Content/UI/hud-overlay.xnb. Les halos demandent Content/Lights.
