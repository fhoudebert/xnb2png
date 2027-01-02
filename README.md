# xnb2png

Portage d’étude en Rust, sous Linux. Les fichiers du jeu ne sont pas fournis.

## Prérequis
Rust récent (testé avec 1.97), cmake, paquets de développement X11 (ou Wayland), et de PulseAudio ou PipeWire pour que SDL sache leur parler.
Sous Fedora : `sudo dnf install cmake gcc-c++ libX11-devel libXext-devel libXcursor-devel libXi-devel libXrandr-devel libXfixes-devel libXScrnSaver-devel libXtst-devel libxkbcommon-devel wayland-devel mesa-libEGL-devel pulseaudio-libs-devel pipewire-devel alsa-lib-devel dbus-devel systemd-devel`.

## L’application
    cargo run --release --bin apotheon
    paquet/appimage.sh [icône.png]

`apotheon` cherche le jeu tout seul : la variable `APOTHEON_CONTENT`, le dossier déjà choisi, à côté du programme (ou de l’AppImage), le dossier courant, puis les
bibliothèques Steam (Flatpak compris) et les dossiers de GOG. Faute de mieux, il le demande et s’en souvient (`dossier-du-jeu`, à côté des parties). Les options de `level`
marchent aussi : `apotheon --continue`, `apotheon <dossier du jeu> Agora --play`.
Le script construit `target/Apotheon-x86_64.AppImage` : le programme et son icône, sans aucun fichier du jeu. L’icône se range dans `paquet/apotheon.png`, que git
ignore. Il télécharge appimagetool et son amorce au premier passage. Une AppImage ne tourne que sur un système au moins aussi récent que celui qui l’a construite.
L’étude des scènes bonus est dans `BONUS.md` ; celles qui se jouent sont dans `Bonus` (voir plus bas).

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
P pour cadrer le joueur, F3 pour voir les collisions (rouge : brosses, jaune : échelles,
cyan : objets, blanc : personnages). Options : --collisions, --player.

Avec `--play`, le joueur tombe et se déplace. À la souris, comme dans le jeu : le personnage
regarde le viseur, clic gauche pour frapper ou tirer, droit pour le bouclier, milieu pour lancer l’arme tenue, molette
pour changer d’objet ; un mouvement du viseur vers le haut ou le bas oriente le coup. Le clavier seul marche aussi :
appuyer sur J ou I lui rend la visée. Flèches ou WASD (ZQSD sur un clavier français) pour courir, Z pour marcher (W sur un clavier français),
Maj pour regarder au loin avec la souris, Espace pour sauter, Bas pour s’accroupir, Haut et Bas pour escalader, Bas + Espace pour
descendre d’une plateforme, E pour ouvrir une porte, changer de niveau ou ramasser un objet, J pour frapper
(le coup part dès qu’il est chargé ; Haut ou Bas l’orientent), K pour lever le bouclier, 1 pour changer d’arme,
Q de bouclier, F pour boire un nectar (ou réparer l’armure, sans nectar ou en pleine santé). 2 prend les flèches et javelots, 3 les bombes : tenir J pour viser (Haut et Bas
règlent l’angle, un pointillé montre le trajet), relâcher pour tirer. I lance l’arme de corps à corps tenue ; E la reprend. 4 prend une fiole, attaquer la boit. E parle aux marchands et
ouvre les coffres (avec un crochet s’ils sont verrouillés, comme les passages) ; C ouvre la fabrication, V le choix des pièces d’armure visibles, N le carnet (billets et objectifs). E tire aussi les leviers. `--weapon Weapons/doru --shield Shields/Hoplon` équipe le joueur au départ,
`--item Weapons/bomb:3` (répétable) ajoute des objets à l’inventaire,
`--coins 200` remplit la bourse, `--recipe Weapons/bomb` (répétable) apprend une recette,
`--at 669,-287` le place ailleurs, `--hostile` rend agressifs tous les personnages armés. La physique (src/physics.rs) reprend la partie de Farseer utile à un
corps sans rotation ; le décor peut bouger sous lui et l’emmener, mais rien ne se pousse.
Il faut Content/Levels, Content/Settings/Colors.xml, Content/packed_brushes_dict.xnb
et Content/packed_brushes_dict_texture.xnb.
Les objets demandent Content/GameObjects (classes XML et textures).
Content/Brushes est utilisé s’il est présent ; sinon les textures viennent de l’atlas.

## Combat
src/combat.rs reprend CWeaponsFunc.cs et CFunc.DamageHit au corps à corps entre humains : charge, zone balayée par
l’arme, os touché (la tête compte double), coup dans le dos, cône et solidité du bouclier, étourdissement, poussée,
usure des armes, endurance, santé qui remonte jusqu’à 50, sursis de deux secondes. Difficulté « Medium ».
src/crowd.rs : les adversaires approchent à pied, parent et frappent ; ceux que la fiche ne rend pas hostiles à vue
répliquent seulement. src/inventory.rs et src/hud.rs : ramassage, piles, barres et cases de packed_UI_dict.
À la mort du joueur, le niveau reprend au bout de trois secondes avec l’inventaire de l’entrée.

Simplifié ou absent : chute par animation (death-quick) au lieu du corps articulé, pas de mise à terre ni de
coup de bouclier (les potions autres que le nectar se ramassent mais ne servent pas), pas de
butin ni de particules.

## Armes de jet
src/shots.rs reprend CreateProjectile, CharacterObjectDamage et CauseExplosion : arcs, javelots, frondes, armes
lancées et bombes. Les dégâts dépendent de la vitesse ; un trait se plante dans le décor ou dans un corps, s’use à chaque
choc et se ramasse. Les adversaires reçoivent les objets que leur donnent le niveau et la fiche (RandomItems) ;
ceux qui ont un arc ou un javelot tirent de loin et changent d’arme de près.
Les murs craquelés ne cèdent qu’aux explosions, les lianes aussi aux coups. Les bombes s’achètent, se fabriquent ou
sortent de certaines caisses.
Simplifié : ni feu, ni huile, ni pièges, ni flèches à tête chercheuse.

