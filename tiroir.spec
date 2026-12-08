Name:           tiroir
# Numérotation repartie à 0.2 (après 1.1 et 2.0) : l'Epoch fait passer 1:0.2
# devant les versions déjà installées. Ne jamais le baisser ni le retirer.
Epoch:          1
Version:        0.2
Release:        1
Summary:        Automatically sorts files arriving in watched folders
Summary(fr):    Range automatiquement les fichiers des dossiers surveillés

# Tiroir : GPL-3.0-or-later. Le reste : bibliothèques Rust (gtk-rs, serde,
# chrono…) incluses dans le programme.
URL:            https://github.com/ankister/tiroir
License:        GPL-3.0-or-later AND MIT AND (MIT OR Apache-2.0) AND Unicode-3.0 AND (Unlicense OR MIT) AND Zlib
Source0:        %{name}-%{version}.tar.gz
# Bibliothèques Rust (crates) figées, pour construire sans accès réseau :
#   cargo vendor --locked vendor && tar cJf tiroir-%%{version}-vendor.tar.xz vendor
Source1:        %{name}-%{version}-vendor.tar.xz

BuildRequires:  cargo >= 1.83
BuildRequires:  rust >= 1.83
BuildRequires:  gcc
BuildRequires:  pkgconfig(gtk4) >= 4.10
BuildRequires:  pkgconfig(libadwaita-1) >= 1.5
BuildRequires:  pkgconfig(libsoup-3.0)
BuildRequires:  systemd-rpm-macros
BuildRequires:  desktop-file-utils
BuildRequires:  libappstream-glib

# libgtk-4 et libadwaita-1 sont ajoutées automatiquement (bibliothèques liées)
Requires:       libadwaita%{?_isa} >= 1.5
# gio (corbeille), xdg-user-dir (dossiers localisés), systemctl --user
Requires:       /usr/bin/gio
Requires:       xdg-user-dirs
Requires:       systemd
Requires:       hicolor-icon-theme
# Mise à jour depuis GitHub : HTTPS (glib-networking), installation par pkexec + dnf
Requires:       glib-networking
Recommends:     /usr/bin/pkexec

# L'application s'appelait Rangeur : Tiroir remplace le paquet rangeur
Provides:       rangeur = %{epoch}:%{version}-%{release}
Obsoletes:      rangeur < 1.1-1

%description
Tiroir is a small GNOME application that automatically sorts the files
arriving in folders of your choice (Downloads, Desktop...) following your own
rules: move to a folder or delete, as soon as a file arrives or at login.
Sorting runs through systemd user units and keeps working while the
application is closed.

%description -l fr
Tiroir est une petite application GNOME qui range automatiquement les fichiers
qui arrivent dans les dossiers de ton choix (Téléchargements, Bureau…) selon tes
propres règles : déplacement vers un dossier ou suppression, dès l'arrivée du
fichier ou à l'ouverture de session. Le rangement passe par des unités systemd
utilisateur et continue quand l'application est fermée.

%prep
%autosetup
tar xf %{SOURCE1}
mkdir -p .cargo
cat > .cargo/config.toml <<'FIN'
[source.crates-io]
replace-with = "vendored-sources"

[source.vendored-sources]
directory = "vendor"
FIN

%build
# Options Rust de la distribution ; infos de débogage gardées pour le paquet -debuginfo
export RUSTFLAGS="%{?build_rustflags}"
export CARGO_PROFILE_RELEASE_DEBUG=2 CARGO_PROFILE_RELEASE_STRIP=false
cargo build --release --frozen --offline

%install
install -Dpm 0755 target/release/tiroir %{buildroot}%{_bindir}/tiroir

install -Dpm 0644 data/systemd/tiroir.path              %{buildroot}%{_userunitdir}/tiroir.path
install -Dpm 0644 data/systemd/tiroir.service           %{buildroot}%{_userunitdir}/tiroir.service
install -Dpm 0644 data/systemd/tiroir-demarrage.service %{buildroot}%{_userunitdir}/tiroir-demarrage.service

install -Dpm 0644 fr.antoine.Tiroir.svg \
    %{buildroot}%{_datadir}/icons/hicolor/scalable/apps/fr.antoine.Tiroir.svg
desktop-file-install --dir=%{buildroot}%{_datadir}/applications \
    data/fr.antoine.Tiroir.desktop
install -Dpm 0644 data/fr.antoine.Tiroir.metainfo.xml \
    %{buildroot}%{_metainfodir}/fr.antoine.Tiroir.metainfo.xml

%check
desktop-file-validate %{buildroot}%{_datadir}/applications/fr.antoine.Tiroir.desktop
appstream-util validate-relax --nonet %{buildroot}%{_metainfodir}/fr.antoine.Tiroir.metainfo.xml
export RUSTFLAGS="%{?build_rustflags}"
export CARGO_PROFILE_RELEASE_DEBUG=2 CARGO_PROFILE_RELEASE_STRIP=false
cargo test --release --frozen --offline

%post
%systemd_user_post tiroir.path tiroir-demarrage.service

%preun
%systemd_user_preun tiroir.path tiroir-demarrage.service

%files
%license LICENSE
%doc LISEZMOI.md DEVELOPPEMENT.md
%{_bindir}/tiroir
%{_userunitdir}/tiroir.path
%{_userunitdir}/tiroir.service
%{_userunitdir}/tiroir-demarrage.service
%{_datadir}/applications/fr.antoine.Tiroir.desktop
%{_datadir}/icons/hicolor/scalable/apps/fr.antoine.Tiroir.svg
%{_metainfodir}/fr.antoine.Tiroir.metainfo.xml

%changelog
* Tue Dec 08 2026 Antoine - 1:0.2-1
- Nouvelle numérotation : la version Rust devient 0.2 (Epoch 1 pour passer
  devant 1.1 et 2.0 déjà installées).
- Mise à jour depuis GitHub : Tiroir cherche une nouvelle release au
  lancement (désactivable) ou à la demande, télécharge le RPM, vérifie sa
  somme SHA-256 et l'installe avec dnf après accord (pkexec).

* Tue Dec 08 2026 Antoine - 2.0-1
- Tiroir réécrit en Rust (gtk4-rs, libadwaita-rs) : un seul programme,
  /usr/bin/tiroir, pour l'interface et le rangement. Python n'est plus requis.
- Mêmes fonctions, mêmes fichiers de règles et d'historique : rien à refaire
  en passant de la version 1.1.
- Interface : le choix « Garder les deux (numéroter) » n'est plus coupé, et
  la fenêtre d'une règle montre le dossier de destination en entier.
- Une rafale de fichiers n'arrête plus la surveillance (StartLimitIntervalSec=0
  sur tiroir.service, reset-failed à l'activation).
- Les erreurs de systemctl --user sont signalées (--appliquer, application,
  install.sh) au lieu d'être ignorées.

* Tue Dec 08 2026 Antoine - 1.1-2
- Licence : GPL-3.0-or-later (fichier LICENSE installé).

* Tue Dec 08 2026 Antoine - 1.1-1
- Rangeur devient Tiroir : nouveau nom, identifiant fr.antoine.Tiroir,
  commande tiroir, unités tiroir.*, dossiers ~/.config/tiroir et
  ~/.local/state/tiroir.
- Reprise automatique de Rangeur : règles, historique, services systemd,
  ancienne copie dans ~/.local. Remplace le paquet rangeur.

* Tue Dec 08 2026 Antoine - 1.0-1
- (paquet rangeur)
- Premier paquet RPM : installation système, unités systemd utilisateur
  fournies par le paquet, reprise des anciennes installations.
