# Scènes bonus : ce qui est possible

Analyse faite sur les fichiers du jeu et sur l'état du portage.

**Fait** : le dossier `Bonus` et son entrée de menu, et le duel d'Achille et d'Hector (voir le README). Le décor de Troie (rempart, tours, porte Scée, ville, citadelle, ciel, sources)
est dessiné par `Bonus/troie.py`, d'après l'ambiance des images fournies, sans rien en reprendre. Il est en gris et se teinte : la même ville servira de nuit pour le cheval.
**Pas encore** : les images isolées des personnages (la tête du Minotaure), un éditeur.

## En bref
- Les quatre scènes de l'Iliade sont faisables avec les dessins, les gestes et les sons existants. **Le duel d'Achille et d'Hector marche déjà** : deux fiches XML suffisent, sans une ligne de Rust.
- Le cheval de Troie demande un seul vrai dessin neuf, le cheval lui-même. L'intérieur de la ville se bâtit avec les briques de l'Agora.
- Hors de l'Iliade, les plus proches sont Orphée, Thésée et Polyphème : le jeu contient les Enfers complets, des têtes de Minotaure qu'il n'emploie pas, et des cyclopes.
- Le vrai travail n'est pas le moteur mais les niveaux : aucun outil du portage ne permet encore de les dessiner.

## Ce qui a été essayé
Un dossier à part, avec des liens vers Content et trois fiches ajoutées :

| Essai | Résultat |
|---|---|
| Achille et Hector, placés dans `Ares-Diomedes` | Ils se reconnaissent, s'attaquent, parent, se blessent. Le joueur regarde. |
| Hector avec le grand bouclier d'Ajax (`Shields\Ajax`) | S'affiche et pare. |
| Un Minotaure (`torso-minotaur01`), hache en main, plus grand qu'un homme | Il se bat, mais sa tête de taureau ne s'affiche pas (voir plus bas). |

La fiche d'Hector, en entier :

```xml
<CharacterClass>
  <Name>Hector</Name>
  <BaseFile>ares\gladitor</BaseFile>
  <RandomSkins><string>ares\warrior04</string></RandomSkins>
  <CharacterColor>Red</CharacterColor>
  <Team>4</Team>
  <AIType>CULTIST</AIType>                   <!-- ce qu'il est -->
  <Health>200</Health>
  <RandomItems><string>Weapons\doru</string></RandomItems>
  <RandomItems2><string>Shields\Ajax</string></RandomItems2>
  <CharacterActions>
    <CharacterAction>
      <AIType>MILITIA</AIType>               <!-- ceux qu'il attaque -->
      <Focus>true</Focus>
      <FocusDistance>90</FocusDistance>
      <FocusLostDistance>120</FocusLostDistance>
      <Attack>true</Attack>
      <OnFocusAIState>COMBAT</OnFocusAIState>
    </CharacterAction>
  </CharacterActions>
</CharacterClass>
```

## Ce que le jeu apporte, et ce qui manque

