#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Antoine
"""Tiroir - moteur de rangement automatique des fichiers.

Usage :
    tiroir_engine.py --direct      rangement déclenché par la surveillance (avec délai)
    tiroir_engine.py --demarrage   rangement à l'ouverture de session (toutes les règles)
    tiroir_engine.py --manuel      rangement immédiat lancé depuis l'application
    tiroir_engine.py --appliquer   (ré)écrit les unités systemd selon la configuration
    tiroir_engine.py --retirer     coupe la surveillance et retire les unités de l'utilisateur
                                    (à lancer avant de désinstaller le paquet RPM)
"""

import fcntl
import json
import os
import shutil
import subprocess
import sys
import time
from datetime import datetime
from pathlib import Path

APP_ID = "fr.antoine.Tiroir"

HOME = Path.home()
CONFIG_DIR = Path(os.environ.get("XDG_CONFIG_HOME", HOME / ".config")) / "tiroir"
STATE_DIR = Path(os.environ.get("XDG_STATE_HOME", HOME / ".local" / "state")) / "tiroir"
CONFIG_FILE = CONFIG_DIR / "config.json"
HISTORY_FILE = STATE_DIR / "historique.jsonl"
IGNORE_FILE = STATE_DIR / "ignores.json"
LOCK_FILE = STATE_DIR / "verrou"
UNIT_DIR = Path(os.environ.get("XDG_CONFIG_HOME", HOME / ".config")) / "systemd" / "user"
ENGINE_PATH = Path(__file__).resolve()

# Installation système (paquet RPM) : les unités sont fournies par le paquet dans
# /usr/lib/systemd/user ; on n'écrit chez l'utilisateur que la liste des dossiers
# surveillés, dans un complément (drop-in) de tiroir.path.
SYSTEM_UNIT_DIR = Path("/usr/lib/systemd/user")
DROPIN_DIR = UNIT_DIR / "tiroir.path.d"
DROPIN_FILE = DROPIN_DIR / "dossiers.conf"
UNIT_NAMES = ("tiroir.path", "tiroir.service", "tiroir-demarrage.service")

# Anciennes installations à reprendre
LEGACY_SCRIPT_UNITS = ("rangement.path", "rangement-demarrage.service", "rangement.service")
LOCAL_SHARE = Path(os.environ.get("XDG_DATA_HOME", HOME / ".local" / "share"))
LEGACY_APP_DIR = LOCAL_SHARE / "tiroir"            # copie faite par install.sh

# L'application s'appelait « Rangeur » : données, unités et installations à reprendre
OLD_NAME = "rangeur"
OLD_APP_ID = "fr.antoine.Rangeur"
OLD_CONFIG_DIR = CONFIG_DIR.parent / OLD_NAME
OLD_STATE_DIR = STATE_DIR.parent / OLD_NAME
OLD_UNIT_NAMES = ("rangeur.path", "rangeur.service", "rangeur-demarrage.service")

HISTORY_MAX = 500

# Fichiers temporaires de navigateurs ou de copies en cours : jamais touchés
IGNORED_SUFFIXES = (".part", ".crdownload", ".tmp", ".download", ".partial", ".!qb", ".opdownload")

ACTION_MOVE = "deplacer"
ACTION_DELETE = "supprimer"
WHEN_NOW = "immediat"
WHEN_STARTUP = "demarrage"
CONFLICT_NUMBER = "numeroter"
CONFLICT_OVERWRITE = "ecraser"
CONFLICT_SKIP = "ignorer"


# ---------------------------------------------------------------------------
# Dossiers de l'utilisateur
# ---------------------------------------------------------------------------

def user_dir(kind: str, fallback: str) -> str:
    """Chemin d'un dossier XDG (DOWNLOAD, DESKTOP, DOCUMENTS), localisé."""
    try:
        out = subprocess.run(["xdg-user-dir", kind], capture_output=True, text=True, timeout=5)
        path = out.stdout.strip()
        if out.returncode == 0 and path and path != str(HOME):
            return path
    except (OSError, subprocess.SubprocessError):
        pass
    return str(HOME / fallback)


