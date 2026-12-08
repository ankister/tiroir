#!/usr/bin/env bash
# Installation de Tiroir pour l'utilisateur courant (pas besoin de sudo)
set -euo pipefail

SRC="$(cd "$(dirname "$0")" && pwd)"
DEST="$HOME/.local/share/tiroir"
APPS="$HOME/.local/share/applications"
ICONS="$HOME/.local/share/icons/hicolor/scalable/apps"
BIN="$HOME/.local/bin"
UNITS="$HOME/.config/systemd/user"

echo "Vérification des dépendances..."
if ! python3 - <<'PY' 2>/dev/null
import gi
gi.require_version("Gtk", "4.0")
gi.require_version("Adw", "1")
from gi.repository import Adw
assert (Adw.get_major_version(), Adw.get_minor_version()) >= (1, 5)
PY
then
    echo
    echo "Il manque GTK 4 ou libadwaita (version 1.5 ou plus)."
    echo "Installe-les avec :  sudo dnf install python3-gobject gtk4 libadwaita"
    echo "puis relance ce script."
    exit 1
fi

echo "Copie des fichiers..."
mkdir -p "$DEST" "$APPS" "$ICONS" "$BIN"
install -m 755 "$SRC/tiroir_engine.py" "$DEST/tiroir_engine.py"
install -m 755 "$SRC/app.py" "$DEST/app.py"
install -m 644 "$SRC/fr.antoine.Tiroir.svg" "$ICONS/fr.antoine.Tiroir.svg"

cat > "$BIN/tiroir" <<EOF
#!/usr/bin/env bash
exec /usr/bin/python3 "$DEST/app.py" "\$@"
EOF
chmod 755 "$BIN/tiroir"

cat > "$APPS/fr.antoine.Tiroir.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Tiroir
Comment=Range automatiquement tes téléchargements selon tes règles
Exec=/usr/bin/python3 "$DEST/app.py"
Icon=fr.antoine.Tiroir
Terminal=false
Categories=Utility;GTK;FileTools;
Keywords=ranger;trier;téléchargements;fichiers;dossiers;
StartupNotify=true
EOF

# Ancien script de rangement (rangement.sh) : on coupe ses services pour éviter les doublons
if [ -e "$UNITS/rangement.path" ] || [ -e "$UNITS/rangement-demarrage.service" ]; then
    echo "Désactivation de l'ancien script de rangement..."
    systemctl --user disable --now rangement.path rangement-demarrage.service rangement.service \
        >/dev/null 2>&1 || true
fi

echo "Activation du rangement automatique..."
python3 "$DEST/tiroir_engine.py" --appliquer

update-desktop-database "$APPS" >/dev/null 2>&1 || true
gtk-update-icon-cache -f -t "$HOME/.local/share/icons/hicolor" >/dev/null 2>&1 || true

echo
echo "Tiroir est installé. Ouvre-le depuis le menu des applications."
