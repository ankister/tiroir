# Tiroir — notes de développement

Fiche de reprise du projet : ce que fait l'application, comment elle est construite, ce qui a été décidé et testé, et ce qui reste à faire.

## Origine

L'application s'appelait **Rangeur** jusqu'à la version 1.0 (paquet `rangeur`, identifiant `fr.antoine.Rangeur`). Renommée **Tiroir** en 1.1. Réécrite de Python en **Rust** en 0.2, avec le même comportement et les mêmes fichiers (voir « Passage à Rust »).

**Numérotation** : la version Rust a d'abord été publiée en 2.0 (release GitHub retirée), puis renumérotée **0.2** (choix d'Antoine). Comme 0.2 est plus petit que 1.1 et 2.0, le paquet porte `Epoch: 1` : dnf voit `1:0.2` comme plus récent que `1.1` et `2.0` déjà installés. L'Epoch ne doit plus jamais redescendre ni disparaître du `.spec`. Une 2.0 installée ne propose pas la 0.2 d'elle-même (elle n'a pas la mise à jour intégrée) : installer la 0.2 une fois à la main.


Remplace un script Windows `Cleaner.bat` lancé à l'ouverture de session, puis un script Bash `rangement.sh` + unités systemd sous Fedora. Objectif : ranger automatiquement les fichiers qui arrivent dans des dossiers surveillés (Téléchargements, Bureau), avec des règles modifiables dans une interface graphique.

Environnement cible : **Fedora Workstation (GNOME)**, GTK 4, libadwaita ≥ 1.5. Construction : Rust ≥ 1.83 (gtk4-rs 0.10, libadwaita-rs 0.8).

## Fichiers

| Fichier | Rôle |
|---|---|
| `src/engine.rs` | Moteur : configuration, application des règles, historique, annulation, génération des unités systemd, reprise des anciennes installations. Aucune dépendance graphique. |
| `src/ui.rs` | Interface GTK4 / libadwaita. |
| `src/main.rs` | Point d'entrée : sans option, ouvre l'interface ; avec `--direct`, `--demarrage`, `--manuel`, `--appliquer`, `--retirer`, fait le travail du moteur sans initialiser GTK. |
| `tests/cli.rs` | Tests de bout en bout : le vrai programme dans un dossier personnel temporaire, avec de faux `systemctl`, `gio` et `xdg-user-dir`. |
| `install.sh` | Installation utilisateur (compile avec cargo, installe dans `~/.local`), migration depuis l'ancien script. |
| `desinstaller.sh` | Désinstallation (`--tout` efface aussi config et historique). |
| `fr.antoine.Tiroir.svg` | Icône. |
| `data/` | Fichiers du paquet RPM : `.desktop`, metainfo, unités systemd. |
| `LISEZMOI.md` | Guide utilisateur. |

Identifiant d'application : `fr.antoine.Tiroir`.

## Architecture

- L'interface ne fait **qu'éditer la configuration** et (ré)écrire les unités systemd. Le rangement tourne via systemd, **même application fermée**.
- Unités utilisateur générées dans `~/.config/systemd/user/` :
  - `tiroir.path` : une ligne `PathChanged=` par dossier surveillé → déclenche `tiroir.service`.
  - `tiroir.service` : `tiroir --direct` (attend `delai` secondes, n'applique que les règles « dès l'arrivée »).
  - `tiroir-demarrage.service` : `tiroir --demarrage` à l'ouverture de session (`WantedBy=default.target`), applique **toutes** les règles, y compris « au démarrage ».
- Modes du moteur : `--direct`, `--demarrage`, `--manuel` (bouton « Ranger maintenant », sans délai, règles « dès l'arrivée » seulement), `--appliquer` (écrit les unités, `daemon-reload`, active ou coupe la surveillance selon `actif`).
- Verrou `flock` (`~/.local/state/tiroir/verrou`) : un seul rangement à la fois.
- Les déplacements hors d'un dossier surveillé relancent une fois le service, qui ne trouve rien : pas de boucle.

## Paquet RPM

- `tiroir.spec` (x86_64, plus noarch). Fichiers : programme `/usr/bin/tiroir`, `.desktop`, icône hicolor, metainfo, unités dans `/usr/lib/systemd/user/`. Les bibliothèques Rust viennent d'une archive `tiroir-<version>-vendor.tar.xz` (`cargo vendor --locked`) : rpmbuild n'a pas besoin du réseau. `%check` lance `cargo test`.
- Les unités sont **fournies par le paquet**, pas générées : `tiroir.path` n'y a aucun `PathChanged=`. Le moteur écrit les dossiers dans un drop-in par utilisateur, `~/.config/systemd/user/tiroir.path.d/dossiers.conf`. Sans ce drop-in, systemd refuse `tiroir.path` (« lacks path setting ») ; il n'est activé qu'après l'écriture du drop-in.
- Mode détecté par `system_units_installed()` (présence de `/usr/lib/systemd/user/tiroir.service` ; la variable `TIROIR_SYSTEM_UNIT_DIR` change ce dossier, pour les tests seulement). Sinon, ancien comportement (unités générées avec le chemin du programme en cours), donc `install.sh` marche toujours.
- Au lancement, l'application appelle `ensure_units()` dans un fil : migration (`migrate_old_installs()`) puis `apply_units()` si le drop-in n'existe pas. Rien ne tourne pour un utilisateur tant qu'il n'a pas ouvert l'application une fois.
- Migration : coupe `rangement.*` s'ils sont activés ; retire les unités générées (repérées par `Description=Tiroir - `), `~/.local/share/tiroir`, le lanceur `~/.local/bin/tiroir`, l'entrée de menu et l'icône de `~/.local`. Config et historique gardés.
- `tiroir --retirer` (moteur `--retirer`) : désactive les unités pour l'utilisateur et supprime le drop-in. Un RPM ne peut pas nettoyer les dossiers personnels : après `dnf remove` sans `--retirer`, il ne reste que des liens d'activation morts et le drop-in, sans effet.
- Version 0.2 (passage à Rust). Licence : `GPL-3.0-or-later` pour Tiroir (fichier `LICENSE`, installé par `%license`), plus les licences des bibliothèques Rust incluses dans le programme (MIT, Apache-2.0, Unicode-3.0, Unlicense, Zlib), déclarées dans `License:`.
- Construit dans un conteneur Oracle Linux 10 (rpm 4.19, rust 1.97, gtk4 4.16, libadwaita 1.6) faute d'accès aux miroirs Fedora. Les variables `CARGO_PROFILE_RELEASE_DEBUG=2` et `CARGO_PROFILE_RELEASE_STRIP=false` gardent les infos de débogage pour le paquet `-debuginfo` (sinon cargo les retire et rpmbuild échoue sur un `debugsource` vide).
- Mise à jour 1.1 (Python, noarch) → 2.0 testée (même paquet que la 0.2 avant renumérotation ; montée 1.1 → 1:0.2 et 2.0 → 1:0.2 testée aussi) dans le conteneur : `/usr/share/tiroir` disparaît, la configuration et l'historique écrits par 1.1 sont relus tels quels.

## Reprise de Rangeur (ancien nom)

- Paquet : `Provides: rangeur = %{epoch}:%{version}-%{release}` / `Obsoletes: rangeur < 1.1-1` (l'Epoch dans `Provides` évite que Tiroir se rende lui-même obsolète, puisque 0.2 < 1.1) → `dnf install` de tiroir enlève rangeur. Metainfo : `<replaces>fr.antoine.Rangeur</replaces>`.
- `migrate_old_data()` (appelé par `load_config()`) : déplace `~/.config/rangeur` → `~/.config/tiroir` et `~/.local/state/rangeur` → `~/.local/state/tiroir` si la cible n'existe pas encore.
- `migrate_from_rangeur()` (appelé par `ensure_units()` et `--appliquer`) : `stop` + `disable` des unités `rangeur.*`, suppression des liens dans `default.target.wants`, des unités générées (`Description=Rangeur - `), du drop-in `rangeur.path.d`, et de la copie `~/.local/share/rangeur` (+ lanceur, `.desktop`, icône).
- Entre `dnf install` et le premier lancement de Tiroir, l'ancien `rangeur.path` peut rester actif en mémoire et déclencher un `rangeur.service` qui échoue (moteur supprimé) : sans effet sur les fichiers.

## Configuration (`~/.config/tiroir/config.json`)

```json
{
  "version": 1,
  "actif": true,
  "delai": 3,
  "conflit": "numeroter",
  "corbeille": true,
  "dossiers": ["/home/antoine/Téléchargements", "/home/antoine/Bureau"],
  "regles": [
    {
      "nom": "Torrents",
      "active": true,
      "extensions": ["torrent"],
      "prefixe": "",
      "source": "/home/antoine/Téléchargements",
      "action": "supprimer",
      "quand": "demarrage",
      "destination": ""
    }
  ]
}
```

- `conflit` : `numeroter` (`facture (1).pdf`), `ecraser`, `ignorer`.
- `corbeille` : suppression via `gio trash` ; en cas d'échec, suppression définitive.
- Règle : `extensions` et/ou `prefixe` (au moins un des deux, insensible à la casse) ; `source` vide = tous les dossiers surveillés ; `action` = `deplacer` | `supprimer` ; `quand` = `immediat` | `demarrage`.
- **Ordre des règles = priorité** : la première qui correspond s'applique ; si elle est « au démarrage », le fichier attend (les règles suivantes ne sont pas essayées).

Règles par défaut (reprises du script d'origine) : Torrents (supprimer au démarrage, Téléchargements) · G-code Ender 3 V2 (préfixe `CE3E3V2`) · G-code Ender 3 Max Neo (préfixe `CE3MAX`) · G-code autres → `Documents/Impression3D/Fichiers_gCode` · STL → `FichiersSTL` · PDF → `Téléchargements/PDF` · Images (jpg, png, webp) → `Images` · Programmes (exe, msi, iso, rpm, appimage) → `Programmes`. Seuls les G-code sont pris aussi sur le Bureau.

## Fichiers jamais touchés

Fichiers cachés, liens symboliques, sous-dossiers, fichiers vides (Firefox crée un fichier vide au début d'un téléchargement), extensions temporaires `.part`, `.crdownload`, `.tmp`, `.download`, `.partial`, `.!qb`, `.opdownload`.

## Historique et annulation

- `~/.local/state/tiroir/historique.jsonl`, 500 entrées max ; l'interface affiche les 30 dernières.
- Annuler un déplacement remet le fichier à sa place et l'ajoute à `ignores.json` pour que la surveillance ne le range pas aussitôt. L'entrée disparaît de la liste d'ignorés quand le fichier n'est plus là.
- Une suppression ne s'annule pas depuis l'application (passer par la corbeille).

## Passage à Rust (0.2)

- Même comportement que la version Python, vérifié par une comparaison automatique : les deux moteurs lancés sur 27 situations identiques (tri, conflits, corbeille en panne, annulation, configuration écrite à la main, `--appliquer`, `--retirer`, reprise de Rangeur, ancienne copie `install.sh`, avec et sans paquet) donnent les mêmes fichiers, octet pour octet (hors dates), et les mêmes appels à `systemctl`.
- Mêmes formats : `config.json` (indentation 2, clés inconnues conservées), `historique.jsonl` et `ignores.json` écrits avec les séparateurs `, ` et `: ` de Python. Une installation 1.x est reprise telle quelle, et l'inverse marche aussi.
- Un seul programme : les modes du moteur ne chargent pas GTK.
- `install.sh` compile avec cargo et installe le programme dans `~/.local/share/tiroir/tiroir`. La reprise d'une copie `~/.local` reconnaît l'ancienne copie Python (`tiroir_engine.py`) comme la nouvelle (`tiroir`).
- Interface : le choix en cas de conflit s'affiche sous son titre (il était coupé en « Garder les deux (numérot… ») ; la fenêtre d'une règle prend sa hauteur naturelle (680 px fixes coupaient la ligne « Dossier de destination »).
- Petits écarts volontaires : un fichier de configuration illisible affiche un message dans une fenêtre au lieu de faire planter l'application ; une erreur d'enregistrement s'affiche dans un toast ; « Remettre à sa place » ne bloque plus l'interface pendant un rangement.

## Mise à jour depuis GitHub (0.2)

- `src/update.rs` : `GET https://api.github.com/repos/ankister/tiroir/releases/latest` avec libsoup 3 (bibliothèque HTTP de GNOME, certificats du système via glib-networking, proxy du système respecté). 404 = aucune release publiée.
- Version comparée chiffre par chiffre (`v0.10` > `v0.3` > `0.2.0` ; l'Epoch du RPM n'entre pas en jeu, les tags restent `v0.x`). Les pré-versions ne sont pas proposées (`/releases/latest` les exclut).
- Paquet choisi : `tiroir-*.<arch>.rpm` de la release. Somme SHA-256 attendue : le champ `digest` que GitHub calcule pour chaque fichier joint, sinon un fichier `SHA256SUMS` joint à la release ; sans l'un ou l'autre, l'installation est refusée. Le fichier va dans `~/.cache/tiroir/`.
- Installation : `pkexec dnf install -y <fichier>` (fenêtre de mot de passe de polkit). Codes 126/127 de pkexec = annulé. Proposé seulement si Tiroir tourne depuis `/usr/bin/tiroir` ; sinon (install.sh, cargo run) la boîte propose la page de la release.
- Réglage `maj_auto` dans `config.json` (vrai par défaut) : recherche au lancement. Rien ne tourne en arrière-plan ensuite. Hors ligne : message dans la ligne « Version installée », pas de fenêtre.
- `TIROIR_UPDATE_URL` remplace l'adresse de l'API, pour les tests seulement.
- **Limites** : ce n'est pas l'usage habituel de Fedora (les mises à jour passent normalement par un dépôt dnf, que GNOME Logiciels et `dnf upgrade` suivent). Le paquet n'est pas signé : la somme SHA-256 prouve que le fichier est celui joint à la release, pas qui l'a publié ; un compte GitHub compromis pourrait publier un paquet piégé. Un dépôt COPR signé serait plus propre à terme.
- Tests : unitaires (versions, choix du paquet, sommes, notes), et sous Xvfb avec un faux serveur : bandeau, boîte de dialogue, téléchargement, somme fausse refusée, pkexec annulé, relance, réseau coupé, réglage coupé. Téléchargement réel du RPM de la release v2.0 (avant son retrait) depuis GitHub, somme vérifiée. Non testé : vraie installation par pkexec + dnf sur Fedora.

## Bugs corrigés en 0.2

- **Rafale de fichiers** : chaque fichier rangé relance `tiroir.service` une fois de plus (le déplacement modifie le dossier surveillé). Au-delà de la limite de démarrages par défaut de systemd (5 en 10 s), le service refusait de démarrer et, d'après `systemd.path(5)`, cette erreur se propage à `tiroir.path`, qui arrête de surveiller jusqu'à la session suivante. Correction : `StartLimitIntervalSec=0` dans `tiroir.service` (paquet et unités générées), et `reset-failed` avant de relancer la surveillance. La limite propre aux unités `.path` (200 déclenchements en 2 s) est gardée comme garde-fou contre une boucle. Pas encore vérifié sur un vrai Fedora.
- **Erreurs de `systemctl` masquées** : `apply_units` vérifie maintenant chaque `systemctl --user` (sauf `reset-failed` et les nettoyages d'anciennes unités, qui peuvent légitimement échouer). `--appliquer` sort en erreur avec le message de systemctl, l'application l'affiche dans une boîte de dialogue, `install.sh` s'arrête en l'expliquant.

## Choix faits et différences avec le script d'origine

- Pas d'écrasement par défaut (le `.bat` écrasait avec `move /y`) → réglable.
- Corbeille par défaut (le `.bat` supprimait définitivement) → réglable.
- `install.sh` désactive les anciennes unités `rangement.path`, `rangement-demarrage.service`, `rangement.service` ; leurs fichiers restent en place.
- « Au démarrage » = à l'ouverture de session (le gestionnaire systemd utilisateur), donc aussi après une déconnexion/reconnexion.

## Tests effectués (Ubuntu 24.04 virtuel, libadwaita 1.5, écran Xvfb)

Version 0.2 (Rust) : `cargo test` (tests unitaires et de bout en bout), comparaison avec le moteur Python (voir plus haut), et interface pilotée sous Xvfb : modification d'une règle, refus sans critère, réordonnancement, désactivation d'une règle, suppression avec confirmation, « Ranger maintenant », annulation depuis l'historique, coupure du rangement automatique, délai, choix en cas de conflit. Paquet construit et installé par-dessus la 1.1 dans Oracle Linux 10.

Version 1.x (Python) :

- Moteur : tri par extension (casse ignorée), préfixes G-code, restriction par dossier source, fichier vide et `.part` ignorés, numérotation en cas de conflit, règle « au démarrage » ignorée en mode manuel puis appliquée en mode démarrage, annulation + liste d'ignorés, génération du `.path`.
- Interface : affichage, ouverture d'une règle, création d'une règle (refus si aucun critère), réordonnancement, « Ranger maintenant ».
- Installation et désinstallation dans un dossier personnel temporaire.

**Non testé sur un vrai Fedora** : déclenchement réel par `tiroir.path`, activation des services utilisateur, entrée dans le menu GNOME, sélecteur de dossier via le portail, icône.

## Pistes pour la suite

- Vérifier le fonctionnement complet sur Fedora (voir « Non testé »).
- Notifications de bureau après un rangement.
- Critères supplémentaires : taille, âge du fichier, expression régulière sur le nom.
- Renommage automatique (date, compteur).
- Surveillance récursive optionnelle par dossier.
- Glisser-déposer pour réordonner les règles.
- Import / export des règles.
- Empaquetage Flatpak.
- Signer le RPM (Fedora 45 refuse les paquets non signés avec `rpm -i` ; `dnf install ./fichier.rpm` les accepte avec un avertissement).