## Boutiques, fabrication et butin
src/trade.rs reprend UpdateItemBuy et CraftScreen : achat, vente (moitié du prix), recettes, ingrédients. Dans une liste :
haut et bas ou la souris pour choisir, Entrée, E ou clic pour valider, Tab pour passer de l’achat à la vente, Échap pour
fermer. On sait faire le nectar dès le départ. src/loot.rs reprend Settings/ItemDrops.xml : caisses, vases, coffres et
adversaires tués donnent pièces, armes et ingrédients. Une caisse brisée fait tomber celles qu’elle portait.
Fioles : vigueur (dégâts doublés), alacrité (gestes plus rapides) et égide (invulnérable).
Grisés, car leur effet n’est pas porté : invocations, fioles de lumière et d’ombre.
Absents : marché noir, cadeaux des dieux, dialogues des marchands.
Le crochetage est immédiat.

## Armures
Comme dans InventoryFunc.cs, chaque pièce acquise (tête, torse, bras, jambes) ajoute ses points au total, même quand une
meilleure la remplace à l’image. L’armure encaisse les coups avant la santé, ne remonte pas seule, et se répare avec les
morceaux que lâchent les adversaires ou une trousse. Les armuriers proposent pour chaque partie du corps le niveau
suivant (1 au village, 4 à l’Agora, tous à l’Acropole) ; les coffres peuvent en contenir, pièces rares comprises.
L’habillage vient de Content/Skins/Armor. `--item Armor/torso-bronze` en donne une au départ.
Absents : armure des adversaires (toujours nulle dans les fiches), bonus des symboles.

Maîtres d’armes (Agora, Acropole) : chaque leçon augmente dégâts et vitesse d’une famille d’armes (haches, lames, arcs,
massues, lances), de 10 % au niveau 1 à 25 % au niveau 4. `--item WeaponUpgrades/blade-2` en donne une au départ.

## Feu, pièges et mines
Ils se rangent avec les bombes (touche 3). Le feu grégeois se lance et éclate au premier choc : ceux qu’il touche brûlent
trois secondes (cinq points par seconde) et s’enfuient ; il épargne le joueur. Les billes de feu enflamment aussi.
Mâchoires et mines se posent avec J ou le clic gauche, et se lancent avec I ou le clic du milieu. Les mâchoires mordent le
premier adversaire qui marche dessus et l’empêchent de courir une seconde. La mine saute une seconde après qu’un adversaire
s’en est approché, et son souffle n’épargne personne ; on peut la reprendre trois secondes après l’avoir posée.
Vert : piège du joueur ; rouge : piège du niveau (Forest, Ares, Hades, Agora-house05). Un coup d’arme referme des mâchoires,
que l’on peut alors ramasser. Les pièges tendus sont gardés dans les parties enregistrées.
`--item Weapons/bomb-oil:5`, `--item Weapons/snakebite:3`, `--item Weapons/mineblast:3` en donnent au départ.

src/particles.rs joue les effets de Content/Particles (les .xml, et leurs textures dans Content/Particles/Textures) : feu,
explosions et morsures. Sang, poussière et effets du décor (ParticleEnt) ne le sont pas encore.
Absents : chute de celui que les mâchoires prennent, flèche qui les referme, adversaires qui posent des pièges.

## Piques, lames et serrures
src/traps.rs reprend TrapSpikeUpdate et TrapBladeUpdate. Les piques (Ares, Acropolis-Lemnos) sortent du sol toutes les
secondes et demie, ignorent armure et bouclier, et projettent en l’air. Les lames (Ares, Ares-Eris, Athena-deception,
Acropolis-Lemnos) tournent sans arrêt ; un bouclier les arrête. Les unes et les autres blessent aussi les adversaires.
Une porte, un passage ou un coffre verrouillé s’ouvre avec un crochet, ou quand une explosion l’atteint. S’il est scellé, il
faut sa clé (E la ramasse ; elle est consommée) ; certains personnages la lâchent à leur mort. Les sceaux sans clé
dépendent de l’histoire, plus bas. `--item Consumables/lockpick01:3` et `--item Keys/armoury-key` en donnent au départ.
Simplifié : on crochète et on descelle aussitôt, sans les secondes d’attente. Absents : éclats des lames.

## Sentinelles
src/sentry.rs reprend Sentry.cs : au sol, aux murs ou au plafond, elles s’ouvrent quand le joueur est en vue, visent, chargent
et tirent, puis se referment deux secondes et demie après l’avoir perdu. Quatre modèles : arc, répétition, trois flèches,
flèches explosives (qui sautent une demi-seconde après s’être plantées). Détruites, elles tombent en morceaux.
Le piège « Sentry » se pose comme une mine (touche 3, puis J) et devient une sentinelle alliée, quatre au plus. Elle tire sur
ce qui menace le joueur à moins de 35 unités de lui, et reste dans le niveau et dans les parties enregistrées.
`--item Weapons/sentry-trap:4` en donne au départ.
Comme dans le jeu, on peut commercer sous leur feu. Écarts : pas d’enregistrement quand l’une d’elles vise le joueur ; une alliée épargne les civils ; les adversaires au
corps à corps ne s’en prennent pas à elle ; elle ne glisse ni ne tombe quand le sol cède.

