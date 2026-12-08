<p align="center">
  <img src="fr.antoine.Tiroir.svg" width="96" alt="Icône de Tiroir">
</p>

<h1 align="center">Tiroir</h1>

<p align="center">
  Range automatiquement les fichiers qui arrivent dans tes dossiers, selon tes propres règles.<br>
  Petite application GNOME (GTK 4 / libadwaita, écrite en Rust) pour Fedora Workstation.
</p>

<p align="center">
  <img src="captures/fenetre-principale.png" width="600" alt="Fenêtre principale de Tiroir">
</p>

## Présentation

Tiroir surveille des dossiers de ton choix (Téléchargements, Bureau…) et range chaque nouveau fichier selon des règles que tu définis : une facture PDF part dans `Téléchargements/PDF`, un G-code d'imprimante 3D dans le bon sous-dossier de `Documents`, un `.torrent` part à la corbeille à l'ouverture de session…

Le rangement passe par des unités **systemd utilisateur** : il continue quand l'application est fermée. L'application ne sert qu'à régler les règles et à consulter l'historique.

Tiroir s'appelait **Rangeur** jusqu'à la version 1.0. La version 1.1 reprend automatiquement les règles et l'historique de Rangeur. Depuis la version 0.2, Tiroir est écrit en Rust (il l'était en Python) ; les règles, l'historique et les services systemd des versions précédentes sont repris tels quels.

## Fonctionnalités

- **Dossiers surveillés** : seuls les fichiers posés directement dans ces dossiers sont traités, pas ceux des sous-dossiers.
- **Règles** choisies par extension (`pdf, jpg`…), par début de nom (`CE3E3V2`…), ou les deux, sans tenir compte des majuscules. Une règle peut se limiter à un seul dossier surveillé.
- **Ordre = priorité** : les règles sont lues de haut en bas et la première qui correspond s'applique. Les flèches permettent de les réordonner.
- **Actions** : déplacer vers un dossier, ou supprimer (vers la corbeille par défaut, ou définitivement).
- **Quand** : dès l'arrivée du fichier (après un délai réglable, pour laisser le navigateur finir le téléchargement), ou seulement à l'ouverture de session.
- **Conflits de nom** : garder les deux (`facture (1).pdf`), remplacer l'ancien, ou laisser le nouveau en place.
- **Historique** des 30 derniers fichiers traités ; un déplacement peut être annulé, et le fichier remis à sa place n'est plus rangé automatiquement.
- **Ranger maintenant** applique tout de suite les règles « dès l'arrivée ».
- **Mises à jour** : au lancement (désactivable) ou avec le bouton « Rechercher », Tiroir demande à GitHub s'il existe une version plus récente. Si oui, un bandeau le signale ; « Installer » télécharge le paquet RPM de la release, vérifie sa somme SHA-256 et l'installe avec `dnf` après ta demande de mot de passe. Rien n'est installé sans ton accord.
- Fichiers jamais touchés : fichiers cachés, liens symboliques, fichiers vides (début de téléchargement), fichiers temporaires `.part`, `.crdownload`, `.tmp`, `.download`, `.partial`, `.!qb`, `.opdownload`.

<table>
  <tr>
    <td align="center"><img src="captures/edition-regle.png" width="400" alt="Édition d'une règle"><br><em>Édition d'une règle</em></td>
    <td align="center"><img src="captures/historique.png" width="400" alt="Historique des fichiers traités"><br><em>Historique, avec annulation</em></td>
  </tr>
</table>

## Installation

Il faut GTK 4 et libadwaita 1.5 ou plus récent, présents par défaut sur Fedora Workstation.

### Par paquet RPM (conseillé)

```bash
sudo dnf install ./tiroir-0.2-1.x86_64.rpm
```

dnf installe aussi ce qui manque. Ouvre ensuite **Tiroir** une première fois depuis le menu des applications : c'est ce premier lancement qui active la surveillance pour ton compte.

Le paquet n'est pas signé : `dnf` affiche un avertissement, et `rpm -i` le refuse sur les Fedora récentes. Passe par `dnf install`.

Pour construire le RPM toi-même depuis ce dépôt :

```bash
sudo dnf install rpm-build cargo rust gtk4-devel libadwaita-devel libsoup3-devel systemd-rpm-macros desktop-file-utils libappstream-glib
mkdir -p ~/rpmbuild/SOURCES
git archive --prefix=tiroir-0.2/ -o ~/rpmbuild/SOURCES/tiroir-0.2.tar.gz HEAD
# bibliothèques Rust figées, pour que rpmbuild n'ait pas besoin du réseau
cargo vendor --locked vendor && tar cJf ~/rpmbuild/SOURCES/tiroir-0.2-vendor.tar.xz vendor && rm -r vendor
rpmbuild -ba tiroir.spec
# Le paquet est dans ~/rpmbuild/RPMS/x86_64/
```

