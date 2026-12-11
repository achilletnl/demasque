# Plume — launcher Android ultra-léger

APK de **32 Ko**, aucune dépendance, aucun service en arrière-plan, aucune icône chargée en mémoire.

## Fonctions
- **Accueil épuré** : horloge, date, batterie, RAM libre (avec une barre), jusqu'à 7 favoris en texte.
- **Tiroir d'applis** : glisser vers le haut. Recherche instantanée (insensible aux accents) ; « Entrée » ouvre le premier résultat.
- **Appui long** sur une appli : épingler, mode jeu, lancer avec Boost, infos, désinstaller.
- **Éco** : ouvre directement l'économiseur de batterie du système.
- **Boost** : ferme les processus en arrière-plan des autres applis.
- **Jeu** : liste des jeux (détectés automatiquement, ou ajoutés à la main). Au lancement d'un jeu : Boost, puis
  « Ne pas déranger » activé ; les notifications reviennent quand tu reviens sur l'accueil.

## Ce qui économise vraiment la batterie
- Interface **noir pur** : sur un écran OLED/AMOLED, un pixel noir est éteint.
- Pas de fond d'écran à afficher, pas d'animations en boucle, pas d'icônes.
- **Zéro activité en arrière-plan** : pas de service, pas de minuterie, pas de « nettoyage en temps réel »
  (ce type de nettoyage relance sans arrêt les applis fermées et consomme *plus* de batterie).

## Limites (imposées par Android, sans root)
- Depuis **Android 14**, une appli ne peut plus fermer les processus des autres : le Boost n'y a presque plus d'effet.
  C'est Android qui gère la RAM.
- Une appli ne peut pas régler le processeur (fréquence, gouverneur) sans root.

## Compiler
```bash
ANDROID_HOME=/chemin/vers/sdk ./build.sh   # build-tools 35 + platform android-35
```
Le script crée `plume.keystore` au premier lancement : **garde ce fichier**, il faut le même pour installer les mises à jour.
