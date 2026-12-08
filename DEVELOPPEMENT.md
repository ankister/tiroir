# Tiroir — notes de développement

Fiche de reprise du projet : ce que fait l'application, comment elle est construite, ce qui a été décidé et testé, et ce qui reste à faire.

## Origine

L'application s'appelait **Rangeur** jusqu'à la version 1.0 (paquet `rangeur`, identifiant `fr.antoine.Rangeur`). Renommée **Tiroir** en 1.1.


Remplace un script Windows `Cleaner.bat` lancé à l'ouverture de session, puis un script Bash `rangement.sh` + unités systemd sous Fedora. Objectif : ranger automatiquement les fichiers qui arrivent dans des dossiers surveillés (Téléchargements, Bureau), avec des règles modifiables dans une interface graphique.

Environnement cible : **Fedora Workstation (GNOME)**, Python 3 système, GTK 4, libadwaita ≥ 1.5, PyGObject.

## Fichiers

| Fichier | Rôle |
|---|---|
| `tiroir_engine.py` | Moteur : configuration, application des règles, historique, annulation, génération des unités systemd. Aucune dépendance graphique. |
| `app.py` | Interface GTK4 / libadwaita. Importe le moteur. |
| `install.sh` | Installation utilisateur (sans sudo), migration depuis l'ancien script. |
| `desinstaller.sh` | Désinstallation (`--tout` efface aussi config et historique). |
| `fr.antoine.Tiroir.svg` | Icône. |
| `data/` | Fichiers du paquet RPM : lanceur, `.desktop`, metainfo, unités systemd. |
| `LISEZMOI.md` | Guide utilisateur. |

Identifiant d'application : `fr.antoine.Tiroir`.

## Architecture

- L'interface ne fait **qu'éditer la configuration** et (ré)écrire les unités systemd. Le rangement tourne via systemd, **même application fermée**.
- Unités utilisateur générées dans `~/.config/systemd/user/` :
  - `tiroir.path` : une ligne `PathChanged=` par dossier surveillé → déclenche `tiroir.service`.
  - `tiroir.service` : `tiroir_engine.py --direct` (attend `delai` secondes, n'applique que les règles « dès l'arrivée »).
  - `tiroir-demarrage.service` : `tiroir_engine.py --demarrage` à l'ouverture de session (`WantedBy=default.target`), applique **toutes** les règles, y compris « au démarrage ».
- Modes du moteur : `--direct`, `--demarrage`, `--manuel` (bouton « Ranger maintenant », sans délai, règles « dès l'arrivée » seulement), `--appliquer` (écrit les unités, `daemon-reload`, active ou coupe la surveillance selon `actif`).
- Verrou `fcntl` (`~/.local/state/tiroir/verrou`) : un seul rangement à la fois.
- Les déplacements hors d'un dossier surveillé relancent une fois le service, qui ne trouve rien : pas de boucle.

## Paquet RPM

- `tiroir.spec` (noarch). Fichiers : `/usr/share/tiroir/{app.py,tiroir_engine.py}`, lanceur `/usr/bin/tiroir` (`data/tiroir.sh`), `.desktop`, icône hicolor, metainfo, unités dans `/usr/lib/systemd/user/`.
- Les unités sont **fournies par le paquet**, pas générées : `tiroir.path` n'y a aucun `PathChanged=`. Le moteur écrit les dossiers dans un drop-in par utilisateur, `~/.config/systemd/user/tiroir.path.d/dossiers.conf`. Sans ce drop-in, systemd refuse `tiroir.path` (« lacks path setting ») ; il n'est activé qu'après l'écriture du drop-in.
- Mode détecté par `system_units_installed()` (présence de `/usr/lib/systemd/user/tiroir.service`). Sinon, ancien comportement (unités générées avec `ENGINE_PATH`), donc `install.sh` marche toujours.
- Au lancement, l'application appelle `ensure_units()` dans un fil : migration (`migrate_old_installs()`) puis `apply_units()` si le drop-in n'existe pas. Rien ne tourne pour un utilisateur tant qu'il n'a pas ouvert l'application une fois.
- Migration : coupe `rangement.*` s'ils sont activés ; retire les unités générées (repérées par `Description=Tiroir - `), `~/.local/share/tiroir`, le lanceur `~/.local/bin/tiroir`, l'entrée de menu et l'icône de `~/.local`. Config et historique gardés.
- `tiroir --retirer` (moteur `--retirer`) : désactive les unités pour l'utilisateur et supprime le drop-in. Un RPM ne peut pas nettoyer les dossiers personnels : après `dnf remove` sans `--retirer`, il ne reste que des liens d'activation morts et le drop-in, sans effet.
- Le lanceur accepte aussi `--manuel`, `--demarrage`, `--direct`, `--appliquer` (transmis au moteur).
- Version 1.1 (renommage). Licence déclarée `LicenseRef-proprietary` faute de licence choisie.
- Construit dans un conteneur Oracle Linux 10 (rpm 4.19) faute d'accès aux miroirs Fedora ; pas de `.pyc` livrés (ils dépendraient de la version de Python de construction).

## Reprise de Rangeur (ancien nom)

- Paquet : `Provides: rangeur` / `Obsoletes: rangeur < 1.1-1` → `dnf install` de tiroir enlève rangeur. Metainfo : `<replaces>fr.antoine.Rangeur</replaces>`.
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

## Choix faits et différences avec le script d'origine

- Pas d'écrasement par défaut (le `.bat` écrasait avec `move /y`) → réglable.
- Corbeille par défaut (le `.bat` supprimait définitivement) → réglable.
- `install.sh` désactive les anciennes unités `rangement.path`, `rangement-demarrage.service`, `rangement.service` ; leurs fichiers restent en place.
- « Au démarrage » = à l'ouverture de session (le gestionnaire systemd utilisateur), donc aussi après une déconnexion/reconnexion.

## Tests effectués (Ubuntu 24.04 virtuel, libadwaita 1.5, Python 3.12, écran Xvfb)

- Moteur : tri par extension (casse ignorée), préfixes G-code, restriction par dossier source, fichier vide et `.part` ignorés, numérotation en cas de conflit, règle « au démarrage » ignorée en mode manuel puis appliquée en mode démarrage, annulation + liste d'ignorés, génération du `.path`.
- Interface : affichage, ouverture d'une règle, création d'une règle (refus si aucun critère), réordonnancement, « Ranger maintenant ».
- Installation et désinstallation dans un dossier personnel temporaire.

**Non testé sur un vrai Fedora** : déclenchement réel par `tiroir.path`, activation des services utilisateur, entrée dans le menu GNOME, sélecteur de dossier via le portail, confirmation de suppression d'une règle, icône.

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