def expand(path: str) -> Path:
    return Path(os.path.expanduser(path))


# ---------------------------------------------------------------------------
# Configuration
# ---------------------------------------------------------------------------

def new_rule(**kwargs) -> dict:
    rule = {
        "nom": "Nouvelle règle",
        "active": True,
        "extensions": [],
        "prefixe": "",
        "source": "",          # "" = tous les dossiers surveillés
        "action": ACTION_MOVE,
        "quand": WHEN_NOW,
        "destination": "",
    }
    rule.update(kwargs)
    return rule


def default_config() -> dict:
    dl = user_dir("DOWNLOAD", "Téléchargements")
    desktop = user_dir("DESKTOP", "Bureau")
    docs = user_dir("DOCUMENTS", "Documents")
    p3d = f"{docs}/Impression3D"
    gcode = f"{p3d}/Fichiers_gCode"
    return {
        "version": 1,
        "actif": True,
        "delai": 3,
        "conflit": CONFLICT_NUMBER,
        "corbeille": True,
        "dossiers": [dl, desktop],
        "regles": [
            new_rule(nom="Torrents", extensions=["torrent"], source=dl,
                     action=ACTION_DELETE, quand=WHEN_STARTUP),
            new_rule(nom="G-code Ender 3 V2", extensions=["gcode"], prefixe="CE3E3V2",
                     destination=f"{gcode}/Ender_3V2"),
            new_rule(nom="G-code Ender 3 Max Neo", extensions=["gcode"], prefixe="CE3MAX",
                     destination=f"{gcode}/Ender_3_MaxNeo"),
            new_rule(nom="G-code (autres)", extensions=["gcode"], destination=gcode),
            new_rule(nom="Modèles STL", extensions=["stl"], source=dl,
                     destination=f"{p3d}/FichiersSTL"),
            new_rule(nom="PDF", extensions=["pdf"], source=dl, destination=f"{dl}/PDF"),
            new_rule(nom="Images", extensions=["jpg", "png", "webp"], source=dl,
                     destination=f"{dl}/Images"),
            new_rule(nom="Programmes", extensions=["exe", "msi", "iso", "rpm", "appimage"],
                     source=dl, destination=f"{dl}/Programmes"),
        ],
    }


def migrate_old_data() -> bool:
    """Reprend les règles et l'historique de Rangeur (ancien nom) s'ils existent
    et que Tiroir n'a pas encore les siens. Les dossiers sont déplacés, pas copiés."""
    moved = False
    if not CONFIG_DIR.exists() and (OLD_CONFIG_DIR / "config.json").is_file():
        CONFIG_DIR.parent.mkdir(parents=True, exist_ok=True)
        shutil.move(str(OLD_CONFIG_DIR), str(CONFIG_DIR))
        moved = True
    if not STATE_DIR.exists() and OLD_STATE_DIR.is_dir():
        STATE_DIR.parent.mkdir(parents=True, exist_ok=True)
        shutil.move(str(OLD_STATE_DIR), str(STATE_DIR))
        moved = True
    return moved


def load_config() -> dict:
    migrate_old_data()
    if not CONFIG_FILE.exists():
        cfg = default_config()
        save_config(cfg)
        return cfg
    with open(CONFIG_FILE, encoding="utf-8") as f:
        cfg = json.load(f)
    base = {
        "version": 1, "actif": True, "delai": 3, "conflit": CONFLICT_NUMBER,
        "corbeille": True, "dossiers": [], "regles": [],
    }
    base.update(cfg)
    base["regles"] = [new_rule(**r) for r in base["regles"]]
    return base


def save_config(cfg: dict) -> None:
    CONFIG_DIR.mkdir(parents=True, exist_ok=True)
    tmp = CONFIG_FILE.with_suffix(".tmp")
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump(cfg, f, ensure_ascii=False, indent=2)
    os.replace(tmp, CONFIG_FILE)


def normalize_extensions(text: str) -> list:
    """'PDF, .jpg  png' -> ['pdf', 'jpg', 'png']"""
    parts = text.replace(";", ",").replace(" ", ",").split(",")
    return [p.strip().lstrip(".").lower() for p in parts if p.strip().lstrip(".")]