## Animaux
src/beasts.rs reprend Dog.cs, Bird.cs, Vermin.cs, Ungulate.cs, Fish.cs et Hippocamp.cs : chiens et loups, oiseaux, lapins, rats et écureuils,
cerfs et chevaux, poissons et hippocampes. src/waypoints.rs lit les points de passage des niveaux et y cherche les chemins.
Les proies n’ont pas d’yeux mais des oreilles : courir, sauter, frapper ou faire exploser quelque chose les met en fuite ;
en marchant (Z) ou accroupi, on les approche. Chiens de garde et loups attaquent à vue, mordent en passant, reculent
parfois devant une arme et cherchent treize secondes celui qu’ils ont perdu. Le chien de l’Agora ne fuit que si on le frappe.
Oiseaux et petites bêtes éclatent, chiens et cerfs s’effondrent ; tous lâchent le butin de leur fiche.
Écarts : un animal bloqué change de but, et un chien se retourne même au pas. Cerfs et chevaux s’affaissent sans corps
articulé. Le loup géant et la chimère attendent leur tour dans l’histoire ; ils
n’ont que leurs crocs, sans souffle ni replis en cours de combat, et la chimère s’égare parfois d’un étage à l’autre.
Poissons et hippocampes ne quittent pas l’eau ; le barracuda n’attaque que qui s’y trouve.
Absents : proies que les loups chassent.

## Montures
E près d’un cheval libre ou d’un hippocampe lent le fait monter en selle, E à nouveau (presque à l’arrêt) l’en fait descendre.
Gauche et Droite le mènent, du petit galop au galop ; Espace le fait sauter ; en visant derrière soi il recule au pas. Un
hippocampe nage aussi vers le haut et le bas. On frappe et on tire en selle, mais on n’y pose pas de piège, et la mort de la monture
met le cavalier à pied. La caméra regarde plus loin devant. Écart : les coups reçus ne désarçonnent pas.
À essayer : `level <Content> Sea-HorseIsland --play --at 289,-216`.

## Compagnons
La poussière d’os (`Weapons/rare-summon-avenger`) se lance (touche 3, puis J) et un guerrier paraît où elle tombe ;
`rare-summon-wolf` appelle un loup, `rare-summon-hawk` trois faucons. Ils suivent le joueur et attaquent qui le menace, à moins
de 60 unités de lui. On n’en lance plus dès qu’on a quatre compagnons, sentinelles comprises. Ils restent dans le niveau et dans les parties
enregistrées. Écarts : ils ne passent pas les portes de niveau ; ils épargnent qui ne se bat pas.

## Histoire : déclencheurs et objectifs
src/story.rs reprend les déclencheurs d’Engine.cs : des mots retenus pour le niveau (LevelTriggers) ou toute la partie
(WorldTriggers), et les conditions qui les combinent (« a !b », « a || b », parenthèses). En naissent des événements :
descellement ou fermeture de portes, lampes, apparition, départ ou mort de personnages, messages, sauvegardes.
Ce qui les provoque : zones invisibles, leviers (E), cibles (un coup ou un trait), dalles, objets ramassés, coffres et
portes, vases brisés, mort d’un personnage ou de toute sa troupe, et dialogues.
Les objectifs de Settings/Objectives.xml s’affichent quand on les reçoit ou les accomplit ; le carnet (N) les garde, avec
les billets ramassés. Exemple : le billet de Forest-hunterhouse fait paraître les trois bêtes légendaires dans Forest ;
la nymphe de Forest y appelle le loup géant.
Absents : zones de caméra et de musique. Un garde qu’une
zone d’alarme fait réagir est aussitôt hostile. On tire un levier sans attendre.

## Personnages en marche et scénarios du village
src/errands.rs reprend les buts que l’histoire donne aux personnages (StateBehavoir), ceux qui accompagnent le joueur et
les promeneurs : ils suivent les points de passage, sautent, prennent escaliers et échelles, puis quittent le niveau ou
déclenchent la suite. Un personnage coincé loin du joueur est porté à son but, pour que l’histoire ne l’attende pas.
`stage_village` (src/bin/level.rs) reprend Village.cs, VillageAct2.cs, VillageAct3.cs et une partie d’OlympusGates.cs :
leçons du début, Héra, dieux peints qui paraissent pendant qu’elle parle, montée vers l’Olympe, passages entre les portes
de l’Olympe et le village. Ouvrir le carnet (N) tient lieu de carte pour la leçon qui le demande. Un symbole de dieu
emporte aussi le joueur vers l’Agora ou l’Acropole, comme dans le jeu.
Écarts : Zeus ne foudroie pas vraiment le joueur, l’écran s’assombrit et l’on se retrouve au village ; la chute du ciel
qui suit n’est pas jouée. Les leçons de la roulade et du regard s’effacent une fois suivies.

## Combats entre personnages, frayeurs et apparitions
src/feuds.rs reprend les CharacterAction des fiches : qui s’en prend à qui, à quelle distance, avec quelle force, et qui
a peur de qui. La milice combat les pillards, une bête chasse son gibier, les civils s’enfuient devant un combat ou un
coup puis rentrent chez eux. Un ennemi séparé de sa cible par un étage ou un trou fait le tour par les points de passage.
src/spawners.rs reprend les lieux d’apparition (Spawner) : des personnages arrivent hors de vue et disparaissent une fois
loin ; ils peuplent l’Agora et l’Acropole, la forêt, Arès, le village en guerre. Ils sortent d’une réserve chargée avec le
niveau, trois au plus de chaque sorte.
Écarts : pas de champ de vision (on est vu de dos) ; chacun revoit sa cible cinq fois par seconde. Absents : apparition
d’objets (plantes, vases), appels à l’aide, menaces avant le combat, recul et sauts en combat.

