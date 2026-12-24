# Mixeur

Application Windows qui améliore ta voix pour Discord et les jeux, et règle le volume de chaque application. Écrite en Rust.

![Réglages du micro](docs/entree.png)

## Télécharger

Prends **Mixeur.exe** dans la dernière version publiée, page [Releases](../../releases/latest). Windows 10 ou 11, 64 bits.

1. Lance `Mixeur.exe`. L'app n'est pas signée : si Windows affiche un avertissement, clique sur **Informations complémentaires**, puis **Exécuter quand même**.
2. Au premier lancement, accepte l'installation de VB-CABLE (le micro virtuel), puis redémarre le PC.
3. Dans Discord, choisis `CABLE Output` comme périphérique d'entrée et désactive sa suppression de bruit.
4. Dans Mixeur, clique sur **Apprendre le bruit**, puis sur **Calibrer ma voix**.

Laisse l'app ouverte ou réduite : la fermer coupe le micro.

## Fonctions

**Entrée (micro)**
- Calibration automatique en 18 secondes
- Suppression du bruit de fond appris et réduction de bruit par IA (RNNoise)
- Filtre passe-haut, noise gate, compresseur
- Égaliseur paramétrique, jusqu'à 32 points
- Retour casque pour s'écouter

**Sortie**
- Volume et mute de chaque application
- Volume général de la sortie choisie

![Égaliseur](docs/egaliseur.png)
![Sortie](docs/sortie.png)

Les captures montrent des appareils et des niveaux d'exemple.

## Vie privée

Le son est traité sur ton PC et n'est jamais envoyé sur Internet. Les réglages sont dans `%APPDATA%\mixeur`. Un échantillon de bruit n'est enregistré que si tu cliques sur **Enregistrer l'échantillon**.

## Compiler

```
cargo run --release
```

Il faut Rust (stable) et les outils C++ de Visual Studio.

Pour publier une version, change `version` dans `Cargo.toml`, mets `NOTES.md` à jour, puis pousse un tag :

```
git tag v0.1.1
git push origin v0.1.1
```

## VB-CABLE et bibliothèques

L'app contient le pack VB-CABLE de VB-Audio, non modifié. VB-CABLE est un donationware, toute participation est la bienvenue : [www.vb-cable.com](https://www.vb-cable.com). Il garde sa propre licence.

Les licences des bibliothèques utilisées sont dans [LICENCES-TIERCES.txt](LICENCES-TIERCES.txt).