# ---------------------------------------------------------------------------
# Historique et fichiers à ignorer (après une annulation)
# ---------------------------------------------------------------------------

def add_history(entry: dict) -> None:
    STATE_DIR.mkdir(parents=True, exist_ok=True)
    entry = {"date": datetime.now().isoformat(timespec="seconds"), **entry}
    with open(HISTORY_FILE, "a", encoding="utf-8") as f:
        f.write(json.dumps(entry, ensure_ascii=False) + "\n")


def trim_history() -> None:
    if not HISTORY_FILE.exists():
        return
    lines = HISTORY_FILE.read_text(encoding="utf-8").splitlines()
    if len(lines) > HISTORY_MAX:
        HISTORY_FILE.write_text("\n".join(lines[-HISTORY_MAX:]) + "\n", encoding="utf-8")


def read_history(limit: int = 50) -> list:
    if not HISTORY_FILE.exists():
        return []
    entries = []
    for line in HISTORY_FILE.read_text(encoding="utf-8").splitlines():
        try:
            entries.append(json.loads(line))
        except json.JSONDecodeError:
            continue
    return list(reversed(entries))[:limit]


def _write_history(entries_oldest_first: list) -> None:
    STATE_DIR.mkdir(parents=True, exist_ok=True)
    with open(HISTORY_FILE, "w", encoding="utf-8") as f:
        for e in entries_oldest_first:
            f.write(json.dumps(e, ensure_ascii=False) + "\n")


def load_ignored() -> set:
    try:
        return set(json.loads(IGNORE_FILE.read_text(encoding="utf-8")))
    except (OSError, json.JSONDecodeError):
        return set()


def save_ignored(paths: set) -> None:
    STATE_DIR.mkdir(parents=True, exist_ok=True)
    IGNORE_FILE.write_text(json.dumps(sorted(paths), ensure_ascii=False), encoding="utf-8")


def undo_move(entry: dict) -> str:
    """Remet un fichier déplacé à sa place. Renvoie un message pour l'utilisateur."""
    src = Path(entry["source"])
    dst = Path(entry["destination"])
    if not dst.exists():
        return f"« {dst.name} » n'est plus dans {dst.parent}."
    if src.exists():
        return f"Un fichier « {src.name} » existe déjà à l'emplacement d'origine."
    with lock():
        src.parent.mkdir(parents=True, exist_ok=True)
        ignored = load_ignored()
        ignored.add(str(src))          # sinon la surveillance le rangerait aussitôt
        save_ignored(ignored)
        shutil.move(str(dst), str(src))
        entries = list(reversed(read_history(HISTORY_MAX)))
        for e in entries:
            if (e.get("date") == entry.get("date") and e.get("source") == entry.get("source")
                    and e.get("destination") == entry.get("destination")):
                e["annule"] = True
        _write_history(entries)
    return f"« {src.name} » est revenu dans {src.parent}. Il ne sera plus rangé automatiquement."


# ---------------------------------------------------------------------------
# Rangement
# ---------------------------------------------------------------------------

class lock:
    """Verrou fichier : un seul rangement à la fois."""

    def __enter__(self):
        STATE_DIR.mkdir(parents=True, exist_ok=True)
        self.f = open(LOCK_FILE, "w")
        fcntl.flock(self.f, fcntl.LOCK_EX)
        return self

    def __exit__(self, *exc):
        fcntl.flock(self.f, fcntl.LOCK_UN)
        self.f.close()


def rule_matches(rule: dict, file: Path, folder: Path) -> bool:
    if not rule.get("active", True):
        return False
    exts = [e.lower() for e in rule.get("extensions", [])]
    prefix = rule.get("prefixe", "").strip().lower()
    if not exts and not prefix:
        return False                      # une règle sans critère ne fait rien
    source = rule.get("source", "").strip()
    if source and expand(source).resolve() != folder.resolve():
        return False
    name = file.name.lower()
    if exts and not any(name.endswith("." + e) for e in exts):
        return False
    if prefix and not name.startswith(prefix):
        return False
    return True


