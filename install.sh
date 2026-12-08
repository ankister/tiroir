#!/usr/bin/env bash
# Installation de Tiroir pour l'utilisateur courant (pas besoin de sudo).
# Compile le programme avec cargo, puis l'installe dans ~/.local.
set -euo pipefail

SRC="$(cd "$(dirname "$0")" && pwd)"
DEST="$HOME/.local/share/tiroir"
APPS="$HOME/.local/share/applications"
ICONS="$HOME/.local/share/icons/hicolor/scalable/apps"
BIN="$HOME/.local/bin"
UNITS="$HOME/.config/systemd/user"

echo "Vérification des dépendances..."
if ! command -v cargo >/dev/null 2>&1 \
    || ! pkg-config --exists gtk4 'libadwaita-1 >= 1.5' 2>/dev/null; then
    echo
    echo "Il manque Rust (cargo) ou les fichiers de développement de GTK 4 / libadwaita 1.5."
    echo "Installe-les avec :  sudo dnf install cargo gtk4-devel libadwaita-devel"
    echo "puis relance ce script."
    exit 1
fi

echo "Compilation (la première fois, cela prend une ou deux minutes)..."
cargo build --release --locked --manifest-path "$SRC/Cargo.toml" --target-dir "$SRC/target"

echo "Copie des fichiers..."
mkdir -p "$DEST" "$APPS" "$ICONS" "$BIN"
# Ancienne version Python : ses fichiers ne servent plus
rm -f "$DEST/app.py" "$DEST/tiroir_engine.py"
install -m 755 "$SRC/target/release/tiroir" "$DEST/tiroir"
install -m 644 "$SRC/fr.antoine.Tiroir.svg" "$ICONS/fr.antoine.Tiroir.svg"

cat > "$BIN/tiroir" <<LANCEUR
#!/usr/bin/env bash
exec "$DEST/tiroir" "\$@"
LANCEUR
chmod 755 "$BIN/tiroir"

cat > "$APPS/fr.antoine.Tiroir.desktop" <<ENTREE
[Desktop Entry]
Type=Application
Name=Tiroir
Comment=Range automatiquement tes téléchargements selon tes règles
Exec="$DEST/tiroir"
Icon=fr.antoine.Tiroir
Terminal=false
Categories=Utility;GTK;FileTools;
Keywords=ranger;trier;téléchargements;fichiers;dossiers;
StartupNotify=true
ENTREE

# Ancien script de rangement (rangement.sh) : on coupe ses services pour éviter les doublons
if [ -e "$UNITS/rangement.path" ] || [ -e "$UNITS/rangement-demarrage.service" ]; then
    echo "Désactivation de l'ancien script de rangement..."
    systemctl --user disable --now rangement.path rangement-demarrage.service rangement.service \
        >/dev/null || echo "Attention : l'ancien script n'a pas pu être désactivé (voir le message ci-dessus)."
fi

echo "Activation du rangement automatique..."
if ! "$DEST/tiroir" --appliquer; then
    echo
    echo "Tiroir est copié, mais la surveillance n'a pas pu être activée (message ci-dessus)."
    echo "Vérifie que tu lances ce script depuis ta session graphique, puis relance-le."
    exit 1
fi

update-desktop-database "$APPS" >/dev/null 2>&1 || true
gtk-update-icon-cache -f -t "$HOME/.local/share/icons/hicolor" >/dev/null 2>&1 || true

echo
echo "Tiroir est installé. Ouvre-le depuis le menu des applications."
