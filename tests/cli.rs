// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Antoine

//! Tests de bout en bout : le vrai programme, lancé dans un dossier personnel
//! temporaire, avec de faux systemctl, gio et xdg-user-dir.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

const BIN: &str = env!("CARGO_BIN_EXE_tiroir");

struct Sandbox {
    root: PathBuf,
    home: PathBuf,
    bin: PathBuf,
}

impl Sandbox {
    fn new() -> Sandbox {
        static N: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "tiroir-test-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = fs::remove_dir_all(&root);
        let home = root.join("home");
        let bin = root.join("bin");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&bin).unwrap();
        let log = root.join("systemctl.log");
        script(
            &bin.join("systemctl"),
            &format!("echo \"$*\" >> '{}'", log.display()),
        );
        script(
            &bin.join("gio"),
            "mkdir -p \"$HOME/.Corbeille\" && mv \"$2\" \"$HOME/.Corbeille/\"",
        );
        script(
            &bin.join("xdg-user-dir"),
            "case \"$1\" in DOWNLOAD) echo \"$HOME/Téléchargements\";; \
             DESKTOP) echo \"$HOME/Bureau\";; DOCUMENTS) echo \"$HOME/Documents\";; esac",
        );
        script(&bin.join("update-desktop-database"), "true");
        Sandbox { root, home, bin }
    }

    fn run(&self, args: &[&str], extra_env: &[(&str, &Path)]) -> String {
        let out = self.command(args, extra_env).output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    }

    fn command(&self, args: &[&str], extra_env: &[(&str, &Path)]) -> Command {
        let mut cmd = Command::new(BIN);
        cmd.args(args)
            .env_clear()
            .env("HOME", &self.home)
            .env("PATH", format!("{}:/usr/bin:/bin", self.bin.display()))
            .env("TIROIR_SYSTEM_UNIT_DIR", self.root.join("pas-de-paquet"));
        for (k, v) in extra_env {
            cmd.env(k, v);
        }
        cmd
    }

    fn put(&self, rel: &str, content: &str) {
        let p = self.home.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, content).unwrap();
    }

    fn has(&self, rel: &str) -> bool {
        self.home.join(rel).symlink_metadata().is_ok()
    }

    fn read(&self, rel: &str) -> String {
        fs::read_to_string(self.home.join(rel)).unwrap()
    }

    fn log(&self) -> String {
        fs::read_to_string(self.root.join("systemctl.log")).unwrap_or_default()
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn script(path: &Path, body: &str) {
    fs::write(path, format!("#!/bin/bash\n{body}\n")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn sorts_with_default_rules() {
    let s = Sandbox::new();
    for name in [
        "Facture.PDF",
        "CE3E3V2_benchy.gcode",
        "autre.gcode",
        "film.torrent",
        "dl.pdf.part",
        ".cache.pdf",
    ] {
        s.put(&format!("Téléchargements/{name}"), "contenu");
    }
    s.put("Téléchargements/vide.pdf", "");
    s.put("Téléchargements/PDF/Facture.PDF", "ancienne");
    s.put("Bureau/doc.pdf", "pas de règle PDF sur le Bureau");

    let out = s.run(&["--manuel"], &[]);
    assert!(out.ends_with("3 fichier(s) traité(s).\n"), "{out}");
    assert_eq!(s.read("Téléchargements/PDF/Facture (1).PDF"), "contenu");
    assert_eq!(s.read("Téléchargements/PDF/Facture.PDF"), "ancienne");
    assert!(s.has("Documents/Impression3D/Fichiers_gCode/Ender_3V2/CE3E3V2_benchy.gcode"));
    assert!(s.has("Documents/Impression3D/Fichiers_gCode/autre.gcode"));
    // jamais touchés, ou pas de règle
    for kept in [
        "Téléchargements/vide.pdf",
        "Téléchargements/dl.pdf.part",
        "Téléchargements/.cache.pdf",
        "Bureau/doc.pdf",
    ] {
        assert!(s.has(kept), "{kept}");
    }
    // règle « au démarrage » : attend
    assert!(s.has("Téléchargements/film.torrent"));
    s.run(&["--demarrage"], &[]);
    assert!(!s.has("Téléchargements/film.torrent"));
    assert!(s.has(".Corbeille/film.torrent"));

    let history = s.read(".local/state/tiroir/historique.jsonl");
    assert_eq!(history.lines().count(), 4);
    assert!(history
        .lines()
        .last()
        .unwrap()
        .contains(r#""action": "supprimer""#));
    assert!(history
        .lines()
        .last()
        .unwrap()
        .ends_with(r#""corbeille": true}"#));
}

#[test]
fn takes_over_rangeur() {
    let s = Sandbox::new();
    s.put(
        ".config/rangeur/config.json",
        r#"{"version": 1, "dossiers": [], "regles": []}"#,
    );
    s.put(".local/state/rangeur/historique.jsonl", "");
    s.put(
        ".config/systemd/user/rangeur.path",
        "[Unit]\nDescription=Rangeur - surveillance\n",
    );
    s.put(
        ".config/systemd/user/rangeur.path.d/dossiers.conf",
        "[Path]\n",
    );
    s.put(".local/share/rangeur/rangeur_engine.py", "#");
    s.put(
        ".local/bin/rangeur",
        "exec python3 ~/.local/share/rangeur/app.py",
    );

    s.run(&["--appliquer"], &[]);
    assert!(s.has(".config/tiroir/config.json") && !s.has(".config/rangeur"));
    assert!(s.has(".local/state/tiroir/historique.jsonl") && !s.has(".local/state/rangeur"));
    for gone in [
        ".config/systemd/user/rangeur.path",
        ".config/systemd/user/rangeur.path.d",
        ".local/share/rangeur",
        ".local/bin/rangeur",
    ] {
        assert!(!s.has(gone), "{gone}");
    }
    assert!(s
        .log()
        .starts_with("--user stop rangeur.path rangeur.service rangeur-demarrage.service\n"));
    // pas de dossier surveillé : surveillance coupée
    assert!(s.log().contains("--user disable --now tiroir.path\n"));
}

#[test]
fn package_mode_writes_only_the_dropin() {
    let s = Sandbox::new();
    let system = s.root.join("usr-lib-systemd-user");
    fs::create_dir_all(&system).unwrap();
    fs::write(system.join("tiroir.service"), "").unwrap();
    // ancienne copie faite par install.sh (version Rust) : retirée
    s.put(".local/share/tiroir/tiroir", "binaire");
    s.put(
        ".local/bin/tiroir",
        "exec ~/.local/share/tiroir/tiroir \"$@\"",
    );

    s.run(&["--appliquer"], &[("TIROIR_SYSTEM_UNIT_DIR", &system)]);
    let dropin = s.read(".config/systemd/user/tiroir.path.d/dossiers.conf");
    let dl = s.home.join("Téléchargements");
    assert_eq!(
        dropin,
        format!(
            "# Écrit par Tiroir : dossiers surveillés\n[Path]\nPathChanged={}\nPathChanged={}\n",
            dl.display(),
            s.home.join("Bureau").display()
        )
    );
    assert!(!s.has(".config/systemd/user/tiroir.service"));
    assert!(s.log().contains(
        "--user daemon-reload\n--user reset-failed tiroir.path tiroir.service\n\
         --user enable tiroir-demarrage.service\n--user enable tiroir.path\n\
         --user restart tiroir.path\n"
    ));

    s.run(&["--retirer"], &[("TIROIR_SYSTEM_UNIT_DIR", &system)]);
    assert!(!s.has(".config/systemd/user/tiroir.path.d"));
    assert!(s.has(".config/tiroir/config.json"));
}

#[test]
fn script_mode_generates_units_pointing_to_the_program() {
    let s = Sandbox::new();
    s.put(
        ".config/tiroir/config.json",
        r#"{"dossiers": ["~/100%"], "regles": []}"#,
    );
    s.run(&["--appliquer"], &[]);
    let path = s.read(".config/systemd/user/tiroir.path");
    assert!(
        path.contains(&format!("PathChanged={}/100%%\n", s.home.display())),
        "{path}"
    );
    let service = s.read(".config/systemd/user/tiroir.service");
    let exe = fs::canonicalize(BIN).unwrap();
    assert!(
        service.contains(&format!("ExecStart=\"{}\" --direct\n", exe.display())),
        "{service}"
    );
    // une rafale de fichiers ne doit pas faire tomber la surveillance
    assert!(service.contains("\nStartLimitIntervalSec=0\n"), "{service}");
}

#[test]
fn systemctl_errors_are_reported() {
    let s = Sandbox::new();
    script(
        &s.bin.join("systemctl"),
        "[ \"$2\" = enable ] && { echo 'Failed to connect to bus' >&2; exit 1; }; exit 0",
    );
    let out = s.command(&["--appliquer"], &[]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains(
            "systemctl --user enable tiroir-demarrage.service a échoué : Failed to connect to bus"
        ),
        "{err}"
    );
    // les règles sont tout de même écrites
    assert!(s.has(".config/tiroir/config.json"));
}
