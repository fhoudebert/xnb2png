#!/usr/bin/env python3
"""Dessine le décor de Troie et le niveau troie-duel. Rien ne vient des images du jeu : tout est tracé ici.

    python3 Bonus/troie.py          (demande Pillow)

Les dessins sont en gris ; le niveau les teinte. Une autre teinte donne la même ville de nuit.
Unités : 24 pixels. Le joueur mesure 7,25. Le sol est à y = -50, et le haut est négatif."""
import random
from pathlib import Path
from PIL import Image, ImageDraw, ImageFilter

HERE = Path(__file__).parent
SOL = -50.0          # le sol
# Le tour des murailles ; les mêmes nombres sont dans src/bin/level/troie.rs.
DEBUT, TOUR = 100.0, 300.0
NET = 2              # on dessine deux fois plus grand, puis on réduit


class Dessin:
    """Une image en gris, tracée en grand. Si `boucle`, ce qui sort à droite rentre à gauche."""

    def __init__(self, w, h, fond=None, boucle=False):
        self.w, self.h, self.boucle = w, h, boucle
        self.image = Image.new("LA", (w * NET, h * NET), (fond, 255) if fond is not None else (0, 0))
        self.d = ImageDraw.Draw(self.image)

    def poly(self, points, gris, alpha=255):
        for dx in ((-self.w, 0, self.w) if self.boucle else (0,)):
            self.d.polygon([((x + dx) * NET, y * NET) for x, y in points], fill=(gris, alpha))

    def boite(self, x, y, w, h, gris, alpha=255):
        self.poly([(x, y), (x + w, y), (x + w, y + h), (x, y + h)], gris, alpha)

    def rond(self, x, y, r, gris, alpha=255):
        for dx in ((-self.w, 0, self.w) if self.boucle else (0,)):
            self.d.ellipse([(x + dx - r) * NET, (y - r) * NET, (x + dx + r) * NET, (y + r) * NET], fill=(gris, alpha))

    def ecrire(self, nom):
        image = self.image.resize((self.w, self.h), Image.LANCZOS)
        image.save(HERE / "Brushes" / f"{nom}.png", optimize=True)


def appareil(d, x0, y0, w, h, clair, joint, rang=22, graine=1):
    """Des assises de pierres de taille, chacune d'un gris un peu différent."""
    hasard = random.Random(graine)
    y = y0
    while y < y0 + h:
        haut = min(rang + hasard.randint(-3, 3), y0 + h - y)
        # Les joints de la fin reprennent ceux du début : l'assise se répète.
        coupes, x = [], hasard.randint(0, 40)
        while x < w - 24:
            coupes.append(x)
            x += hasard.randint(38, 78)
        for a, b in zip(coupes, coupes[1:] + [coupes[0] + w]):
            g = clair + hasard.randint(-7, 7)
            for dx in (0, -w):
                gauche, droite = max(x0, x0 + a + dx + 1), min(x0 + w, x0 + b + dx - 1)
                if droite > gauche:
                    d.boite(gauche, y + 1, droite - gauche, haut - 2, g)
        y += haut


def creneaux(d, x0, y, w, pas, haut, gris, ombre):
    """Merlons arrondis, comme sur les fresques : larges, et serrés."""
    n = max(1, round(w / pas))
    pas = w / n
    for i in range(n):
        x = x0 + i * pas
        large = pas * 0.66
        d.boite(x + pas * 0.17, y + large / 2, large, haut - large / 2, gris)
        d.rond(x + pas / 2, y + large / 2, large / 2, gris)
        d.boite(x + pas * 0.17, y + haut - 3, large, 3, ombre)


def muraille():
    w, h = 600, 372
    d = Dessin(w, h, fond=64, boucle=True)
    appareil(d, 0, 0, w, h, 142, 64, graine=3)
    # Le pied est taluté : des pierres plus grosses, plus sombres.
    d.boite(0, h - 96, w, 96, 48)
    appareil(d, 0, h - 94, w, 94, 112, 48, rang=31, graine=8)
    # Une frise claire sous le chemin de ronde.
    d.boite(0, 0, w, 26, 30)
    d.boite(0, 4, w, 3, 220)
    d.boite(0, 20, w, 3, 220)
    for x in range(0, w, 24):
        d.poly([(x + 3, 18), (x + 12, 8), (x + 21, 18)], 220)
    # Des ressauts verticaux, tous les dix mètres ou presque : Troie VI en a.
    for x in (0, 300):
        d.boite(x, 26, 4, h - 26, 20)
        d.boite(x + 4, 26, 2, h - 26, 186)
    d.ecrire("troie-mur")


