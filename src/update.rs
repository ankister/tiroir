// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Antoine

//! Mise à jour depuis les releases GitHub de ankister/tiroir.
//!
//! Rien n'est installé sans l'accord de l'utilisateur : ce module sait
//! seulement trouver la dernière release, la comparer à la version en cours,
//! télécharger le paquet RPM et vérifier sa somme SHA-256.

use std::path::{Path, PathBuf};

use gtk::glib;
use serde::Deserialize;
use soup::prelude::*;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const RELEASES_URL: &str = "https://api.github.com/repos/ankister/tiroir/releases/latest";

/// Adresse interrogée. `TIROIR_UPDATE_URL` ne sert qu'aux tests.
fn releases_url() -> String {
    std::env::var("TIROIR_UPDATE_URL")
        .ok()
        .filter(|u| !u.is_empty())
        .unwrap_or_else(|| RELEASES_URL.to_string())
}

#[derive(Debug, Clone, Deserialize)]
pub struct Asset {
    pub name: String,
    pub browser_download_url: String,
    #[serde(default)]
    pub size: u64,
    /// « sha256:… », calculé par GitHub pour chaque fichier joint.
    #[serde(default)]
    pub digest: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Release {
    pub tag_name: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub body: Option<String>,
    pub html_url: String,
    #[serde(default)]
    pub assets: Vec<Asset>,
}

impl Release {
    pub fn version(&self) -> String {
        self.tag_name.trim_start_matches(['v', 'V']).to_string()
    }

    pub fn is_newer(&self) -> bool {
        is_newer(&self.version(), CURRENT_VERSION)
    }

    /// Le paquet RPM binaire pour cette machine (pas le .src.rpm).
    pub fn rpm_asset(&self) -> Option<&Asset> {
        let suffix = format!(".{}.rpm", std::env::consts::ARCH);
        self.assets
            .iter()
            .find(|a| a.name.starts_with("tiroir-") && a.name.ends_with(&suffix))
    }

    /// Somme SHA-256 attendue pour un fichier : celle de GitHub, sinon un
    /// fichier SHA256SUMS joint à la release (lu par `expected_sha256_from_sums`).
    pub fn github_digest(asset: &Asset) -> Option<String> {
        asset
            .digest
            .as_deref()
            .and_then(|d| d.strip_prefix("sha256:"))
            .filter(|h| h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit()))
            .map(str::to_ascii_lowercase)
    }

    pub fn sums_asset(&self) -> Option<&Asset> {
        self.assets.iter().find(|a| a.name == "SHA256SUMS")
    }
}

/// Notes de version lisibles hors de GitHub : Markdown simplifié, blocs de
/// code retirés, texte limité à `max` caractères.
pub fn plain_notes(markdown: &str, max: usize) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut in_code = false;
    for line in markdown.lines() {
        let t = line.trim();
        if t.starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if in_code {
            continue;
        }
        let t = t.trim_start_matches('#').trim_start();
        let t = match t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) {
            Some(rest) => format!("• {rest}"),
            None => t.to_string(),
        };
        let t = t.replace("**", "").replace('`', "");
        if t.is_empty() && out.last().is_none_or(|l| l.is_empty()) {
            continue;
        }
        out.push(t);
    }
    let text = out.join("\n").trim().to_string();
    if text.chars().count() > max {
        let cut: String = text.chars().take(max).collect();
        // coupe à la fin d'une ligne si possible
        match cut.rfind('\n') {
            Some(i) if i > max / 2 => format!("{}\n…", cut[..i].trim_end()),
            _ => format!("{}…", cut.trim_end()),
        }
    } else {
        text
    }
}

/// 0.2.0 -> 0.2 (comme le numéro du paquet RPM et des releases).
pub fn display_version(v: &str) -> String {
    v.strip_suffix(".0")
        .filter(|s| s.contains('.'))
        .unwrap_or(v)
        .to_string()
}

/// Numéros de version comparés chiffre par chiffre : 0.2 = 0.2.0 < 0.2.1 < 0.3 < 0.10 < 1.0.
fn numbers(v: &str) -> Vec<u64> {
    v.split(['.', '-', '+'])
        .map_while(|p| p.parse::<u64>().ok())
        .collect()
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    let (mut a, mut b) = (numbers(candidate), numbers(current));
    if a.is_empty() {
        return false;
    }
    let n = a.len().max(b.len());
    a.resize(n, 0);
    b.resize(n, 0);
    a > b
}

/// Ligne « <somme>  <nom> » d'un fichier SHA256SUMS (format de sha256sum).
pub fn expected_sha256_from_sums(sums: &str, file: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        let hash = parts.next()?;
        let name = parts.next()?.trim_start_matches('*');
        (name == file && hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit()))
            .then(|| hash.to_ascii_lowercase())
    })
}