| Besoin | Existe déjà | Manque |
|---|---|---|
| Guerriers | Une cinquantaine de têtes casquées, cuirasses, huit « warrior » d'Arès, hoplites et amazones des arènes en ligne | Rien |
| Batailles de camps | Milice contre pillards (`AIType`, `Team`), générateurs de combattants | Une jauge de camp : vagues, objectif perdu ou tenu |
| Navires | Coques, voile, poupe, baliste, chars, chariots | Un navire qui brûle peu à peu |
| Feu | Torche, pots d'huile, personnages en flammes, particules de feu et de fumée | Le feu qui prend au décor et s'étend |
| Dieux | Apollon, Arès, Athéna, Artémis, Hadès, Perséphone, Charon, Zeus, Poséidon... dessinés et animés | Rien |
| Gestes | Boiter, pleurer, blessé assis, jouer de la lyre ou du luth, se figer en statue, voler | Porter un corps, tirer une corde |
| Montures | Cheval, hippocampe | Une monture ailée |
| Décors sans emploi | Seize arènes du jeu à plusieurs (ruines, grottes, villa, navire, géants), avec leurs points de passage | Un départ pour le joueur (sans lui, le portage n'y joue pas), et une histoire |
| Paroles | Le système de dialogues | Un format lisible pour en écrire (les originaux sont en XNB), et des voix |

Trois chantiers communs à toutes les scènes, à faire une seule fois :

1. **Un dossier `Bonus` à côté de Content**, lu en premier. Il ne contient que nos fiches, nos niveaux et nos images : on peut le publier, le jeu non. Une entrée « Bonus » au menu.
2. **Les images isolées.** Le moteur ne prend les membres que dans les grandes planches. Il faut qu'il sache aussi lire une image seule : c'est ce qui prive le Minotaure de sa tête. Petit travail.
3. **Un moyen de dessiner les niveaux.** Écrire à la main un niveau de 200 à 1 200 éléments n'est pas tenable. Deux voies : un petit éditeur dans `level` (poser, déplacer, enregistrer), ou un assemblage de morceaux de niveaux existants par script. Pour une première scène, une des seize arènes inemployées peut suffire. Le jeu d'origine a son propre éditeur, mais je n'ai pas vérifié qu'il s'ouvre sur ta version.

## L'Iliade, avec les ressources du jeu
Taille : **S** surtout des fiches et un niveau ; **M** une ou deux mécaniques à écrire ; **L** plusieurs mécaniques et du décor.

### Duel d'Achille et d'Hector (chant XXII) : S
- **Scène** : Achille poursuit Hector trois fois autour des murailles ; Athéna trompe Hector sous les traits de Déiphobe, puis rend sa lance à Achille.
- **On joue** Achille. Une course au pied des murs, puis le duel. La lance revient en main après chaque lancer.
- **Ressources** : les deux fiches essayées, les murs et les tours de l'Agora, Athéna, la statue géante d'Achille (`statue-giant-achillies01`).
- **À écrire** : Hector qui fuit le long d'un chemin avant de se battre, la lance qui revient.
- **Pourquoi commencer par là** : tout le reste (dossier, menu, niveau) s'y met au point sur une petite scène.

### La peste d'Apollon (chant I) : M
- **Scène** : neuf jours durant, Apollon frappe le camp achéen de ses flèches, les mules et les chiens d'abord, puis les hommes.
- **On joue** un Achéen : sauver assez de malades, les mener aux guérisseurs, et rendre Chryséis.
- **Ressources** : Apollon et son arc, les guérisseurs (`healer`, `asclepian`), chiens et chevaux, les gestes de boiteux et de blessé, le nuage vert (`env-clouds-green`), les corps entassés.
- **À écrire** : l'état « malade » (santé qui baisse, démarche, contagion à proximité), les flèches qui tombent du ciel avec une ombre pour prévenir. Le poison des Enfers sert de départ.

### Arès contre Diomède et Athéna (chant V) : M
- **Scène** : Athéna monte sur le char de Diomède, détourne la lance d'Arès et guide celle du héros, qui blesse le dieu au flanc.
- **On joue** Diomède, allié à Athéna ; c'est l'envers du combat que le jeu propose déjà.
- **Ressources** : les trois personnages sont là, Arès plus grand qu'un homme, avec ses attaques ; le décor de sang et de bronze aussi.
- **À écrire** : Athéna en alliée qui pare pour le joueur à intervalles réguliers et ouvre la garde d'Arès ; Arès qui s'enfuit vers l'Olympe au lieu de mourir. Le char peut rester un décor.

### L'attaque des vaisseaux (chants XV à XVII) : L
- **Scène** : Hector et les Troyens atteignent les navires, torches en main. Ajax les repousse depuis les ponts. Patrocle arrive sous les armes d'Achille, chasse les Troyens, puis tombe ; les Grecs se battent pour son corps.
- **Deux temps** :
  1. *Les navires.* Des vagues de porteurs de torches ; chaque navire a sa jauge de feu, qu'on fait baisser en l'éteignant. Ajax tient un pont.
  2. *Le corps.* Patrocle est mort. Les Troyens le tirent vers Troie, les Grecs vers le camp : il avance du côté le plus nombreux. Perdu s'il atteint les lignes troyennes.
- **Ressources** : coques, torches, pots d'huile, bouclier d'Ajax, combats de groupes, et la marée de Poséidon si l'on veut la mer derrière.
- **À écrire** : le feu sur le décor, les vagues, le corps que l'on tire, les jauges. C'est la plus riche, et la plus longue.
- **Un détail** : dans le poème, Ajax et Patrocle ne défendent pas le camp ensemble. Ajax tient, puis Patrocle vient le relever. Les deux temps ci-dessus le respectent.

## Le cheval de Troie, avec des ressources ajoutées : L
L'Iliade s'arrête avant : l'épisode vient de l'Odyssée (chants IV et VIII) et de l'Énéide (livre II).

- **Scène** : la nuit, le cheval sur la place, la ville endormie après la fête. On en sort par une trappe, on élimine les sentinelles sans donner l'alerte, on ouvre les portes ; puis c'est l'incendie et la fuite d'Énée, son père sur le dos.
- **Déjà là** : la place, les maisons, les remparts et les toits de l'Agora et de l'Acropole ; les gardes qui entendent, cherchent et donnent l'alerte ; les fêtards de Dionysos ; l'attaque dans le dos ; l'obscurité et les lanternes.
- **À dessiner** : le cheval, de profil, creux, sur ses roues, aussi haut qu'une maison. Le style s'y prête : silhouette noire, traits clairs. `statue-horse` et les roues de `object-wagon01` donnent le ton, mais je conseille un dessin neuf en planches : agrandie, la statue se verrait floue.
- **À dessiner en plus, si l'on veut** : la porte Scée, l'intérieur du cheval, Énée portant Anchise.
- **À écrire** : presque rien, si l'on garde l'infiltration. L'incendie reprend le feu de l'attaque des vaisseaux.

Les dessins neufs doivent être de nous : ainsi le dossier `Bonus` reste publiable.

## Autres mythes, du plus proche au plus lointain

| Mythe | Ce qui est déjà là | Ce qui manque | Taille |
|---|---|---|---|
| **Ulysse et Polyphème** | Les cyclopes et leurs attaques, grottes, rochers à lancer, le vin qui enivre | Le pieu, la sortie sous les moutons | S |
| **Actéon** | Artémis, les loups et les chiens, et le joueur changé en cerf, tel quel | Un niveau : voir la déesse au bain, puis fuir sa propre meute | S |
| **Orphée et Eurydice** | Tous les Enfers, Charon, Hadès, Perséphone, les ombres, la lyre et le geste d'en jouer | Endormir les ombres en jouant ; remonter sans se retourner (le joueur regarde la souris : la règle est toute trouvée) ; Cerbère à dessiner | M |
| **Thésée et le Minotaure** | Deux têtes et un torse de Minotaure, un taureau complet avec sa course, les égouts de l'Agora, le labyrinthe tournant d'Athéna | Lire les images isolées, le fil d'Ariane (une ligne qui suit le joueur) | M |
| **Bellérophon et Pégase** | La Chimère, déjà un combat du jeu ; le cheval que l'on monte ; des ailes (gardes, griffon) | Un cheval ailé à assembler, et sa façon de voler | M |
| **Persée et Méduse** | Le bouclier miroir qui renvoie les traits, la faucille, les sandales d'Hermès, l'invisibilité, les personnages figés en statue | La tête de Méduse, son regard (figé si on la voit, sauf dans le miroir) | M |
| **La gigantomachie** | Les géants et leur arène (`ldm-giants`) | Des vagues, et un but | M |
| **Le retour d'Ulysse** | L'arc, une grande salle, des convives | L'épreuve des haches, les prétendants qui s'arment peu à peu | M |

Ma préférence va à **Orphée** : les Enfers sont le plus beau décor du jeu, et « ne pas se retourner » est une règle qu'aucun combat du jeu n'a.

## Ordre proposé
1. Le dossier `Bonus`, les images isolées, l'entrée de menu.
2. Le duel d'Achille et d'Hector, qui éprouve le tout.
3. Un petit éditeur, ou l'assemblage par script, selon ce que le duel aura appris.
4. Orphée, puis Thésée.
5. L'attaque des vaisseaux, puis le cheval de Troie, qui partagent le feu et les vagues.