def free_name(target: Path) -> Path:
    """facture.pdf -> facture (1).pdf, facture (2).pdf..."""
    stem, suffix = target.stem, target.suffix
    n = 1
    while True:
        candidate = target.with_name(f"{stem} ({n}){suffix}")
        if not candidate.exists():
            return candidate
        n += 1


def delete_file(file: Path, use_trash: bool) -> bool:
    if use_trash:
        r = subprocess.run(["gio", "trash", str(file)], capture_output=True, text=True)
        if r.returncode == 0:
            return True
        print(f"Corbeille indisponible pour {file} ({r.stderr.strip()}), suppression définitive.")
    file.unlink()
    return True


def process(mode: str) -> int:
    cfg = load_config()
    if mode == "--direct":
        if not cfg.get("actif", True):
            return 0
        time.sleep(max(0, int(cfg.get("delai", 3))))

    include_startup = mode == "--demarrage"
    count = 0

    with lock():
        ignored = load_ignored()
        still_ignored = set()

        for folder_str in cfg.get("dossiers", []):
            folder = expand(folder_str)
            if not folder.is_dir():
                continue
            for file in sorted(folder.iterdir()):
                try:
                    if not file.is_file() or file.is_symlink():
                        continue
                    if file.name.startswith(".") or file.name.lower().endswith(IGNORED_SUFFIXES):
                        continue
                    if str(file) in ignored:
                        still_ignored.add(str(file))
                        continue
                    if file.stat().st_size == 0:
                        continue          # fichier vide créé au début d'un téléchargement

                    rule = next((r for r in cfg["regles"] if rule_matches(r, file, folder)), None)
                    if rule is None:
                        continue
                    if rule.get("quand") == WHEN_STARTUP and not include_startup:
                        continue          # attend le prochain démarrage

                    if rule.get("action") == ACTION_DELETE:
                        delete_file(file, cfg.get("corbeille", True))
                        add_history({"regle": rule["nom"], "action": ACTION_DELETE,
                                     "source": str(file),
                                     "corbeille": bool(cfg.get("corbeille", True))})
                        print(f"Supprimé : {file}")
                        count += 1
                        continue

                    dest_dir = expand(rule.get("destination", ""))
                    if not rule.get("destination"):
                        continue
                    if dest_dir.resolve() == folder.resolve():
                        continue
                    dest_dir.mkdir(parents=True, exist_ok=True)
                    target = dest_dir / file.name
                    if target.exists():
                        policy = cfg.get("conflit", CONFLICT_NUMBER)
                        if policy == CONFLICT_SKIP:
                            continue
                        if policy == CONFLICT_NUMBER:
                            target = free_name(target)
                        elif policy == CONFLICT_OVERWRITE and target.is_dir():
                            continue
                    shutil.move(str(file), str(target))
                    add_history({"regle": rule["nom"], "action": ACTION_MOVE,
                                 "source": str(file), "destination": str(target)})
                    print(f"Déplacé : {file} -> {target}")
                    count += 1
                except OSError as e:
                    print(f"Erreur sur {file} : {e}", file=sys.stderr)

        if still_ignored != ignored:
            save_ignored(still_ignored)
        trim_history()
    return count


# ---------------------------------------------------------------------------
# Unités systemd
# ---------------------------------------------------------------------------

def _systemd_escape(value: str) -> str:
    return value.replace("%", "%%")


def system_units_installed() -> bool:
    """Vrai quand Tiroir est installé par le paquet RPM (unités dans /usr/lib)."""
    return (SYSTEM_UNIT_DIR / "tiroir.service").exists()


def _watch_lines(cfg: dict) -> str:
    return "".join(f"PathChanged={_systemd_escape(str(expand(d)))}\n"
                   for d in cfg.get("dossiers", []))