## Scénario de l’Agora
`stage_agora` (src/bin/level.rs) reprend Agora.cs : statues qui tombent quand un dieu est vaincu (aussi dans Acropolis),
retour à genoux sous les pierres, colère d’Aphrodite une fois ses trois statues brisées, fête de Dionysos, barque de Charon
jusqu’aux Enfers. Chez Dionysos, chaque coupe se boit aussitôt et dure six secondes : il faut en trouver une autre avant
la fin, sinon on se réveille sur l’Agora. Écarts : la barque suit une trajectoire fixe, sans flotter ; l’ivresse ne trouble
pas l’écran ; les secousses manquent.

## Scénario des Enfers
src/bin/level/hades.rs reprend Hades.cs : la barque de Charon, puis les quatre fleuves à franchir pour que s’ouvre la
demeure d’Hadès. Achéron : il faut tenir chaque balance jusqu’à ce que la porte soit levée, pendant que les squelettes se
recomposent (src/bones.rs) ; ils ne tombent pour de bon qu’une fois la porte ouverte. Cocyte : le levier lance la barque, les ombres
nagent jusqu’aux cordes et montent à bord. Phlégéthon : le feu monte derrière le joueur. Léthé : les animaux des portes sont
tirés au sort à chaque passage, et la bonne porte est celle qui manque au mur ; ce niveau est noir, la torche y sert. Chez Hadès,
l’ombre d’Ophion puis Perséphone et ses graines. Absents : regards échangés pendant la dernière scène.

## Scénario de la forêt et d’Artémis
src/bin/level/forest.rs reprend Forest.cs et ForestGrove.cs. Briser le vin des satyres les fait s’entretuer. Artémis
change le joueur en cerf : courir et sauter, rien d’autre, sous ses flèches et parmi les loups. Quatre fontaines
touchées retournent le miroir : c’est elle, en biche, qui court vers les fontaines ; si elle en touche quatre, tout
recommence, avec un arc plus dangereux quand elle est blessée. On ne peut pas enregistrer pendant la métamorphose. Écarts : Artémis reparaît aussi
près du joueur après quatre secondes sans le voir ; les dryades ne dansent pas.

## Scénario d’Apollon
src/bin/level/apollo.rs reprend Apollo.cs. Apollon attend sur son estrade, l’arc en main (la lyre n’est pas portée) ; l’attaquer, c’est recevoir sa flèche et se
réveiller au cachot, sans armes. Hélios y donne une torche et deux bombes, qui ouvrent le mur craquelé ; le coffre rend le reste
(ligne `saisi` d’une partie enregistrée). Les prisonniers délivrés suivent le joueur et se battent. Une lampe du Soleil, ou un
Asclépien, protège les gardes qui la voient : un trait de feu les relie. Brisée, elle se reforme en vingt-cinq secondes. Au jardin,
trois jarres d’eau lancées sur Daphné la guérissent, et réveillent les statues. Aux écuries, chaque levier libère un cheval. Le dieu
se bat dans le noir : il vole, se pose quand il est blessé, change de place. Écarts : il choisit ses points de vol sans les règles
d’AI.cs ; les Asclépiens ne soignent pas et ne suivent pas les gardes ; ses bombes ne servent pas. Absents : musique de la fête, chaînes des chevaux.

## Scénario d’Arès
src/bin/level/ares.rs reprend Ares.cs. D’un coup de pied, Arès jette le joueur dans la fosse. Ses trois épreuves ouvrent la
porte de Diomède. Éris : le sol monte tant que gît un gladiateur tué par le joueur. Otos et Éphialtès : tirer sur les
cibles ouvre les trappes, et les rochers tombent. Phobos et Déimos chargent à cheval. Diomède n’est vulnérable que dix secondes
après avoir reçu une jarre de sang ; sa lance est la seule arme qui entame Arès, et elle s’y brise. Écarts : Phobos garde son arc
et n’a pas ses bombes ; les chevaux vont d’un bout à l’autre de l’arène sans chercher leur chemin.

## Bateaux, marée et scénario de la mer
src/boats.rs fait flotter les coques : la poussée de l’eau les porte, les penche et les soulève avec la marée. Qui est sur le
pont suit le mouvement. Le navire et sa boussole viennent des préfabriqués du jeu (Content/Prefabs), et les coins de mer sans
fichier propre (Sea-A3, Sea-B1...) partagent Sea-blank, comme dans Singleplayer.xml.
Devant la boussole, E ouvre la carte des mers : Haut, Bas, 1 à 4 ou la souris choisissent un cap, Entrée le prend, Échap referme. Les lieux
visités s’y éclairent, et des flèches montrent les objectifs. Le navire prend le large, puis l’on arrive à son bord.
src/bin/level/sea.rs reprend Sea.cs. Thétis donne les objectifs puis s’en va en poisson. Sur l’île aux chevaux, Hipparque mène
sa course d’un bout à l’autre à mesure qu’il perd sa santé. À Sea-Quake, briser la pierre (E) fait tomber la colonne.
À Sea-Temple, cinq leviers font monter la mer, et la conque l’apaise. La boussole mène alors chez Poséidon : il pleut, la houle se lève, il
secoue le navire en frappant du pied, et appelle tritons et barracudas à mi-santé ; les coups portés depuis l’eau ne l’entament pas.
Lui mort, la mer se retire et le navire s’échoue ; son symbole attend au-dessus du pont.
Écarts : une coque traverse les quais ; le balancement est un peu amorti ; la pierre des séismes ne blesse pas en éclatant ;
les cavaliers chargent et dépassent le joueur sans chercher leur chemin. Absents : caisses, tonneaux et provisions qui flottent pendant le combat, explosion du
trident. Le symbole de Poséidon permet de rouler une fois en l’air.
À essayer : `level <Content> Sea-hub --play --at 125,-418`, `Sea-posideon --play --at 406,-84 --item Weapons/trident --item Weapons/javelin`,
`Sea-Temple --play --at 294,-84`, `Sea-Quake --play --at 356,-806`, `Sea-HorseIsland --play --at 160,-190`,
`Sea-B2-island --play --at 440,-590`.

