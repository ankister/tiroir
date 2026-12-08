#!/usr/bin/env bash
# Désinstallation de Tiroir. Ajoute --tout pour effacer aussi tes règles et l'historique.
set -u

systemctl --user disable --now tiroir.path tiroir-demarrage.service >/dev/null 2>&1
rm -f "$HOME/.config/systemd/user/tiroir.path" \
      "$HOME/.config/systemd/user/tiroir.service" \
      "$HOME/.config/systemd/user/tiroir-demarrage.service"
systemctl --user daemon-reload >/dev/null 2>&1

rm -rf "$HOME/.local/share/tiroir"
rm -f "$HOME/.local/bin/tiroir" \
      "$HOME/.local/share/applications/fr.antoine.Tiroir.desktop" \
      "$HOME/.local/share/icons/hicolor/scalable/apps/fr.antoine.Tiroir.svg"

if [ "${1:-}" = "--tout" ]; then
    rm -rf "$HOME/.config/tiroir" "$HOME/.local/state/tiroir"
    echo "Tiroir, ses règles et son historique ont été supprimés."
else
    echo "Tiroir est désinstallé. Tes règles sont conservées dans ~/.config/tiroir."
fi
echo "Les fichiers déjà rangés n'ont pas bougé."