def write_units(cfg: dict) -> None:
    UNIT_DIR.mkdir(parents=True, exist_ok=True)
    if system_units_installed():
        DROPIN_DIR.mkdir(parents=True, exist_ok=True)
        DROPIN_FILE.write_text(
            "# Écrit par Tiroir : dossiers surveillés\n"
            "[Path]\n"
            f"{_watch_lines(cfg)}",
            encoding="utf-8")
        return

    engine = _systemd_escape(str(ENGINE_PATH))

    (UNIT_DIR / "tiroir.service").write_text(
        "[Unit]\n"
        "Description=Tiroir - rangement des nouveaux fichiers\n\n"
        "[Service]\n"
        "Type=oneshot\n"
        f"ExecStart=/usr/bin/python3 \"{engine}\" --direct\n",
        encoding="utf-8")

    (UNIT_DIR / "tiroir-demarrage.service").write_text(
        "[Unit]\n"
        "Description=Tiroir - rangement et règles de démarrage\n\n"
        "[Service]\n"
        "Type=oneshot\n"
        f"ExecStart=/usr/bin/python3 \"{engine}\" --demarrage\n\n"
        "[Install]\n"
        "WantedBy=default.target\n",
        encoding="utf-8")

    (UNIT_DIR / "tiroir.path").write_text(
        "[Unit]\n"
        "Description=Tiroir - surveillance des dossiers\n\n"
        "[Path]\n"
        f"{_watch_lines(cfg)}"
        "Unit=tiroir.service\n\n"
        "[Install]\n"
        "WantedBy=default.target\n",
        encoding="utf-8")


def _systemctl(*args: str) -> None:
    subprocess.run(["systemctl", "--user", *args], capture_output=True, text=True)


def apply_units(cfg: dict | None = None) -> None:
    """Écrit les unités et active ou coupe la surveillance selon la configuration."""
    cfg = cfg or load_config()
    write_units(cfg)
    _systemctl("daemon-reload")
    if cfg.get("actif", True) and cfg.get("dossiers"):
        _systemctl("enable", "tiroir-demarrage.service")
        _systemctl("enable", "tiroir.path")
        _systemctl("restart", "tiroir.path")    # prend en compte les nouveaux dossiers
    else:
        _systemctl("disable", "--now", "tiroir.path")
        _systemctl("disable", "tiroir-demarrage.service")


def is_watching() -> bool:
    r = subprocess.run(["systemctl", "--user", "is-active", "tiroir.path"],
                       capture_output=True, text=True)
    return r.stdout.strip() == "active"


def _written_by_tiroir(path: Path, marker: str) -> bool:
    try:
        return path.is_file() and marker in path.read_text(encoding="utf-8", errors="replace")
    except OSError:
        return False


def _remove_user_units() -> bool:
    """Supprime les unités générées dans ~/.config/systemd/user (ancien mode)."""
    removed = False
    for name in UNIT_NAMES:
        unit = UNIT_DIR / name
        if _written_by_tiroir(unit, "Description=Tiroir - "):
            unit.unlink()
            removed = True
    return removed


def _remove_local_install(name: str, app_id: str) -> bool:
    """Retire une copie installée par install.sh dans ~/.local (programme, lanceur,
    entrée de menu, icône). Les règles et l'historique ne sont pas touchés."""
    app_dir = LOCAL_SHARE / name
    if not (app_dir / f"{name}_engine.py").exists() or ENGINE_PATH.parent == app_dir.resolve():
        return False
    shutil.rmtree(app_dir, ignore_errors=True)
    for path in (HOME / ".local" / "bin" / name,
                 LOCAL_SHARE / "applications" / f"{app_id}.desktop"):
        if _written_by_tiroir(path, f"share/{name}/app.py"):
            path.unlink()
    icon = LOCAL_SHARE / "icons" / "hicolor" / "scalable" / "apps" / f"{app_id}.svg"
    if icon.exists():
        icon.unlink()
    try:
        subprocess.run(["update-desktop-database", str(LOCAL_SHARE / "applications")],
                       capture_output=True)
    except OSError:
        pass
    return True