## Scénario d’Athéna
src/bin/level/athena.rs reprend Athena.cs. La déesse parle, franchit trois portes qui se scellent derrière elle, et les roues du
labyrinthe se mettent à tourner. Chaque porte demande une clé d’Athena-deception. Dans Athena-warfare, la première porte ne
s’ouvre qu’avec un guerrier à ses côtés ; au bout, Athéna offre son égide et le joueur monte à l’Acropole.
Écart : ses portes retombent sans attendre.
À essayer : `level <Content> Athena --play --at 361,-360`, `Athena-deception --play --at 342,-294`,
`Athena-warfare --play --at 160,-100 --item Weapons/rare-summon-avenger`, `Athena-warfare --play --at 905,-320`.

## Scénario de Zeus
src/bin/level/zeus.rs reprend Zeus.cs. Dans Zeus-hub, passer certaines portes fait parler Zeus : la caméra traverse la forteresse pendant
qu’il raconte les âges des hommes. La foudre s’annonce quatre secondes avant de tomber, et qui tombe dans le vide revient au dernier point sûr.
Au palais, Zeus est invulnérable, sauf dix secondes après qu’un éclair l’a touché. D’abord, un veilleur ailé apporte une
étincelle : il faut la prendre sur son corps et la lancer. À 55 % de sa santé, Zeus s’envole et jette la foudre : le veilleur
laisse alors un bouclier miroir, qui la renvoie vers le viseur et s’y brise. Zeus mort, la pluie cesse, Héra parle, la porte du fond
mène aux portes de l’Olympe. Son symbole donne le foudre, qui se lance sans s’épuiser.
Écarts : le veilleur vient au joueur au lieu d’être montré par une flèche ; ce qu’il porte tombe à terre au lieu de flotter.
Absents : Héra qui recule devant le combat, le grappin et la plume que donnent deux autres symboles.
Zeus vole sans ailes : sa fiche n’en a pas.
À essayer : `level <Content> Zeus-hub --play --at 367,-113`, `Zeus-palace --play --at 300,-106 --item Weapons/xiphos-champion`.

Avec lui viennent, pour tous les niveaux : le vol des gardes ailés (ActivePotions = FLY), ailes repliées à terre et battantes en vol (on peut alors les toucher), comme celles d’Éros ; les boucliers miroirs ;
les traits sans pesanteur ; ForceThrow (attaquer, c’est lancer) ; les zones de chute ; la santé des chefs en haut de l’écran.

## Retour au village et fin de l’histoire
src/bin/level/finale.rs reprend VillageZeus.cs et VillageEnd.cs. Au village en ruine, Zeus géant parle, puis la foudre frappe le joueur, qui grandit
jusqu’à sa taille. Le duel a ses propres règles : on marche sans sauter ni grimper, face à l’adversaire ; on frappe d’estoc, d’en haut ou
d’en bas ; la difficulté ne change pas les dégâts, seuls la tête et le torse se touchent, chaque coup suspend le temps, repousse loin et laisse
une seconde sans commandes. Zeus garde son bouclier levé trois secondes après chaque attaque : il faut le prendre quand il arme son coup.
Une partie est enregistrée avant le duel. À l’épilogue, marcher vers l’ouest jusqu’à l’argile, puis E.
Le ralenti (World.SlowMo) passe par `Scene::slow` ; dans un `--script`, les durées restent en temps réel.
Écarts : sans la vidéo du générique, la fin se clôt sur « The End » ; les deux géants s’écartent doucement au lieu de buter l’un
contre l’autre ; l’interface montre le sac de l’homme et non les armes du géant.
À essayer : `level <Content> village-zeus --play --at 650,-318`, `village-end --play`.

## Géants, statues et objets à porter
Géants et cyclopes (Kind::Giant) ont leurs animations, et frappent le sol. Ils paraissent aussi dans Acropolis-House7, Agora-gate,
Athena-warfare, Zeus-hub et village-act2. BoneTextureScale est respecté : dieux, lions et statues ont maintenant les bonnes proportions.
Les statues gardent la pose et s’éveillent quand on approche. E prend un rocher, un bloc ou une jarre ; attaquer le lance, changer
d’arme le repose. Absents : géant qui saisit le joueur, adversaires qui ramassent des rochers.
À essayer : `level <Content> Apollo --play`, `Apollo-dungeon --play`, `Apollo-garden --play --at 480,-235`,
`Apollo-upperpalace --play --at 165,-155 --item Items/torch --item Weapons/xiphos`, `Ares --play --at 470,-426`,
`Ares-Diomedes --play`, `Ares-Eris --play`, `Ares-OtusEphialtes --play`, `Ares-PhobosDeimos --play`.

## Eau, torche et effets du décor
src/water.rs reprend BuoyancyController : on nage avec les flèches, l’eau éteint les flammes, celle des Enfers empoisonne,
et les bêtes s’y noient. La torche (`--item Items/torch`) se choisit avec Q et éclaire. Les effets permanents des niveaux (feux, cascades,
brume, rayons) sont joués dans les deux premiers plans. Comme dans le jeu, les particules passent maintenant sous la carte de lumière.
Absents : ruée sous l’eau, objets qui flottent.
`--know "mot mot"` donne des déclencheurs au départ. À essayer : `level <Content> Hades --play`, `Hades-acheron --play`,
`Hades-cocytus --play`, `Hades-phlegethon --play`, `Hades-lethe --play --item Items/torch`, `Forest-grove --play --at 560,-125`.

