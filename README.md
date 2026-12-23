# weather-cli : `meteo`

La météo dans le terminal, avec un dessin ASCII et une réponse claire à la question « va-t-il pleuvoir ? ».

```
$ meteo --demo pluie

      .--.       DÉMO pluie (valeurs inventées) · mercredi 13:15
   .-(    ).     Pluie modérée
  (___.__)__)    6 °C (ressenti 4 °C)
   ' ' ' ' '     Vent O 18 km/h
  ' ' ' ' '      0,3 mm tombés en 15 min

  heure     13  14  15  16  17  18  19  20  21  22  23  00
  temp. °C   6   6   5   5   4   4   4   3   3   2   2   2
  pluie     ▄▄  ▅▅  ▇▇  ▄▄  ▂▂  ··  ··  ··  ··  ··  ··  ··
  risque %  85  85  85  85  85   5   5   5   5   5   5   5

  → Pluie jusqu'à 18 h, plus forte vers 15 h (risque 85 %).
```

Les gouttes se multiplient avec l'intensité et penchent avec le vent à partir de 25 km/h.

## Installer

Il faut `curl` (il assure la connexion HTTPS). Aucune bibliothèque Rust externe.

```sh
# NixOS / Nix
nix run github:johlem/weather-cli -- --demo pluie
nix profile install github:johlem/weather-cli

# Avec Rust (1.74 ou plus)
cargo install --git https://github.com/johlem/weather-cli
```

## Premiers pas

```sh
meteo --demo orage             # essai sans réseau, valeurs inventées
meteo chercher luxembourg          # plusieurs lieux portent ce nom
meteo "lëtzebuerg, LU"             # précise le pays
meteo defaut "lëtzebuerg, LU"      # enregistre ton lieu
meteo                          # et c'est tout
```

Deux lettres après la virgule désignent d'abord un pays : `DE` est l'Allemagne, pas le Delaware.

## Dans un script

```sh
meteo pluie --next 3h && notify-send "Prends un parapluie"
meteo --json > meteo.json
meteo --csv --heures 24 > meteo.csv
```

| Code de `meteo pluie` | Sens |
|---|---|
| 0 | pluie ou neige prévue |
| 1 | temps sec |
| 2 | erreur, ou données manquantes : l'outil ne tranche pas |

Hors d'un terminal, le dessin et les couleurs disparaissent. `--dessin` garde le dessin.

## Lire le résultat

- La colonne « 17 » donne la pluie **de 17 h à 18 h**. Open-Meteo publie le cumul de l'heure précédente ; `meteo` fait le décalage.
- La précision est d'une heure : `--next 2h` à 10 h 20 examine les tranches de 10, 11 et 12 h.
- `meteo pluie` décide sur la quantité prévue, même si le risque est faible ; la phrase indique ce risque.
- Sous 0,1 mm par heure, le temps est considéré comme sec.
- `?` signale une donnée absente. Elle n'est jamais remplacée par zéro ni estimée.
- Échelle fixe, en mm par heure : `▂` < 0,5 · `▃` < 1 · `▄` < 2 · `▅` < 4 · `▇` < 8 · `█` au-delà.

## Vie privée et sécurité

- Ni compte, ni clé, ni géolocalisation automatique.
- Le nom du lieu et ses coordonnées arrondies à deux décimales (environ 1 km) sont envoyés à Open-Meteo, qui voit aussi ton adresse IP. Ses conditions indiquent que les journaux sont supprimés après 90 jours.
- Cache dans `~/.cache/meteo` (prévisions : 10 min), lieu par défaut dans `~/.config/meteo/lieu`, lisibles par toi seul.
- Hors ligne, une prévision de moins de 6 h est réutilisée, avec un avertissement.
- HTTPS obligatoire, taille et durée des réponses limitées, caractères de contrôle retirés des textes reçus.

## Données et licence

Données : [Open-Meteo.com](https://open-meteo.com/) (CC BY 4.0). L'API gratuite est réservée à un [usage non commercial](https://open-meteo.com/en/terms).

Code sous licence Apache 2.0.

An independent project by [johlem.net](https://johlem.net)
