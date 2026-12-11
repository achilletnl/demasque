# Prisme — launcher Android en Rust, effet « Liquid Glass »

Prisme remplace l'écran d'accueil d'Android. Il est écrit entièrement en Rust (NativeActivity, sans Java ni Kotlin)
et dessine son interface lui-même avec OpenGL ES 3 et des shaders de verre liquide : réfraction en lentille sur
les bords, dispersion chromatique, verre dépoli, reflets spéculaires.

**APK prêt à installer : [`dist/Prisme.apk`](dist/Prisme.apk)** (Android 8.0+, arm64 / armv7 / x86_64)

| Accueil | Bibliothèque | Index A–Z | Appui long | Recherche |
|---|---|---|---|---|
| ![](captures/1-accueil.png) | ![](captures/3-bibliotheque.png) | ![](captures/4-index.png) | ![](captures/5-menu.png) | ![](captures/6-recherche.png) |

## Installation
1. Copiez `dist/Prisme.apk` sur le téléphone et ouvrez-le (autorisez les « sources inconnues »).
2. Appuyez sur le bouton Accueil : Android propose Prisme. Choisissez **Toujours**.
   Sinon : *Paramètres → Applications → Applications par défaut → Application d'accueil → Prisme*
   (raccourci : appui long sur le fond → « Launcher par défaut »).

## Utilisation
| Geste | Action |
|---|---|
| Toucher un orbe | Ouvrir l'app |
| Glisser vers le haut / « Toutes les apps » | Bibliothèque (feuille de verre) |
| Glisser vers le bas sur l'accueil | Volet des notifications |
| Glisser à gauche / à droite sur l'accueil | Changer de fond (6 thèmes animés) |
| Appui long sur une app | Épingler / retirer, déplacer, infos, désinstaller |
| Appui long sur le fond | Menu Prisme (fond, launcher par défaut, réglages) |
| Toucher l'heure / la batterie | Alarmes / consommation de la batterie |
| Index à droite de la bibliothèque | Sauter à une lettre |
| Barre de recherche | Filtrer au clavier, Entrée lance le 1er résultat |

La bibliothèque affiche en tête des **suggestions** (vos apps les plus lancées). Jusqu'à 14 favoris en nid
d'abeille sur l'accueil, placés en bas de l'écran pour rester à portée du pouce. Réglages enregistrés dans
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