## Monte-charge, plateformes et roues
src/movers.rs reprend les mobiles des niveaux : E monte ou descend un monte-charge (Ares), qui rejoint de lui-même
l’étage du joueur quand il est hors de vue ; les plateformes vont d’un point d’arrêt à l’autre et les roues tournent, en
entraînant murs, portes, coffres, objets, lumières, cibles et sentinelles. Qui s’y tient suit le mouvement.
Leviers et cibles les mettent en marche ou les arrêtent. Le niveau retient leur place, et les parties aussi.
Des scénarios C#, seul ce qui touche aux mobiles est repris : les quatre leviers d’Acropolis-Lemnos, les monte-charge
d’Ares scellés après la mort de Diomède, et dans Athena-deception les sentinelles à abattre et le retour au dernier point
sûr après une chute. À essayer : `level <Content> Ares --play --at 287,-166`, `Athena --play --at 351,-330`,
`Athena-deception --play --at 344,-370`.
Les
personnages autres que les sentinelles ne sont emmenés que par le sol qui les porte, et ne se servent pas des monte-charge.

## Sons et voix
src/xact.rs lit les banques XACT3 du jeu : réglages (.xgs), repères (.xsb) et ondes MS-ADPCM (.xwb). src/sound.rs les joue :
variations tirées au sort, courbes de volume selon la distance, filtre sous l’eau, panoramique, puis mélange à 44 100 Hz dans un flux SDL.
Il faut `Content/AudioCompiled` et, pour les dialogues, `Dialog/VoiceCompiled` ; sans eux, ou sans carte son, le jeu reste muet.
On entend les coups, boucliers, cris, pas (pierre, herbe, eau peu profonde), sauts, traits, explosions, objets brisés, portes, leviers,
monte-charge, torches, feux, l’ambiance des lieux et ce que les murs en étouffent (AMBIENTZONE), l’interface et les voix des dialogues.
Une réplique attend la fin de sa voix.
Les sons se demandent de partout par src/noise.rs, une file que la boucle du jeu vide à chaque pas.
`--mute` joue sans son. Avec `--script`, `--sound fichier.wav` enregistre ce qu’on aurait entendu et liste les repères joués ;
un « ? » marque un repère que le jeu demande aussi sans l’avoir.
Écarts : volume général divisé par deux, pour ne pas saturer dans les mêlées ; les cris de blessé (Injured) restent muets, comme dans le jeu,
qui les cherche sous un autre nom. Absents : respirations, effets continus des fioles.
À essayer : `level <Content> Agora --play`, `village-zeus --play --at 650,-318`, `Zeus-hub --play --at 367,-113`.

## Paroles au passage
src/chatter.rs lit les GestureType et ce qui attire le regard (CharacterAction à Focus). Selon son humeur et celui qu’il regarde, chacun tire un geste
ou une phrase : le passant arrêté devant le joueur, le garde qui le voit brandir une arme ou entrer dans une zone surveillée, l’homme qui
fuit, le soldat qui charge, la bête qui grogne. Une seule phrase à la fois, toutes les trois secondes au plus, et la même ne revient pas de sitôt.
Chacun garde sa voix ; on se tait pendant les dialogues. Comme dans le jeu, le texte ne s’écrit qu’avec les sous-titres : `--subtitles`.
Écart : ce qui a été dit s’oublie quand on quitte le niveau.
À essayer : `level <Content> Agora-sewers --play --subtitles --at 314,-457`, `Agora --play --subtitles --at 497,-326 --weapon Weapons/xiphos`,
`Acropolis --play --at 560,-231`.

## Gardes, lieux interdits et amendes
Un humain qui perd le joueur de vue court où il l’a vu, fouille les environs après cinq secondes, puis renonce et rentre à son poste (AISearchTime :
quinze secondes en tout, le plus souvent). Ceux de sa sorte qui voient encore le joueur le renseignent. Les chefs, les tritons et ceux que fait naître un
scénario ne lâchent pas. La rangée « état » d’un script le dit : en colère, cherche, fouille, rentre.
Les gardes attaquent qui entre en zone interdite (HOSTILEZONE : maisons, temple des satyres, navires pirates), crochète une serrure, casse quelque chose
ou se bat déjà avec l’un d’eux, s’ils le voient ; les passants s’enfuient. Hors de ces zones, le garde de l’Agora arrête le joueur qui a vingt pièces : payer, et tous
rentrent ; refuser, et le combat reprend. Qu’il ait payé ou non, on ne l’arrête plus avant 250 secondes, et la partie enregistrée s’en souvient.
Écarts : le bruit des pas n’attire personne ; les gardes ne soufflent pas dans leur cor ; les géants cherchent sans renoncer.
À essayer : `level <Content> Agora --play --at 475,-300 --weapon Weapons/xiphos --coins 50`, `Agora-house07 --play --at 232,-79`.

## Musique
src/music.rs reprend Soundtrack.cs, avec les banques de `Content/Music`. Chaque lieu a son morceau (Singleplayer.xml) ; les événements,
les zones et les scénarios en imposent un autre : tyran, Apollon, Arès, Artémis, Zeus, victoire. Les morceaux se fondent l’un dans l’autre.
Le combat s’y entend de deux façons, comme dans le jeu : un morceau de combat couvre celui du lieu (Agora, Acropole, garde d’Apollon), ou des pistes
s’ajoutent peu à peu à celles qui jouent déjà (village, forêt, Enfers). « GazeOfAres » se compose ainsi de treize pistes, dont les phrases
sont tirées au sort à chaque reprise. Aux portes de la mort, la musique se tait et l’on n’entend plus que le cœur ; puis vient « Defeat ».
Une partie enregistrée garde le morceau imposé. À la fin de l’histoire joue celui du générique.
Écart : on lit chaque onde en entier avant de la jouer, d’où un bref temps d’arrêt possible à l’entrée d’un lieu.
À essayer : `level <Content> Agora --play --hostile`, `village-act1 --play`, `Hades-phlegethon --play`.