def parapet():
    d = Dessin(600, 64, boucle=True)
    creneaux(d, 0, 0, 600, 40, 52, 34, 90)
    d.boite(0, 50, 600, 14, 34)
    d.boite(0, 50, 600, 2, 200)
    d.ecrire("troie-creneaux")


def fenetre(d, x, y, w, h, fond, lueur=None):
    d.boite(x - 2, y - 2, w + 4, h + 4, min(255, fond + 46))
    d.boite(x, y, w, h, 12 if lueur is None else lueur)


def tour():
    w, h = 360, 760
    d = Dessin(w, h)
    d.boite(26, 78, w - 52, h - 78, 70)
    appareil(d, 26, 78, w - 52, h - 78, 166, 70, graine=5)
    # L'encorbellement et ses poutres.
    d.boite(8, 56, w - 16, 44, 178)
    d.boite(8, 56, w - 16, 3, 245)
    d.boite(8, 97, w - 16, 3, 24)
    for x in range(18, w - 20, 27):
        d.rond(x + 6, 110, 7, 120)
        d.rond(x + 6, 110, 4, 40)
    creneaux(d, 8, 0, w - 16, 43, 58, 178, 110)
    for y in (250, 520):
        d.boite(26, y, w - 52, 30, 30)
        d.boite(26, y + 3, w - 52, 2, 170)
        d.boite(26, y + 25, w - 52, 2, 170)
        for x in range(40, w - 40, 28):
            d.rond(x + 8, y + 15, 8, 150)
            d.rond(x + 8, y + 15, 4, 30)
    for x in (92, 164, 236):
        fenetre(d, x, 168, 32, 48, 92)
    for x in (128, 204):
        fenetre(d, x, 350, 28, 74, 92)
    # L'ombre du côté droit donne l'épaisseur.
    d.boite(26, 100, 3, h - 100, 160)
    d.ecrire("troie-tour")


def porte():
    """Les portes Scées : deux vantaux sous un linteau, et le triangle de décharge avec ses deux lions."""
    w, h = 480, 560
    d = Dessin(w, h)
    d.boite(0, 40, w, h - 40, 74)
    appareil(d, 0, 40, w, h - 40, 178, 74, rang=38, graine=11)
    d.boite(0, 34, w, 10, 235)
    # Le triangle, et deux chevaux dressés de part et d'autre d'une colonne : l'emblème de la ville.
    d.poly([(112, 232), (240, 64), (368, 232)], 24)
    d.boite(233, 104, 14, 122, 170)
    d.boite(224, 100, 32, 8, 200)
    d.boite(222, 222, 36, 8, 200)
    for s in (-1, 1):
        x = lambda v: 240 + s * v
        d.poly([(x(20), 226), (x(26), 190), (x(44), 176), (x(40), 150), (x(22), 138), (x(20), 128), (x(30), 120), (x(44), 124),
                (x(56), 146), (x(64), 176), (x(84), 196), (x(92), 226), (x(80), 226), (x(70), 206), (x(50), 200), (x(36), 226)], 232)
    d.boite(78, 232, w - 156, 40, 205)
    d.boite(78, 232, w - 156, 3, 250)
    d.boite(78, 269, w - 156, 3, 20)
    d.boite(100, 272, w - 200, h - 272, 14)
    for s in (0, 1):
        x = 106 + s * 137
        d.boite(x, 278, 131, h - 278, 92)
        for k in range(1, 4):
            d.boite(x + k * 33, 278, 2, h - 278, 30)
        for y in (300, 392, 484):
            d.boite(x, y, 131, 20, 176)
            for k in range(6):
                d.rond(x + 12 + k * 21, y + 10, 5, 250)
    d.ecrire("troie-porte")