def migrate_from_rangeur() -> bool:
    """Coupe et retire ce que Rangeur (ancien nom de Tiroir) a laissé pour cet
    utilisateur : services, liens d'activation, drop-in, copie dans ~/.local.
    Fonctionne que Rangeur ait été installé par script ou par paquet RPM."""
    changed = False
    wants = UNIT_DIR / "default.target.wants"
    generated = [UNIT_DIR / n for n in OLD_UNIT_NAMES
                 if _written_by_tiroir(UNIT_DIR / n, "Description=Rangeur - ")]
    links = [wants / n for n in OLD_UNIT_NAMES if (wants / n).is_symlink()]
    dropin = UNIT_DIR / f"{OLD_NAME}.path.d"
    if generated or links or dropin.exists():
        _systemctl("stop", *OLD_UNIT_NAMES)
        _systemctl("disable", *OLD_UNIT_NAMES[::2])   # peut échouer si le paquet est parti
        for f in generated + links:
            try:
                f.unlink()
            except FileNotFoundError:
                pass
        shutil.rmtree(dropin, ignore_errors=True)
        _systemctl("daemon-reload")
        changed = True
    if _remove_local_install(OLD_NAME, OLD_APP_ID):
        changed = True
    return changed


def migrate_old_installs() -> bool:
    """Reprise des anciennes installations quand Tiroir tourne depuis le paquet RPM.

    - ancien script rangement.sh : ses services sont coupés (fichiers laissés en place) ;
    - ancienne installation de Tiroir par install.sh dans ~/.local : unités, lanceur,
      entrée de menu et icône sont retirés pour ne pas masquer ceux du paquet.
      Règles (~/.config/tiroir) et historique (~/.local/state/tiroir) sont gardés.
    Renvoie True si quelque chose a changé.
    """
    if not system_units_installed() or ENGINE_PATH.parent == LEGACY_APP_DIR.resolve():
        return False
    changed = False

    if any((UNIT_DIR / u).exists() for u in LEGACY_SCRIPT_UNITS):
        r = subprocess.run(["systemctl", "--user", "is-enabled", *LEGACY_SCRIPT_UNITS[:2]],
                           capture_output=True, text=True)
        if "enabled" in r.stdout.split():
            _systemctl("disable", "--now", *LEGACY_SCRIPT_UNITS)
            changed = True

    if any(_written_by_tiroir(UNIT_DIR / n, "Description=Tiroir - ") for n in UNIT_NAMES):
        # les liens d'activation pointent vers les anciens fichiers : on les retire d'abord
        _systemctl("disable", "tiroir.path", "tiroir-demarrage.service")
        _remove_user_units()
        changed = True

    if _remove_local_install("tiroir", APP_ID):
        changed = True
    return changed


def ensure_units() -> bool:
    """Au lancement de l'application installée par RPM : prépare la surveillance
    pour cet utilisateur si ce n'est pas déjà fait (premier lancement, migration)."""
    migrated = migrate_from_rangeur()
    if not system_units_installed():
        if migrated:
            apply_units()
        return migrated
    migrated = migrate_old_installs() or migrated
    if migrated or not DROPIN_FILE.exists():
        apply_units()
        return True
    return False


def remove_units() -> None:
    """Coupe la surveillance et retire ce que Tiroir a écrit dans ~/.config/systemd/user.
    Les règles et l'historique sont conservés."""
    _systemctl("disable", "--now", "tiroir.path", "tiroir-demarrage.service")
    _remove_user_units()
    if DROPIN_FILE.exists():
        DROPIN_FILE.unlink()
    try:
        DROPIN_DIR.rmdir()
    except OSError:
        pass
    _systemctl("daemon-reload")


# ---------------------------------------------------------------------------

def main(argv: list) -> int:
    mode = argv[1] if len(argv) > 1 else "--manuel"
    if mode == "--appliquer":
        migrate_from_rangeur()
        apply_units()
        return 0
    if mode == "--retirer":
        remove_units()
        print("Surveillance coupée. Tes règles restent dans ~/.config/tiroir.")
        return 0
    if mode not in ("--direct", "--demarrage", "--manuel"):
        print(__doc__)
        return 2
    n = process(mode)
    if n:
        print(f"{n} fichier(s) traité(s).")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