## Dialogues
src/dialogue.rs lit les conversations du dossier `Dialog` du jeu (les .xnb de `Dialog/conversations`), à placer à côté de
Content, ou dedans. Sans lui, un message signale qui parle et les effets du dialogue ont lieu aussitôt.
Un personnage parle de lui-même à l’approche du joueur, ou avec E. Les répliques s’écrivent au-dessus de lui, avec ses
gestes ; pendant une scène, le joueur écoute sans bouger, ses ennemis attendent et la caméra se place entre eux.
E, Entrée, Espace ou un clic passent à la suite, Haut, Bas, 1 à 4 ou la souris choisissent une réponse, Échap passe les
répliques jusqu’au prochain choix. Les marchands saluent avant d’ouvrir leur étal ; Helios, Dionysos, Déméter et d’autres
offrent leurs cadeaux. Les symboles des dieux vont au carnet (N), sans leurs pouvoirs.
Écarts : DialoguePlayer (DLL absente) est réécrit, l’allure du texte est donc un choix ; un geste reprend toujours à sa
première image. Absents : conversations entre personnages,
et ce que seuls les scénarios pas encore repris déclenchent.

## Mémoire des niveaux
src/memory.rs reprend Engine.SaveLevel : portes ouvertes, serrures crochetées, coffres, murs et caisses brisés, objets
ramassés ou laissés par terre, morts et blessés se retrouvent en revenant. Comme dans le jeu, reviennent à leur état
d’origine les marchands et leur stock, les gardes et objets marqués Respawn, et les salles d’Aphrodite et de Dionysos
tant que leur épreuve n’est pas finie.
Dans le jeu, les gardes reviennent aussi sans changer de niveau, une fois loin de la caméra ; pas ici.

## Accueil et menu
`level <Content>`, sans nom de niveau, ouvre l’écran d’accueil : Continue, Campaign, Options, Credits, Quit. Flèches ou souris pour choisir, Entrée ou clic
pour valider, gauche et droite pour un volume, Échap pour revenir. En jeu, Échap ouvre le menu de pause : enregistrer sous un numéro, reprendre une partie,
régler, retourner à l’accueil ; la partie attend, la musique continue.
src/menu.rs reprend MenuScreen.cs avec les images de `Content/UI/Menu` ; src/relief.wgsl traduit les shaders qui éclairent le mur (relief, lumière qui suit la
souris ou la ligne choisie, coins sombres, halo). Une partie commence à village-act1. Trois emplacements ne se mélangent pas : le premier est le dossier des
parties, les autres `emplacement2` et `emplacement3`. Les réglages sont dans `reglages.conf`, à côté.
Les mots du menu tiennent dans deux tables, `ENGLISH` et `FRENCH`.
Écarts : ni Online ni Local ; les confirmations s’affichent dans le bandeau ; derrière le menu de
pause, le jeu est assombri au lieu d’être flou. Absent : l’autel de l’Olympe qui change la difficulté.
`--menu down,ok,60`, avec `--capture`, rejoue des gestes (down, up, left, right, ok, back, ou un nombre de pas à attendre).

## Langue
Le jeu s’affiche en anglais ou en français : ligne « Language » des options, même en pleine partie. Au premier lancement, la langue est celle du bureau
(`LC_ALL`, `LC_MESSAGES`, `LANG`) ; `--langue fr` ou `--langue en` l’impose. Un `--capture` reste en anglais sans cette option. Les voix et les mots
peints sur les murs (MOVE, SHIELD…) restent anglais.

Trois sources, dans `src/langue.rs` et `src/menu.rs` :
- `FRENCH`, les mots du menu ;
- `PHRASES`, les textes écrits dans le code, anglais à gauche et français à droite, avec des trous `{}` ;
- `src/langue/fr.txt`, les textes du jeu : dialogues, paroles au passage, lieux, objectifs, objets, personnages. Chaque ligne commence par l’empreinte du
  texte anglais (FNV-1a de ses mots), ce qui évite de mettre l’original dans le dépôt. Pour corriger une traduction, changer le texte après l’empreinte.

`tr` et `phrase` traduisent au moment d’afficher : le reste du code, les parties enregistrées et les déclencheurs gardent les noms anglais. Un texte sans
traduction s’affiche tel quel. La traduction vient des textes du jeu : comme le reste, elle est pour un usage privé.
La police des titres n’a pas d’accents : `Font::accent` les dessine à l’ouverture.

## Stèles
Devant une stèle (SIGNPOST), E ouvre sa citation antique, son image et sa source (SignpostInteract, MessageBoxScreen) ; E, Entrée, Échap ou un clic la
referme, et le jeu attend. Le texte français est une traduction de la version anglaise du jeu. Code : `src/steles.rs`.
Écart : le cadre et l’image grandissent avec l’écran. À essayer : `level <Content> Agora --play --at 850,-344`.

## Scènes bonus
L’accueil a une entrée « Bonus » dès qu’un dossier `Bonus` est trouvé : variable `APOTHEON_BONUS`, à côté de Content, du programme ou du projet, ou dans l’AppImage.
Il a la forme de Content, et `find` y regarde d’abord : une fiche, un niveau, une image (PNG au lieu de XNB) ou un objet s’y ajoutent sans toucher au jeu.
Rien n’y vient du jeu ; il s’y réfère seulement par ses noms.

- `scenes.txt` : la liste, avec le titre et ce que le joueur emporte ;
- `Settings/Bonus.xml` : les `<Map>` (nom, musique) ;
- `Dialog/*.txt` : des conversations en clair (le format est décrit dans `src/dialogue.rs`) ;
- `troie.py` : dessine le décor et écrit le niveau (demande Pillow).

Tout texte peut porter les deux langues : `anglais | français`. Les parties de ces scènes vont dans `emplacement4`, à part de l’histoire.

