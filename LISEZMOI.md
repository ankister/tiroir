# Tiroir

Petite application GNOME qui range automatiquement les fichiers qui arrivent dans les dossiers de ton choix (Téléchargements, Bureau…), selon tes propres règles.

## Installation par paquet RPM (Fedora, conseillé)

```bash
sudo dnf install ./tiroir-0.2-1.x86_64.rpm
```

dnf installe aussi ce qui manque (GTK 4, libadwaita). Ouvre ensuite **Tiroir** une première fois depuis le menu des applications : c'est ce premier lancement qui active la surveillance pour ton compte.

**Tu avais Rangeur (l'ancien nom de Tiroir) ?** Le paquet `tiroir` remplace automatiquement le paquet `rangeur`. Au premier lancement, Tiroir reprend tes règles et ton historique (`~/.config/rangeur` et `~/.local/state/rangeur` sont déplacés vers `~/.config/tiroir` et `~/.local/state/tiroir`), puis coupe et retire les services `rangeur.*` et l'éventuelle copie de Rangeur dans `~/.local`. Ouvre Tiroir juste après l'installation : entre les deux, la surveillance ne tourne pas.

Si tu avais installé Tiroir avec `install.sh`, ce premier lancement retire l'ancienne copie de `~/.local` (programme, lanceur, entrée de menu, icône, services systemd). Tes règles et ton historique sont gardés. Les services de l'ancien script `rangement.sh` sont aussi coupés.

Pour désinstaller proprement :

```bash
tiroir --retirer          # coupe la surveillance pour ton compte (règles gardées)
sudo dnf remove tiroir
```

## Installation sans paquet (script)

Le script compile Tiroir : il faut Rust et les fichiers de développement de GTK 4 et libadwaita (`sudo dnf install cargo gtk4-devel libadwaita-devel`).

1. Décompresse le dossier `tiroir` où tu veux, par exemple dans `~/Téléchargements`.
2. Ouvre un Terminal dans ce dossier (clic droit dans le dossier › « Ouvrir dans un terminal »).
3. Lance :

   ```bash
   bash install.sh
   ```

4. Ouvre **Tiroir** depuis le menu des applications.

Si le script signale qu'il manque quelque chose, installe-le avec la commande qu'il affiche, puis relance `bash install.sh`.

L'installation désactive l'ancien script `rangement.sh` (ses services systemd) pour éviter que deux rangements tournent en même temps. Ses fichiers restent en place : tu peux les supprimer à la main.

## Fonctionnement

- **Dossiers surveillés** : Tiroir regarde les fichiers posés directement dans ces dossiers, pas dans leurs sous-dossiers.
- **Règles** : lues de haut en bas, la première qui correspond s'applique. Une règle choisit les fichiers par extension, par début de nom, ou les deux, et peut se limiter à un seul dossier surveillé.
- **Action** : déplacer vers un dossier, ou supprimer (vers la corbeille par défaut).
- **Quand** : dès l'arrivée du fichier, ou seulement au démarrage (à l'ouverture de session). Un fichier dont la règle est « au démarrage » reste en place jusque-là.
- **Historique** : les 30 derniers fichiers traités ; un déplacement peut être annulé. Le fichier remis à sa place n'est plus rangé automatiquement.
- **Ranger maintenant** applique tout de suite les règles « dès l'arrivée ».
- **Mises à jour** : Tiroir regarde sur GitHub s'il existe une version plus récente (au lancement, ou avec « Rechercher »). Avec ton accord, il télécharge le paquet, vérifie qu'il n'est pas abîmé et l'installe (ton mot de passe est demandé). Tu peux couper la recherche automatique.

Le rangement passe par systemd : il continue même quand l'application est fermée.

## Où sont les choses

| Quoi | Emplacement |
|---|---|
| Règles et réglages | `~/.config/tiroir/config.json` |
| Historique | `~/.local/state/tiroir/historique.jsonl` |
| Programme | `/usr/bin/tiroir` (RPM) ou `~/.local/share/tiroir/tiroir` (script) |
| Services systemd | `/usr/lib/systemd/user/tiroir.*` + `~/.config/systemd/user/tiroir.path.d/dossiers.conf` (RPM), ou `~/.config/systemd/user/tiroir.*` (script) |

Journal des rangements : `journalctl --user -u tiroir.service -u tiroir-demarrage.service`

## Désinstallation (installation par script)

```bash
bash desinstaller.sh          # garde tes règles
bash desinstaller.sh --tout   # efface aussi les règles et l'historique
```
