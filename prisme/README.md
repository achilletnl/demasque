# Prisme — launcher, clavier et navigateur Android en Rust, effet « Liquid Glass »

Trois applis qui partagent le même moteur Rust (`libprisme.so`) : rendu OpenGL ES 3 et shaders de verre
liquide (réfraction en lentille sur les bords, dispersion chromatique, verre dépoli, reflets, houle).

| APK (Android 8.0+, arm64 / armv7 / x86_64) | Rôle | Java |
|---|---|---|
| **[`dist/Prisme.apk`](dist/Prisme.apk)** | Écran d'accueil (launcher) | aucun (NativeActivity) |
| **[`dist/PrismeClavier.apk`](dist/PrismeClavier.apk)** | Clavier AZERTY (IME) | pont minimal : le service de saisie |
| **[`dist/PrismeWeb.apk`](dist/PrismeWeb.apk)** | Navigateur | pont minimal : héberge la WebView |

Android n'expose un service de clavier et le moteur web du système qu'en Java : ces deux applis ont donc
une petite classe Java qui ne fait que relayer les évènements. Toute l'interface, la logique et le dessin
sont en Rust.

## Écran d'accueil

| Accueil | Bibliothèque | Verre sur le défilement | Menu (appui long) | Recherche |
|---|---|---|---|---|
| ![](captures/accueil.png) | ![](captures/bibliotheque.png) | ![](captures/defilement.png) | ![](captures/menu.png) | ![](captures/recherche.png) |

| Océan | Braise | Minuit |
|---|---|---|
| ![](captures/ocean.png) | ![](captures/braise.png) | ![](captures/minuit.png) |

### Animations

| Entrée en cascade | Onde au toucher | Goutte du dock | Pilule → barre | Lancement en goutte |
|---|---|---|---|---|
| ![](captures/anim-entree.png) | ![](captures/anim-onde.png) | ![](captures/anim-dock.png) | ![](captures/anim-pilule.png) | ![](captures/anim-lancement.png) |

### Nouvel accueil et navigation par gestes
- Disposition par défaut : **Instagram, TikTok, Discord, Google Wallet, Play Store, Snapchat, WhatsApp**,
  une **barre de recherche Google** en verre (toucher = recherche, micro = recherche vocale) et un dock
  compact **Appel · Messages · Caméra** (applis Google en priorité, sinon celles du téléphone).
- Compatible avec la **navigation par gestes** d'Android 10+ : marges lues depuis le système, aucun geste
  Prisme dans les bandes du « retour » sur les bords, le geste Accueil referme la bibliothèque en douceur.
- Optimisé pour ne pas ralentir le téléphone : les captures de flou sont sautées quand rien n'a changé,
  le fond animé est limité à 12 images/s, zone morte sur le gyroscope, curseur sans rendu continu,
  capteurs coupés en arrière-plan, attente de 1 s entre deux évènements quand rien ne bouge.

## Verre liquide comme de l'eau
- **Houle** : la surface de chaque verre ondule en permanence (pentes de vagues animées dans le shader),
  ce qui fait bouger la réfraction et les reflets comme une flaque d'eau.
- **Gyroscope** : l'accéléromètre (lu en NDK pur, sur un fil dédié) penche le liquide, déplace la lumière
  et décale le fond en parallaxe. Les capteurs sont coupés quand l'accueil n'est plus visible.