**Achille et Hector** (Iliade, XXII ; `src/bin/level/troie.rs`). Hector fuit trois fois autour des murailles pendant que les archers tirent du rempart : ne pas
s’arrêter. Le décor se répète tous les 300 unités, et le joueur revient au début sans que rien ne se voie. Puis vient le duel, Déiphobe qui n’est pas
Déiphobe, et un choix à la fin. La lance de Pélée revient en main après chaque lancer (DisqusReturn), ce qui vaut aussi pour le disque d’Hermès.
À essayer : `level <Content> troie-duel --play`, ou directement le duel : `--know "course treve" --at 228,-54`.

## Vidéos
Une nouvelle partie s’ouvre sur `Content/Videos/opening_720p.ogv`. Échap, B ou un clic droit propose de la passer. Si `credits_720p.ogv` est là aussi, Credits et la
fin de l’histoire la montrent ; sinon une page de texte en tient lieu. Sans le dossier `Videos`, on entre directement au village.
src/film.rs lit le fichier Ogg : images Theora (theora-rs) et son Vorbis (lewton), décodés au fil de l’eau par des bibliothèques écrites en Rust, sans rien
à installer. Les couleurs suivent le shader YUVToRGBA de FNA (BT.709). En retard, on saute des images, jamais du son. Écart : l’image garde ses proportions.

## Touches et manette
Options > Set Controls : choisir une ligne, valider, puis presser la touche, le bouton de souris ou le cran de molette voulu ; Échap renonce. Une touche déjà
prise est échangée avec l’ancienne. Reset All rend celles d’origine. Flèches, J, K et I restent des touches de rechange tant qu’on ne leur donne pas d’autre rôle.
Mouse Control : « Positional » désigne un point de l’écran ; « Directional », réglage d’origine du jeu, fait tourner le viseur autour du joueur.
src/keys.rs reprend Keybind.cs et DefaultKeys, src/pad.rs lit les manettes, qu’on peut brancher en cours de partie. Il n’y a rien à activer : l’affichage et
les réglages suivent ce que l’on vient de toucher, clavier ou manette.
À la manette : stick gauche pour aller, A sauter, B rouler, RT frapper, LT bouclier, RB lancer, X agir, Y nectar, LB changer de bouclier, croix haut et bas changer d’objet,
croix droite changer de case, croix gauche carnet, Back fabrication, stick gauche enfoncé armure, stick droit enfoncé regarder au loin, Start pause. Le stick droit
vise ; lâché, le joueur vise de lui-même l’adversaire le plus proche devant lui (ControlsFunc.SetFocus).
Écarts : Walk, Armor et Journal sont propres au portage, et leurs boutons sont ceux que le jeu donne à ses cartes et à Prev Inventory .
La manette vibre quand le joueur est blessé, et un saut s’écourte en lâchant A (HoldToJump).
Resolution et FullScreen ne changent la fenêtre qu’avec Apply. En plein écran, l’image a toujours la taille du bureau.

## Roulade
Ctrl, ou B à la manette : six dixièmes de seconde, une fois par seconde, vers la direction tenue ou droit devant. En roulant, on passe sous les coups hauts et les
plafonds bas, derrière l’adversaire, et l’on éteint ses flammes ; on ne frappe ni ne pare, mais le coup demandé part à la fin. Dans l’eau, c’est un élan de brasse.
Les adversaires roulent aussi, selon leur fiche (AIRollProb) : pirates, pillards, squelettes, officiers, satyres.
Écarts : au clavier, le jeu ne roule pas sans direction tenue ; ses adversaires roulent aussi en reculant ; ici, seulement pour passer dans le dos.

## Difficulté
Warrior, Champion ou Olympian (CFunc.DamageHit), par emplacement. On la choisit en commençant une partie, puis dans Options pendant le jeu ; Olympian s’ouvre
une fois l’histoire finie et ne se quitte plus. Écart : Champion par défaut, comme le portage jusqu’ici, là où le jeu commence en Warrior.
Chaque partie enregistrée garde une image, montrée dans Load Game. Manque l’option Shadows : le portage ne dessine pas les ombres portées.

## Parties enregistrées
F5 enregistre, F9 reprend la partie la plus récente, `level <Content> --continue` aussi dès le lancement.
Chaque changement de niveau enregistre de lui-même. Comme dans le jeu, trois parties de chaque sorte tournent
(rapide1 à 3, auto1 à 3), et on n’enregistre ni en combat ni dans les niveaux marqués NoSaving.
À la mort du joueur, on reprend la dernière partie enregistrée, ou l’entrée du niveau si elle est plus récente ;
dans ce second cas, avec toute sa santé.
Ce sont des fichiers texte (src/save.rs), dans `$XDG_DATA_HOME/apotheon-rust` (d’habitude ~/.local/share/apotheon-rust)
ou dans le dossier donné par `--saves` ; les parties du jeu d’origine ne sont ni lues ni touchées. Un fichier abîmé est
signalé et on essaie le précédent. Comme dans le jeu, les gardes reviennent quand on reprend une partie.
Les événements qui demandent une sauvegarde l’obtiennent, une fois le combat fini. Les parties d’avant les déclencheurs se relisent.

## Reste à faire
Reste de l’IA de combat, éclats des objets cassés, cordes, autres scénarios de niveau, brosses polygonales, couleur du niveau, fissures, échelle des
personnages, cas spéciaux de DrawBone.

En jeu, garder une direction fait accélérer jusqu’au sprint. Les info-bulles et l’interface demandent Content/Fonts,
Content/UI, Content/packed_UI_dict.xnb et Content/packed_UI_dict_texture.xnb.

Éclairage : plans LIGHTMAP et halos comme dans Krypton (L ou --no-light pour le couper), sans ombres
portées ni flou. Vignettage : Content/UI/hud-overlay.xnb. Les halos demandent Content/Lights.
