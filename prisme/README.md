# Prisme — launcher Android en Rust, effet « Liquid Glass »

Prisme remplace l'écran d'accueil d'Android. Il est écrit entièrement en Rust (NativeActivity, sans Java ni Kotlin)
et dessine son interface lui-même avec OpenGL ES 3 et des shaders de verre liquide : réfraction en lentille sur
les bords, dispersion chromatique, verre dépoli, reflets spéculaires.

**APK prêt à installer : [`dist/Prisme.apk`](dist/Prisme.apk)** (Android 8.0+, arm64 / armv7 / x86_64)

| Accueil | Bibliothèque | Verre sur le défilement | Menu (appui long) | Recherche |
|---|---|---|---|---|
| ![](captures/accueil.png) | ![](captures/bibliotheque.png) | ![](captures/defilement.png) | ![](captures/menu.png) | ![](captures/recherche.png) |

| Océan | Braise | Minuit |
|---|---|---|
| ![](captures/ocean.png) | ![](captures/braise.png) | ![](captures/minuit.png) |

## Style « Liquid Glass »
- Toute l'interface est dessinée dans une image hors écran ; avant chaque couche de verre, ce qui est
  dessous est capturé (net + deux niveaux de flou). Le verre réfracte donc le **vrai contenu** :
  les icônes qui défilent se déforment sous la barre de recherche, l'accueil se floute sous la bibliothèque,
  tout l'écran se floute derrière un menu.
- Shader de verre : forme SDF arrondie, biseau en arc de cercle (réfraction forte au bord, centre clair),
  dispersion chromatique, effet Fresnel, liseré spéculaire fin dont la lumière tourne doucement.
- Accueil façon iOS 26 : widgets en verre (horloge analogique, date + batterie), grille d'icônes
  « squircle », pilule « Rechercher », dock en verre clair. Les icônes adaptatives Android sont
  redessinées sans le masque du système pour prendre la forme Prisme.
- Fonds animés : couches de soie pliées avec ombres portées et liserés (6 thèmes).

## Installation
1. Copiez `dist/Prisme.apk` sur le téléphone et ouvrez-le (autorisez les « sources inconnues »).
2. Appuyez sur le bouton Accueil : Android propose Prisme. Choisissez **Toujours**.
   Sinon : *Paramètres → Applications → Applications par défaut → Application d'accueil → Prisme*
   (raccourci : appui long sur le fond → « Launcher par défaut »).

## Utilisation
| Geste | Action |
|---|---|
| Toucher une icône | Ouvrir l'app (les 4 premières apps épinglées vont dans le dock) |
| Glisser vers le haut | Bibliothèque (feuille de verre) |
| Pilule « Rechercher » | Bibliothèque + clavier |
| Glisser vers le bas sur l'accueil | Volet des notifications |
| Glisser à gauche / à droite sur l'accueil | Changer de fond (6 thèmes animés) |
| Appui long sur une app | Épingler / retirer, déplacer, infos, désinstaller |
| Appui long sur le fond | Menu Prisme (fond, launcher par défaut, réglages) |
| Widget horloge / widget date | Alarmes / agenda |
| Index à droite de la bibliothèque | Sauter à une lettre |
| Barre de recherche | Filtrer au clavier, Entrée lance le 1er résultat |

La bibliothèque affiche en tête des **suggestions** (vos apps les plus lancées). Jusqu'à 24 apps épinglées
(4 dans le dock, le reste en grille). Réglages enregistrés dans
`prisme.cfg` (données internes de l'app).

## Code
| Fichier | Rôle |
|---|---|
| `src/lib.rs` | Point d'entrée `android_main`, boucle d'événements, entrées tactiles/clavier |
| `src/ui.rs` | Interface : mise en page, gestes, animations à ressort, menus |
| `src/render.rs` | Rendu GLES 3 : lots de primitives, fond, flou, passes de verre, atlas d'icônes |
| `src/shaders.rs` | Shaders GLSL (fond procédural, flou gaussien, verre liquide, UI en SDF) |
| `src/text.rs` | Texte (Inter embarquée + police système en secours) via fontdue |
| `src/android.rs` | JNI : apps installées, icônes, lancement, réglages, batterie, vibration |
| `src/platform.rs` | Trait `Platform` (Android réel ou simulé) |
| `src/bin/preview.rs` | Aperçu sur PC : la vraie UI rendue hors écran (Mesa), captures PNG |

## Compiler
```sh
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
cargo install cargo-apk
./build-apk.sh            # → dist/Prisme.apk
```
`build-apk.sh` crée une clé de signature dans `keystore/` (ignorée par git). Gardez-la : pour mettre à jour
l'app sans la désinstaller, l'APK doit être signé avec la même clé.

Aperçu sur PC (Linux, paquets `libegl1 libgles2 libegl-mesa0 libgl1-mesa-dri`) :
```sh
cargo run --release --bin preview -- apercu   # → apercu/*.ppm
```

Police Inter : SIL Open Font License.