**Tu avais Rangeur ?** Le paquet `tiroir` remplace le paquet `rangeur`. Au premier lancement, Tiroir déplace `~/.config/rangeur` et `~/.local/state/rangeur` vers `~/.config/tiroir` et `~/.local/state/tiroir`, puis coupe et retire les services `rangeur.*`. Ouvre Tiroir juste après l'installation : entre les deux, la surveillance ne tourne pas.

### Par script, sans paquet

Installation pour ton seul compte, dans `~/.local`. Le script compile Tiroir : il faut Rust et les fichiers de développement de GTK 4 et libadwaita (`sudo dnf install cargo gtk4-devel libadwaita-devel`).

```bash
git clone https://github.com/ankister/tiroir.git
cd tiroir
bash install.sh
```

Ouvre ensuite **Tiroir** depuis le menu des applications. Si le script signale qu'il manque quelque chose, installe-le avec la commande qu'il affiche puis relance-le.

Le script coupe aussi les services de l'ancien script `rangement.sh` s'ils existent, pour éviter deux rangements en même temps. Si tu installes le RPM par la suite, Tiroir retire tout seul la copie faite par `install.sh` à son premier lancement, en gardant tes règles.

## Utilisation

1. **Dossiers surveillés** : ajoute ou retire des dossiers avec `+` et la corbeille. Au premier lancement, Tiroir surveille Téléchargements et Bureau.
2. **Règles** : `+` crée une règle, un clic sur une règle l'ouvre pour la modifier. Remplis au moins une extension ou un début de nom, choisis l'action, le moment et, pour un déplacement, le dossier de destination. L'interrupteur à gauche active ou désactive une règle sans la supprimer.
3. Place les règles précises (début de nom) **avant** les règles générales : la première qui correspond gagne. Si cette règle est « au démarrage », le fichier attend l'ouverture de session suivante, même si une règle plus bas pourrait le ranger tout de suite.
4. **Rangement automatique** (en haut) coupe ou réactive toute la surveillance.
5. **Derniers fichiers traités** : la flèche ↶ remet un fichier déplacé à sa place. Une suppression ne s'annule pas depuis Tiroir ; passe par la corbeille.

Quelques règles d'exemple sont créées au premier lancement (PDF, images, programmes, modèles STL et G-code d'impression 3D, torrents). Modifie-les ou supprime-les librement.

En ligne de commande :

```bash
tiroir --manuel      # range tout de suite (règles « dès l'arrivée »)
tiroir --demarrage   # applique toutes les règles, y compris « au démarrage »
tiroir --retirer     # coupe la surveillance pour ton compte (règles gardées)
```

Avec `install.sh`, la commande est `~/.local/bin/tiroir` (ajoute `~/.local/bin` à ton `PATH` si besoin).

## Emplacements des fichiers

| Quoi | Emplacement |
|---|---|
| Règles et réglages | `~/.config/tiroir/config.json` |
| Historique | `~/.local/state/tiroir/historique.jsonl` (500 entrées au plus) |
| Programme | `/usr/bin/tiroir` (RPM) ou `~/.local/share/tiroir/tiroir` (script) |
| Commande | `/usr/bin/tiroir` (RPM) ou `~/.local/bin/tiroir` (script) |
| Services systemd | `/usr/lib/systemd/user/tiroir.*` et `~/.config/systemd/user/tiroir.path.d/dossiers.conf` (RPM), ou `~/.config/systemd/user/tiroir.*` (script) |

Journal des rangements :

```bash
journalctl --user -u tiroir.service -u tiroir-demarrage.service
```

## Désinstallation

Installation par paquet RPM :

```bash
tiroir --retirer          # coupe la surveillance pour ton compte (règles gardées)
sudo dnf remove tiroir
```

Un paquet RPM ne peut pas nettoyer ton dossier personnel : sans `tiroir --retirer`, il reste dans `~/.config/systemd/user/` quelques fichiers systemd devenus inutiles (sans effet). Tes règles et ton historique restent dans `~/.config/tiroir` et `~/.local/state/tiroir` ; supprime ces dossiers à la main si tu n'en veux plus.

Installation par script :

```bash
bash desinstaller.sh          # garde tes règles et l'historique
bash desinstaller.sh --tout   # efface aussi les règles et l'historique
```

Dans tous les cas, les fichiers déjà rangés ne bougent pas.

## Développement

Un seul programme Rust : le moteur (`src/engine.rs`) ne dépend pas de GTK ; l'interface (`src/ui.rs`) ne fait qu'éditer la configuration et (ré)écrire les unités systemd. Les détails d'architecture, les choix faits et ce qui reste à tester sont dans [DEVELOPPEMENT.md](DEVELOPPEMENT.md).

```bash
cargo run              # ouvre l'application
cargo run -- --manuel  # range tout de suite
cargo test             # tests du moteur, dont des tests de bout en bout dans un dossier personnel temporaire
```

Les captures d'écran ont été prises avec libadwaita 1.5, en thème clair ; l'apparence peut légèrement différer selon la version de GNOME.

## Licence

Tiroir est un logiciel libre, distribué sous licence [GNU GPL version 3 ou ultérieure](LICENSE) (`GPL-3.0-or-later`).