pub fn sha256_hex(data: &[u8]) -> String {
    let mut sum = glib::Checksum::new(glib::ChecksumType::Sha256).expect("SHA-256");
    sum.update(data);
    sum.string().expect("somme SHA-256").to_string()
}

/// Tiroir tourne-t-il depuis le paquet RPM (et peut donc être mis à jour par dnf) ?
pub fn installed_by_rpm() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.canonicalize().ok())
        .is_some_and(|p| p == Path::new("/usr/bin/tiroir"))
}

fn cache_dir() -> PathBuf {
    match std::env::var_os("XDG_CACHE_HOME") {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ => crate::engine::home().join(".cache"),
    }
    .join("tiroir")
}

// ---------------------------------------------------------------------------
// Réseau (libsoup, dans la boucle GLib de l'interface)
// ---------------------------------------------------------------------------

fn session() -> soup::Session {
    let s = soup::Session::new();
    s.set_user_agent(&format!("Tiroir/{CURRENT_VERSION}"));
    s.set_timeout(30);
    s
}

async fn get(
    session: &soup::Session,
    url: &str,
    accept: &str,
) -> Result<(u32, glib::Bytes), String> {
    let msg = soup::Message::new("GET", url).map_err(|e| format!("Adresse invalide : {e}"))?;
    if let Some(h) = msg.request_headers() {
        h.append("Accept", accept);
    }
    let bytes = session
        .send_and_read_future(&msg, glib::Priority::DEFAULT)
        .await
        .map_err(|e| format!("Impossible de joindre GitHub ({e}). Vérifie ta connexion."))?;
    Ok((msg.status_code(), bytes))
}

#[derive(Debug)]
pub enum Check {
    UpToDate,
    Available(Release),
    NoRelease,
}

/// Interroge GitHub pour la dernière release publiée.
pub async fn check() -> Result<Check, String> {
    let s = session();
    let (status, body) = get(&s, &releases_url(), "application/vnd.github+json").await?;
    match status {
        200 => {
            let release: Release = serde_json::from_slice(&body)
                .map_err(|e| format!("Réponse de GitHub illisible : {e}"))?;
            Ok(if release.is_newer() {
                Check::Available(release)
            } else {
                Check::UpToDate
            })
        }
        404 => Ok(Check::NoRelease),
        403 | 429 => {
            Err("GitHub limite le nombre de vérifications : réessaie dans une heure.".into())
        }
        code => Err(format!("GitHub a répondu avec le code {code}.")),
    }
}

/// Télécharge le RPM de la release et vérifie sa somme SHA-256.
/// Renvoie le chemin du fichier téléchargé.
pub async fn download(release: &Release) -> Result<PathBuf, String> {
    let asset = release
        .rpm_asset()
        .ok_or("Cette version ne contient pas de paquet RPM pour cette machine.")?;
    let s = session();

    let expected = match Release::github_digest(asset) {
        Some(h) => h,
        None => {
            let sums = release.sums_asset().ok_or(
                "GitHub ne donne pas de somme de contrôle pour ce paquet : installation refusée.",
            )?;
            let (status, body) =
                get(&s, &sums.browser_download_url, "application/octet-stream").await?;
            if status != 200 {
                return Err(format!(
                    "Téléchargement de SHA256SUMS impossible (code {status})."
                ));
            }
            expected_sha256_from_sums(&String::from_utf8_lossy(&body), &asset.name)
                .ok_or("SHA256SUMS ne mentionne pas ce paquet : installation refusée.")?
        }
    };

    let (status, body) = get(&s, &asset.browser_download_url, "application/octet-stream").await?;
    if status != 200 {
        return Err(format!("Téléchargement impossible (code {status})."));
    }
    let actual = sha256_hex(&body);
    if actual != expected {
        return Err(format!(
            "Le fichier téléchargé est abîmé ou modifié (somme SHA-256 différente) : installation refusée.\n\
             Attendu : {expected}\nObtenu : {actual}"
        ));
    }
    let dir = cache_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    // nom du fichier contrôlé : pas de « / » venant de GitHub
    let name = Path::new(&asset.name)
        .file_name()
        .ok_or("Nom de fichier invalide.")?;
    let path = dir.join(name);
    std::fs::write(&path, &body).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
}