- **Ondes au toucher** : chaque toucher lâche une onde circulaire (jusqu'à 6 à la fois) qui déforme le fond
  *et* traverse les verres. Plus on touche, plus le liquide s'agite.
- **Fusion de gouttes** : le shader réunit deux formes par « union douce » (smooth-min de SDF).
  Une bulle sort du dock sous l'icône pressée, le menu d'appui long coule hors de l'icône,
  le bord de la bibliothèque est étiré par le doigt.
- **Lancement** : une goutte de verre jaillit de l'icône et engloutit l'écran avant l'ouverture de l'app.
- Entrée de l'accueil et de la bibliothèque en cascade avec rebond, appui en ressort élastique,
  pilule « Rechercher » qui s'étire pour devenir la barre de recherche.

## Style « Liquid Glass »
- Toute l'interface est dessinée dans une image hors écran ; avant chaque couche de verre, ce qui est
  dessous est capturé (net + deux niveaux de flou). Le verre réfracte donc le **vrai contenu** :
  les icônes qui défilent se déforment sous la barre de recherche, l'accueil se floute sous la bibliothèque,
  tout l'écran se floute derrière un menu.
- Shader de verre : forme SDF arrondie, biseau en arc de cercle (réfraction forte au bord, centre clair),
  dispersion chromatique, effet Fresnel, liseré spéculaire fin dont la lumière tourne doucement.
- Accueil façon iOS 26 : widgets en verre (horloge analogique, date + batterie), grille d'icônes
  « squircle », barre de recherche Google, dock en verre clair. Les icônes adaptatives Android sont
  redessinées sans le masque du système pour prendre la forme Prisme.
- Fonds animés : couches de soie pliées avec ombres portées et liserés (6 thèmes).

## Prisme Clavier

| Suggestions | Bulle de touche | Accents (appui long) | Chiffres |
|---|---|---|---|
| ![](captures/clavier-suggestions.png) | ![](captures/clavier-bulle.png) | ![](captures/clavier-accents.png) | ![](captures/clavier-chiffres.png) |

- **Entièrement transparent, sans fond** : seules les touches en verre clair flottent au-dessus de l'appli ;
  lettres et icônes cernées d'un halo sombre pour rester lisibles sur fond clair comme sombre.
- AZERTY français, bulle de verre qui « coule » hors de la touche pressée.
- **Suggestions et correction** : 22 000 mots français classés par fréquence (préfixe, puis une faute de frappe).
- Appui long = accents (é è ê ë…), Maj une fois / verrouillée (double appui), double espace = « . ».
- Glisser sur la barre d'espace déplace le curseur ; effacer en continu passe au mot entier.
- La touche Entrée suit le champ (Aller, Chercher, Envoyer, Suivant…), clavier numérique pour les nombres.
- 6 thèmes. L'appli Prisme Clavier guide l'activation en deux étapes et propose un champ d'essai.

**Activer** : ouvrez *Prisme Clavier* → « Activer » (cochez Prisme Clavier dans les réglages) → « Choisir ».

## Prisme Web

| Accueil | Page | Barre repliée | Saisie | Menu | Onglets |
|---|---|---|---|---|---|
| ![](captures/web-accueil.png) | ![](captures/web-page.png) | ![](captures/web-barre-repliee.png) | ![](captures/web-saisie.png) | ![](captures/web-menu.png) | ![](captures/web-onglets.png) |

- Pages rendues par la **WebView du système, c'est-à-dire Chromium** (le moteur de Chrome) : compatibilité
  complète avec le web. Tout le reste est en Rust, dessiné dans une surface transparente au-dessus de la page.
- **Barre flottante en verre** en bas de l'écran (retour, adresse, onglets, menu) : elle réfracte la vraie page
  (captures `PixelCopy`), passe en encre foncée sur les pages claires et se replie en capsule quand on descend.
- Saisie avec suggestions (historique, favoris, recherche Google), onglets avec miniatures, favoris,
  partage, téléchargements, vidéos en plein écran, envoi de fichiers, liens vers les applis (tel:, intent:…).
- Peut devenir le navigateur par défaut (ouvre les liens http/https).

## Installation
1. Copiez `dist/Prisme.apk` sur le téléphone et ouvrez-le (autorisez les « sources inconnues »).
2. Appuyez sur le bouton Accueil : Android propose Prisme. Choisissez **Toujours**.
   Sinon : *Paramètres → Applications → Applications par défaut → Application d'accueil → Prisme*
   (raccourci : appui long sur le fond → « Launcher par défaut »).
3. Installez de la même façon `PrismeClavier.apk` et `PrismeWeb.apk`. Pour le navigateur par défaut :
   *Paramètres → Applications → Applications par défaut → Navigateur → Prisme Web*.

## Utilisation
| Geste | Action |
|---|---|
| Toucher une icône | Ouvrir l'app (les 3 premières apps épinglées vont dans le dock) |
| Glisser vers le haut | Bibliothèque (feuille de verre) |
| Barre Google / micro | Recherche Google (texte / voix) |
| Glisser vers le bas sur l'accueil | Volet des notifications |
| Glisser à gauche / à droite sur l'accueil | Changer de fond (6 thèmes animés) |
| Appui long sur une app | Épingler / retirer, déplacer, infos, désinstaller |
| Appui long sur le fond | Menu Prisme (fond, launcher par défaut, réglages) |
| Widget horloge / widget date | Alarmes / agenda |
| Index à droite de la bibliothèque | Sauter à une lettre |
| Barre de recherche | Filtrer au clavier, Entrée lance le 1er résultat |

La bibliothèque affiche en tête des **suggestions** (vos apps les plus lancées). Jusqu'à 24 apps épinglées
(3 dans le dock, le reste en grille). Réglages enregistrés dans
`prisme.cfg` (données internes de l'app).

## Code
| Fichier | Rôle |
|---|---|
| `src/lib.rs` | Point d'entrée `android_main`, boucle d'événements, entrées tactiles/clavier |
| `src/ui.rs` | Interface : mise en page, gestes, animations à ressort, menus |
| `src/render.rs` | Rendu GLES 3 : lots de primitives, fond, flou, passes de verre, atlas d'icônes |
| `src/shaders.rs` | Shaders GLSL (fond procédural, flou gaussien, verre liquide, UI en SDF) |
| `src/sensors.rs` | Accéléromètre via l'API NDK `ASensorManager` (fil dédié, filtre passe-bas) |
| `src/text.rs` | Texte (Inter embarquée + police système en secours) via fontdue |
| `src/android.rs` | JNI : apps installées, icônes, lancement, réglages, batterie, vibration |
| `src/platform.rs` | Trait `Platform` (Android réel ou simulé) |
| `src/util.rs` | Courbes d'animation, ressorts, horloge |
| `src/clavier/` | Prisme Clavier : touches, gestes, suggestions (`mots.rs`), réglages, JNI |
| `src/web/` | Prisme Web : barre, onglets, saisie, historique, adresses (`url.rs`), JNI |
| `android/java/` | Ponts Java minimaux du clavier et du navigateur |
| `src/bin/preview.rs` | Aperçu sur PC : la vraie UI rendue hors écran (Mesa), captures PNG |

## Compiler
```sh
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
cargo install cargo-apk
./build-apk.sh            # → dist/Prisme.apk, PrismeClavier.apk, PrismeWeb.apk
```
`build-apk.sh` crée une clé de signature dans `keystore/` (ignorée par git). Gardez-la : pour mettre à jour
l'app sans la désinstaller, l'APK doit être signé avec la même clé.

Aperçu sur PC (Linux, paquets `libegl1 libgles2 libegl-mesa0 libgl1-mesa-dri`) :
```sh
cargo run --release --bin preview -- apercu           # launcher → apercu/*.ppm
cargo run --release --bin preview -- apercu clavier   # clavier
cargo run --release --bin preview -- apercu web       # navigateur
```

Police Inter : SIL Open Font License. Liste de mots français : d'après FrequencyWords
(Hermit Dave, licence MIT), sous-titres OpenSubtitles.