def maison(d, hasard, x, sol, w, h, gris):
    d.boite(x, sol - h, w, h, gris)
    d.boite(x + w * 0.72, sol - h, w * 0.28, h, gris - 16)
    bord = min(255, gris + 30)
    d.boite(x - 3, sol - h, w + 6, 6, bord)
    if hasard.random() < 0.45:
        creneaux(d, x - 3, sol - h - 11, w + 6, 14, 12, gris, bord)
    etages = max(1, int(h // 52))
    for e in range(etages):
        y = sol - h + 20 + e * 52
        if y + 24 > sol:
            break
        if e and hasard.random() < 0.7:
            d.boite(x, y - 12, w, 3, bord)
        pas = hasard.choice((26, 32, 40))
        for fx in range(int(x + 12), int(x + w - 14), pas):
            if hasard.random() < 0.72:
                fenetre(d, fx, y, 9, 14, gris - 10)


def ville(nom, w, h, graine, gris, rangs, colline=None):
    """Des maisons à terrasses, serrées, rang sur rang ; `colline` : la citadelle au milieu."""
    hasard = random.Random(graine)
    d = Dessin(w, h, boucle=True)
    for r in range(rangs):
        x, teinte = 0, gris - r * 13
        base = h
        while x < w - 30:
            large = min(hasard.randint(70, 170), w - x)
            pente = 0
            if colline:
                # Plus haut vers le centre de la colline.
                loin = abs((x + large / 2) - colline[0]) / colline[1]
                pente = max(0.0, 1.0 - loin) * colline[2] * (1 - r / rangs)
            haut = hasard.randint(60, 130) + (rangs - 1 - r) * 46 + pente
            maison(d, hasard, x, base, large, haut, teinte + hasard.randint(-6, 6))
            x += large - 2
    if colline:
        temple(d, colline[0], h - colline[2] - rangs * 46 - 60, gris + 14)
    d.ecrire(nom)


def temple(d, x, y, gris):
    """Le temple d'Athéna, au sommet de Pergame : colonnes plus larges en haut qu'en bas."""
    w = 330
    d.boite(x - w / 2 - 26, y + 150, w + 52, 150, gris - 20)
    for k in range(1, 8):
        d.boite(x - w / 2 - 26, y + 150 + k * 19, w + 52, 1, gris - 60)
    d.boite(x - w / 2 - 26, y + 150, w + 52, 6, min(255, gris + 34))
    d.boite(x - w / 2, y + 36, w, 114, gris - 46)
    for i in range(8):
        cx = x - w / 2 + 22 + i * (w - 44) / 7
        d.poly([(cx - 9, y + 46), (cx + 9, y + 46), (cx + 7, y + 150), (cx - 7, y + 150)], gris + 26)
        d.boite(cx - 13, y + 38, 26, 9, min(255, gris + 40))
    d.boite(x - w / 2 - 14, y + 14, w + 28, 24, gris)
    d.boite(x - w / 2 - 14, y + 14, w + 28, 4, min(255, gris + 40))
    creneaux(d, x - w / 2 - 14, y, w + 28, 22, 15, gris, min(255, gris + 40))


def ciel():
    """Un dégradé, le soleil bas, et de longues traînées de nuages."""
    w, h = 1680, 640
    hasard = random.Random(4)
    d = Dessin(w, h, boucle=True)
    for y in range(h):
        d.boite(0, y, w, 1, int(168 + 84 * (y / h) ** 0.8))
    for _ in range(46):
        x, y = hasard.randint(0, w), hasard.randint(20, h - 180)
        long, g = hasard.randint(140, 520), 190 + int(60 * y / h) + hasard.randint(0, 14)
        for k in range(3):
            d.poly([(x + k * 30, y + k * 5), (x + long / 2, y + k * 5 - 4), (x + long - k * 40, y + k * 5), (x + long / 2, y + k * 5 + 4)], min(g, 250))
    # Le disque et ses anneaux, à la façon d'une coupe peinte.
    for r, g in ((150, 226), (128, 236), (104, 246), (82, 255)):
        d.rond(1180, 300, r, g)
    d.image = d.image.filter(ImageFilter.GaussianBlur(1.5))
    d.ecrire("troie-ciel")


def source():
    """Un bassin de pierre où coule une source : il y en a deux, l'une chaude et l'autre froide."""
    w, h = 300, 190
    d = Dessin(w, h)
    d.boite(18, 40, 54, 150, 96)
    d.boite(12, 32, 66, 12, 150)
    d.rond(45, 84, 19, 150)
    d.rond(45, 84, 14, 60)
    d.rond(39, 80, 3, 220)
    d.rond(51, 80, 3, 220)
    d.boite(41, 90, 8, 5, 20)
    for k in range(4):
        d.poly([(50, 92 + k), (78 + k * 6, 108), (96 + k * 8, 140), (92 + k * 8, 140), (74 + k * 6, 112), (50, 97 + k)], 225)
    d.poly([(66, 138), (290, 138), (278, 190), (78, 190)], 104)
    d.boite(60, 130, 236, 12, 165)
    d.boite(74, 141, 208, 4, 235)
    for x in range(92, 270, 26):
        d.rond(x + 6, 166, 9, 150)
        d.rond(x + 6, 166, 5, 70)
    d.ecrire("troie-source")


class Niveau:
    def __init__(self):
        self.entites, self.id = [], 7000000

    def pose(self, genre, x, y, w, h, **reste):
        self.id += 1
        champs = "".join(f"<{k}>{v}</{k}>" for k, v in reste.items() if v is not None)
        self.entites.append(f'    <Entity xsi:type="{genre}"><ID>{self.id}</ID><Position><X>{x:.3f}</X><Y>{y:.3f}</Y></Position>'
                            f"<Width>{w:.3f}</Width><Height>{h:.3f}</Height>{champs}</Entity>")

    def brosse(self, plan, image, x, y, w, h, teinte, etire=False, solide=False, **reste):
        """`x` et `y` : le coin haut-gauche. `teinte` : un nom de Settings/Colors.xml, ou (r, v, b)."""
        couleur = {"BrushColor": teinte} if isinstance(teinte, str) else {"Color": "".join(f"<{c}>{v}</{c}>" for c, v in zip("RGBA", (*teinte, 255)))}
        oui = lambda v: "true" if v else None
        self.pose("Brush", x + w / 2, y + h / 2, w, h, Layer=plan, TextureName=f"Brushes\\{image}", Stretch=oui(etire), Solid=oui(solide), **couleur, **reste)

    def horizon(self, plan, part, image, periode, haut, hauteur, teinte):
        """Un plan lointain défile moins vite (`part`). Sa période divise (1 - part) fois un tour : le retour ne se voit pas."""
        tour = (1 - part) * TOUR
        assert abs(tour / periode - round(tour / periode)) < 1e-6, (plan, tour, periode)
        x = -periode
        while x < 520 * (1 - part) + 60:
            self.brosse(plan, image, x, haut - part * (SOL - 4), periode, hauteur, teinte, etire=True)
            x += periode

    def ecrire(self, nom, fond):
        r, v, b = fond
        texte = ['<?xml version="1.0"?>', "<!-- Écrit par Bonus/troie.py -->", '<LevelSection xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">',
                 "  <Width>520</Width>", "  <Height>150</Height>", "  <Entities>", *self.entites, "  </Entities>",
                 f"  <Color><R>{r}</R><G>{v}</G><B>{b}</B><A>255</A></Color>", "</LevelSection>", ""]
        (HERE / "Levels" / f"{nom}.xml").write_text("\n".join(texte), encoding="utf-8")


def duel():
    n = Niveau()
    or_ = (236, 178, 96)
    # Du plus loin au plus près.
    n.horizon("HORIZON3", 0.3, "troie-ciel", 105.0, -106, 62, (255, 214, 140))
    n.horizon("HORIZON2", 0.15, "troie-citadelle", 127.5, -93, 42, (246, 196, 124))
    n.horizon("HORIZON1", 0.075, "troie-maisons", 69.375, -81, 24, (232, 168, 96))
    haut, debut, fin = SOL - 15.5, 0.0, 525.0
    x = debut
    while x < fin:
        n.brosse("BACKGROUND", "troie-mur", x, haut, 25, 15.5, or_, etire=True)
        n.brosse("FOREGROUND", "troie-creneaux", x, haut - 2.4, 25, 2.67, or_, etire=True)
        x += 25
    # Le chemin de ronde : on le traverse par-dessous, et les traits aussi.
    n.brosse("FOREGROUND", "_fullblack", debut, haut, fin - debut, 0.5, "White", solide=True, TopOnly="true")
    # Ce qui se répète à chaque tour ; les tours et la porte avancent sur le rempart. Les sources sont en 250, la porte en 175.
    for tour in (-1, 0, 1):
        d = tour * TOUR
        for cx in (152, 198, 330):
            n.brosse("FOREGROUND", "troie-tour", cx + d - 7.5, SOL - 31.6, 15, 31.6, or_, etire=True)
        n.brosse("FOREGROUND", "troie-porte", 175 + d - 10, SOL - 23.3, 20, 23.3, or_, etire=True)
        for cx, sens in ((240, None), (262, "true")):
            n.brosse("BACKGROUND", "troie-source", cx + d - 6.25, SOL - 7.9, 12.5, 7.9, or_, etire=True, FlippedHorizontal=sens)
        for cx, image, w, h in ((118, "flora-conetree01", 0, 0), (222, "flora-conetree02", 0, 0), (290, "flora-conetree02", 0, 0), (372, "flora-conetree02", 0, 0)):
            taille = TAILLES[image]
            n.brosse("BACKGROUND", image, cx + d - taille[0] / 2, SOL - taille[1] + 0.4, *taille, "Red Line")
        for cx in range(104, 400, 9):
            if (cx * 7) % 5 < 3:
                g = TAILLES["flora-grass04"]
                n.brosse("FOREGROUND", "flora-grass04", cx + d, SOL - g[1] + 0.2, *g, "Red Line")
    # Le sol, d'un seul tenant, et la terre dessous.
    n.brosse("FOREGROUND", "_fullblack", debut - 20, SOL + 0.4, fin + 40, 40, "White")
    n.brosse("FOREGROUND", "floor-rocks01", debut - 20, SOL, fin + 40, 2.5, "Red Line", solide=True)
    n.brosse("FOREGROUND", "floor-squarespiral03", debut - 20, SOL + 6, fin + 40, 2.5, "Red Line")
    n.brosse("FOREGROUND", "foundation-brick04", debut - 20, SOL + 9, fin + 40, 22, "Red Wall")
    n.brosse("LIGHTMAP", "_fullwhite", debut - 40, -130, fin + 80, 120, "White")
    for x, tag in ((212, "lice1"), (290, "lice2"), (234, "halte"), (1, "bord1"), (522, "bord2")):
        n.pose("GameObject", x, SOL - 20, 1, 60, Layer="GAME", Classfile="Special\\InvisibleWall", Tag=tag)
    for x, tag in ((620, "fuite"), (250, "sources")):
        n.pose("GameObject", x, SOL - 3.7, 1, 1, Classfile="Editor\\repere", Tag=tag)
    joueur = dict(Layer="GAME", State="UP")
    n.pose("Character", 128, SOL - 3.7, 3.5, 7.25, Classname="Player", FacingLeft="false", **joueur)
    n.pose("Character", 176, SOL - 3.7, 3.5, 7.25, Classname="troie\\hector", FacingLeft="true", AIState="STATIONARY", **joueur)
    for x in (208, 232, 268, 290, 312, 336, 362):
        n.pose("Character", x, haut - 3.7, 3.5, 7.25, Classname="troie\\archer", FacingLeft="true", AIState="STATIONARY", **joueur)
    n.ecrire("troie-duel", (226, 150, 66))


# Largeur et hauteur des plantes du jeu, en unités.
TAILLES = {"flora-conetree01": (8.33, 28.33), "flora-conetree02": (6.67, 19.17), "flora-tree13": (5.79, 37.29), "flora-grass04": (5, 2.08)}

if __name__ == "__main__":
    muraille()
    parapet()
    tour()
    porte()
    ville("troie-maisons", 1110, 384, 21, 176, 3)
    ville("troie-citadelle", 2040, 672, 9, 202, 4, colline=(1020, 760, 250))
    ciel()
    source()
    duel()
