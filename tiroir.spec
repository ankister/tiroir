Name:           tiroir
Version:        1.1
Release:        2
Summary:        Automatically sorts files arriving in watched folders
Summary(fr):    Range automatiquement les fichiers des dossiers surveillés

License:        GPL-3.0-or-later
Source0:        %{name}-%{version}.tar.gz

BuildArch:      noarch
# Pas de .pyc : ils dépendraient de la version de Python de la machine de construction.
%global _python_bytecompile_extra 0
%global __brp_python_bytecompile %{nil}

BuildRequires:  python3-devel
BuildRequires:  systemd-rpm-macros
BuildRequires:  desktop-file-utils
BuildRequires:  libappstream-glib

Requires:       python3
Requires:       python3-gobject
Requires:       gtk4
Requires:       libadwaita >= 1.5
# gio (corbeille), xdg-user-dir (dossiers localisés), systemctl --user
Requires:       /usr/bin/gio
Requires:       xdg-user-dirs
Requires:       systemd
Requires:       hicolor-icon-theme

# L'application s'appelait Rangeur : Tiroir remplace le paquet rangeur
Provides:       rangeur = %{version}-%{release}
Obsoletes:      rangeur < %{version}-%{release}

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

%build
# Rien à compiler.

%install
install -Dpm 0755 tiroir_engine.py %{buildroot}%{_datadir}/%{name}/tiroir_engine.py
install -Dpm 0755 app.py            %{buildroot}%{_datadir}/%{name}/app.py

install -Dpm 0755 data/tiroir.sh %{buildroot}%{_bindir}/tiroir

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
%{python3} -I -c "import ast, sys; [ast.parse(open(f, encoding='utf-8').read()) for f in sys.argv[1:]]" \
    tiroir_engine.py app.py

%post
%systemd_user_post tiroir.path tiroir-demarrage.service

%preun
%systemd_user_preun tiroir.path tiroir-demarrage.service

%files
%license LICENSE
%doc LISEZMOI.md DEVELOPPEMENT.md
%{_bindir}/tiroir
%{_datadir}/%{name}/
%{_userunitdir}/tiroir.path
%{_userunitdir}/tiroir.service
%{_userunitdir}/tiroir-demarrage.service
%{_datadir}/applications/fr.antoine.Tiroir.desktop
%{_datadir}/icons/hicolor/scalable/apps/fr.antoine.Tiroir.svg
%{_metainfodir}/fr.antoine.Tiroir.metainfo.xml

%changelog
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