/// Installe le paquet avec dnf, après la demande de mot de passe de polkit.
pub async fn install(rpm: &Path) -> Result<(), String> {
    let proc = gtk::gio::Subprocess::newv(
        &[
            std::ffi::OsStr::new("pkexec"),
            std::ffi::OsStr::new("dnf"),
            std::ffi::OsStr::new("install"),
            std::ffi::OsStr::new("-y"),
            rpm.as_os_str(),
        ],
        gtk::gio::SubprocessFlags::STDOUT_SILENCE | gtk::gio::SubprocessFlags::STDERR_PIPE,
    )
    .map_err(|e| format!("Impossible de lancer pkexec : {e}"))?;
    let (_, stderr) = proc
        .communicate_utf8_future(None)
        .await
        .map_err(|e| e.to_string())?;
    match proc.exit_status() {
        0 => Ok(()),
        // pkexec : fenêtre d'authentification fermée ou mot de passe refusé
        126 | 127 => Err("Installation annulée.".into()),
        code => {
            let detail = stderr.map(|s| s.trim().to_string()).unwrap_or_default();
            let last: Vec<&str> = detail.lines().rev().take(6).collect();
            let last: Vec<&str> = last.into_iter().rev().collect();
            Err(format!("dnf a échoué (code {code}).\n{}", last.join("\n")))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert!(is_newer("2.1", "2.0.0"));
        assert!(is_newer("2.0.1", "2.0"));
        assert!(is_newer("10.0", "9.9.9"));
        assert!(!is_newer("2.0", "2.0.0"));
        assert!(!is_newer("1.9", "2.0.0"));
        assert!(!is_newer("nimporte", "2.0.0"));
        assert!(is_newer("2.1-rc1", "2.0.0"));
        // Numérotation 0.x (Tiroir 0.2)
        assert!(is_newer("0.3", "0.2.0"));
        assert!(is_newer("0.2.1", "0.2.0"));
        assert!(is_newer("0.10", "0.9.0"));
        assert!(!is_newer("0.2", "0.2.0"));
        assert!(!is_newer("0.1.9", "0.2.0"));
    }

    #[test]
    fn zero_x_tags_against_current_version() {
        assert_eq!(CURRENT_VERSION, env!("CARGO_PKG_VERSION"));
        let rel = |tag: &str| -> Release {
            serde_json::from_str(&format!(
                r#"{{"tag_name": "{tag}", "html_url": "https://x", "assets": [
                  {{"name": "tiroir-0.3-1.{arch}.rpm", "browser_download_url": "https://x/bin", "size": 2}}]}}"#,
                arch = std::env::consts::ARCH
            ))
            .unwrap()
        };
        let current = display_version(CURRENT_VERSION);
        assert!(!rel(&format!("v{current}")).is_newer());
        assert!(!rel(&format!("v{CURRENT_VERSION}")).is_newer());
        assert!(rel("v99.0").is_newer());
        assert!(!rel("v0.0.1").is_newer());
        assert!(rel("v0.3").rpm_asset().is_some());
    }

    #[test]
    fn release_parsing_and_assets() {
        let json = r#"{"tag_name": "v99.1", "html_url": "https://github.com/ankister/tiroir/releases/tag/v2.1",
            "body": "Notes", "assets": [
              {"name": "tiroir-2.1-1.src.rpm", "browser_download_url": "https://x/src", "size": 1},
              {"name": "tiroir-2.1-1.x86_64.rpm", "browser_download_url": "https://x/bin", "size": 2,
               "digest": "sha256:ABCDEF0123456789abcdef0123456789abcdef0123456789abcdef0123456789"},
              {"name": "tiroir-2.1-1.aarch64.rpm", "browser_download_url": "https://x/arm", "size": 3}
            ], "autre": 1}"#;
        let r: Release = serde_json::from_str(json).unwrap();
        assert_eq!(r.version(), "99.1");
        assert!(r.is_newer());
        let a = r.rpm_asset().unwrap();
        assert_eq!(
            a.name,
            format!("tiroir-2.1-1.{}.rpm", std::env::consts::ARCH)
        );
        if std::env::consts::ARCH == "x86_64" {
            assert_eq!(
                Release::github_digest(a).unwrap(),
                "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789"
            );
        }
    }

    #[test]
    fn notes_and_versions_for_display() {
        let md = "Texte **gras** et `code`.\n\n### Nouveautés\n- un\n* deux\n\n```bash\nsudo dnf install x\n```\nFin";
        assert_eq!(
            plain_notes(md, 1000),
            "Texte gras et code.\n\nNouveautés\n• un\n• deux\n\nFin"
        );
        assert_eq!(
            plain_notes("ligne un\nligne deux est longue", 15),
            "ligne un\n…"
        );
        assert_eq!(display_version("2.0.0"), "2.0");
        assert_eq!(display_version("2.1.3"), "2.1.3");
        assert_eq!(display_version("2.0"), "2.0");
        assert_eq!(display_version("0.2.0"), "0.2");
    }

    #[test]
    fn sums_file() {
        let sums = "0000000000000000000000000000000000000000000000000000000000000000  autre.rpm\n\
                    ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff *tiroir-2.1-1.x86_64.rpm\n";
        assert_eq!(
            expected_sha256_from_sums(sums, "tiroir-2.1-1.x86_64.rpm").unwrap(),
            "f".repeat(64)
        );
        assert!(expected_sha256_from_sums(sums, "absent.rpm").is_none());
    }

    #[test]
    fn sha256() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
