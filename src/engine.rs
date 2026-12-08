// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Antoine

//! Moteur de rangement : configuration, application des règles, historique,
//! annulation, unités systemd et reprise des anciennes installations.
//!
//! Aucune dépendance graphique. Les formats de fichiers (config.json,
//! historique.jsonl, ignores.json) sont ceux de la version Python : une
//! installation existante est reprise telle quelle.

use std::collections::BTreeSet;
use std::env;
use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub const APP_ID: &str = "fr.antoine.Tiroir";

pub const ACTION_MOVE: &str = "deplacer";
pub const ACTION_DELETE: &str = "supprimer";
pub const WHEN_NOW: &str = "immediat";
pub const WHEN_STARTUP: &str = "demarrage";
pub const CONFLICT_NUMBER: &str = "numeroter";
pub const CONFLICT_OVERWRITE: &str = "ecraser";
pub const CONFLICT_SKIP: &str = "ignorer";

pub const HISTORY_MAX: usize = 500;

/// Fichiers temporaires de navigateurs ou de copies en cours : jamais touchés.
const IGNORED_SUFFIXES: [&str; 7] = [
    ".part",
    ".crdownload",
    ".tmp",
    ".download",
    ".partial",
    ".!qb",
    ".opdownload",
];

const UNIT_NAMES: [&str; 3] = ["tiroir.path", "tiroir.service", "tiroir-demarrage.service"];
const LEGACY_SCRIPT_UNITS: [&str; 3] = [
    "rangement.path",
    "rangement-demarrage.service",
    "rangement.service",
];

/// L'application s'appelait « Rangeur » : données, unités et installations à reprendre.
const OLD_NAME: &str = "rangeur";
const OLD_APP_ID: &str = "fr.antoine.Rangeur";
const OLD_UNIT_NAMES: [&str; 3] = [
    "rangeur.path",
    "rangeur.service",
    "rangeur-demarrage.service",
];

// ---------------------------------------------------------------------------
// Emplacements
// ---------------------------------------------------------------------------

fn env_dir(var: &str, fallback: &[&str]) -> PathBuf {
    match env::var_os(var) {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ => fallback.iter().fold(home(), |p, c| p.join(c)),
    }
}

pub fn home() -> PathBuf {
    env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

fn config_home() -> PathBuf {
    env_dir("XDG_CONFIG_HOME", &[".config"])
}
pub fn config_dir() -> PathBuf {
    config_home().join("tiroir")
}
pub fn state_dir() -> PathBuf {
    env_dir("XDG_STATE_HOME", &[".local", "state"]).join("tiroir")
}
pub fn config_file() -> PathBuf {
    config_dir().join("config.json")
}
pub fn history_file() -> PathBuf {
    state_dir().join("historique.jsonl")
}
fn ignore_file() -> PathBuf {
    state_dir().join("ignores.json")
}
fn lock_file() -> PathBuf {
    state_dir().join("verrou")
}
fn unit_dir() -> PathBuf {
    config_home().join("systemd").join("user")
}
fn local_share() -> PathBuf {
    env_dir("XDG_DATA_HOME", &[".local", "share"])
}
/// Copie faite par install.sh.
fn legacy_app_dir() -> PathBuf {
    local_share().join("tiroir")
}
fn old_config_dir() -> PathBuf {
    config_home().join(OLD_NAME)
}
fn old_state_dir() -> PathBuf {
    env_dir("XDG_STATE_HOME", &[".local", "state"]).join(OLD_NAME)
}

/// Installation système (paquet RPM) : les unités sont fournies par le paquet dans
/// /usr/lib/systemd/user ; on n'écrit chez l'utilisateur que la liste des dossiers
/// surveillés, dans un complément (drop-in) de tiroir.path.
/// `TIROIR_SYSTEM_UNIT_DIR` ne sert qu'aux tests.
fn system_unit_dir() -> PathBuf {
    env::var_os("TIROIR_SYSTEM_UNIT_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/usr/lib/systemd/user"))
}
fn dropin_dir() -> PathBuf {
    unit_dir().join("tiroir.path.d")
}
pub fn dropin_file() -> PathBuf {
    dropin_dir().join("dossiers.conf")
}

/// Chemin du programme en cours (remplace ENGINE_PATH de la version Python).
fn engine_path() -> PathBuf {
    env::current_exe()
        .ok()
        .and_then(|p| p.canonicalize().ok())
        .unwrap_or_else(|| PathBuf::from("/usr/bin/tiroir"))
}

// ---------------------------------------------------------------------------
// Chemins
// ---------------------------------------------------------------------------

/// Équivalent de os.path.expanduser pour « ~ » et « ~/… », puis normalisation
/// comme pathlib (barres doublées et « . » retirés).
pub fn expand(path: &str) -> PathBuf {
    let p = if path == "~" {
        home()
    } else if let Some(rest) = path.strip_prefix("~/") {
        home().join(rest)
    } else {
        PathBuf::from(path)
    };
    normalize(&p)
}

fn normalize(p: &Path) -> PathBuf {
    p.components()
        .filter(|c| !matches!(c, Component::CurDir))
        .collect()
}

/// Comme Path.resolve() (non strict) : résout ce qui existe, garde le reste.
fn resolve(p: &Path) -> PathBuf {
    let abs = if p.is_absolute() {
        p.to_path_buf()
    } else {
        env::current_dir().unwrap_or_default().join(p)
    };
    let mut rest: Vec<&OsStr> = Vec::new();
    let mut cur: &Path = &abs;
    loop {
        if let Ok(real) = cur.canonicalize() {
            let mut out = real;
            for c in rest.iter().rev() {
                if *c == ".." {
                    out.pop();
                } else {
                    out.push(c);
                }
            }
            return out;
        }
        match (cur.parent(), cur.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name);
                cur = parent;
            }
            _ => return normalize(&abs),
        }
    }
}

fn path_str(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// /home/antoine/Téléchargements -> ~/Téléchargements
pub fn short(path: &str) -> String {
    let h = path_str(&home());
    if path == h {
        "~".into()
    } else if let Some(rest) = path.strip_prefix(&format!("{h}/")) {
        format!("~/{rest}")
    } else {
        path.into()
    }
}

/// Chemin d'un dossier XDG (DOWNLOAD, DESKTOP, DOCUMENTS), localisé.
fn user_dir(kind: &str, fallback: &str) -> String {
    if let Ok(out) = Command::new("xdg-user-dir")
        .arg(kind)
        .stderr(Stdio::null())
        .output()
    {
        let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if out.status.success() && !path.is_empty() && path != path_str(&home()) {
            return path;
        }
    }
    path_str(&home().join(fallback))
}

// ---------------------------------------------------------------------------
// Configuration
// ---------------------------------------------------------------------------

fn d_true() -> bool {
    true
}
fn d_rule_name() -> String {
    "Nouvelle règle".into()
}
fn d_action() -> String {
    ACTION_MOVE.into()
}
fn d_when() -> String {
    WHEN_NOW.into()
}
fn d_version() -> Value {
    Value::from(1)
}
fn d_delay() -> Value {
    Value::from(3)
}
fn d_conflict() -> String {
    CONFLICT_NUMBER.into()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    #[serde(default = "d_rule_name")]
    pub nom: String,
    #[serde(default = "d_true")]
    pub active: bool,
    #[serde(default)]
    pub extensions: Vec<String>,
    #[serde(default)]
    pub prefixe: String,
    /// "" = tous les dossiers surveillés
    #[serde(default)]
    pub source: String,
    #[serde(default = "d_action")]
    pub action: String,
    #[serde(default = "d_when")]
    pub quand: String,
    #[serde(default)]
    pub destination: String,
    /// Clés inconnues : conservées telles quelles.
    #[serde(flatten)]
    pub autres: Map<String, Value>,
}

impl Default for Rule {
    fn default() -> Self {
        Rule {
            nom: d_rule_name(),
            active: true,
            extensions: vec![],
            prefixe: String::new(),
            source: String::new(),
            action: d_action(),
            quand: d_when(),
            destination: String::new(),
            autres: Map::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Config {
    #[serde(default = "d_version")]
    pub version: Value,
    #[serde(default = "d_true")]
    pub actif: bool,
    /// Gardé tel qu'écrit dans le fichier (entier, en principe).
    #[serde(default = "d_delay")]
    pub delai: Value,
    #[serde(default = "d_conflict")]
    pub conflit: String,
    #[serde(default = "d_true")]
    pub corbeille: bool,
    #[serde(default)]
    pub dossiers: Vec<String>,
    #[serde(default)]
    pub regles: Vec<Rule>,
    /// Rechercher une nouvelle version sur GitHub au lancement de l'application.
    #[serde(default = "d_true")]
    pub maj_auto: bool,
    #[serde(flatten)]
    pub autres: Map<String, Value>,
}

impl Config {
    /// Délai en secondes, comme int() en Python (3.9 -> 3, "5" -> 5).
    pub fn delay_secs(&self) -> u64 {
        let v = match &self.delai {
            Value::Number(n) => n.as_f64().unwrap_or(3.0),
            Value::String(s) => s.trim().parse::<f64>().unwrap_or(3.0),
            Value::Bool(b) => f64::from(u8::from(*b)),
            _ => 3.0,
        };
        if v.is_finite() && v > 0.0 {
            v.trunc() as u64
        } else {
            0
        }
    }
}

fn rule(nom: &str, exts: &[&str]) -> Rule {
    Rule {
        nom: nom.into(),
        extensions: exts.iter().map(|e| e.to_string()).collect(),
        ..Rule::default()
    }
}

pub fn default_config() -> Config {
    let dl = user_dir("DOWNLOAD", "Téléchargements");
    let desktop = user_dir("DESKTOP", "Bureau");
    let docs = user_dir("DOCUMENTS", "Documents");
    let p3d = format!("{docs}/Impression3D");
    let gcode = format!("{p3d}/Fichiers_gCode");
    Config {
        version: d_version(),
        actif: true,
        delai: d_delay(),
        conflit: CONFLICT_NUMBER.into(),
        corbeille: true,
        maj_auto: true,
        dossiers: vec![dl.clone(), desktop],
        regles: vec![
            Rule {
                source: dl.clone(),
                action: ACTION_DELETE.into(),
                quand: WHEN_STARTUP.into(),
                ..rule("Torrents", &["torrent"])
            },
            Rule {
                prefixe: "CE3E3V2".into(),
                destination: format!("{gcode}/Ender_3V2"),
                ..rule("G-code Ender 3 V2", &["gcode"])
            },
            Rule {
                prefixe: "CE3MAX".into(),
                destination: format!("{gcode}/Ender_3_MaxNeo"),
                ..rule("G-code Ender 3 Max Neo", &["gcode"])
            },
            Rule {
                destination: gcode.clone(),
                ..rule("G-code (autres)", &["gcode"])
            },
            Rule {
                source: dl.clone(),
                destination: format!("{p3d}/FichiersSTL"),
                ..rule("Modèles STL", &["stl"])
            },
            Rule {
                source: dl.clone(),
                destination: format!("{dl}/PDF"),
                ..rule("PDF", &["pdf"])
            },
            Rule {
                source: dl.clone(),
                destination: format!("{dl}/Images"),
                ..rule("Images", &["jpg", "png", "webp"])
            },
            Rule {
                source: dl.clone(),
                destination: format!("{dl}/Programmes"),
                ..rule("Programmes", &["exe", "msi", "iso", "rpm", "appimage"])
            },
        ],
        autres: Map::new(),
    }
}

/// Déplace un fichier ou un dossier comme shutil.move : renommage, ou copie puis
/// suppression si la cible est sur un autre système de fichiers.
fn move_path(src: &Path, dst: &Path) -> io::Result<()> {
    match fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(e) if e.raw_os_error() == Some(libc::EXDEV) => {
            copy_tree(src, dst)?;
            if src.is_dir() {
                fs::remove_dir_all(src)
            } else {
                fs::remove_file(src)
            }
        }
        Err(e) => Err(e),
    }
}

fn copy_tree(src: &Path, dst: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(src)?;
    if meta.file_type().is_symlink() {
        std::os::unix::fs::symlink(fs::read_link(src)?, dst)
    } else if meta.is_dir() {
        fs::create_dir_all(dst)?;
        for entry in fs::read_dir(src)? {
            let entry = entry?;
            copy_tree(&entry.path(), &dst.join(entry.file_name()))?;
        }
        fs::set_permissions(dst, meta.permissions())
    } else {
        fs::copy(src, dst)?;
        // comme shutil.copy2 : on garde les dates
        let f = OpenOptions::new().write(true).open(dst)?;
        let times = fs::FileTimes::new()
            .set_accessed(meta.accessed()?)
            .set_modified(meta.modified()?);
        f.set_times(times)
    }
}

/// Reprend les règles et l'historique de Rangeur (ancien nom) s'ils existent
/// et que Tiroir n'a pas encore les siens. Les dossiers sont déplacés, pas copiés.
pub fn migrate_old_data() -> io::Result<bool> {
    let mut moved = false;
    let (cfg, old_cfg) = (config_dir(), old_config_dir());
    if !cfg.exists() && old_cfg.join("config.json").is_file() {
        fs::create_dir_all(cfg.parent().unwrap_or(Path::new("/")))?;
        move_path(&old_cfg, &cfg)?;
        moved = true;
    }
    let (state, old_state) = (state_dir(), old_state_dir());
    if !state.exists() && old_state.is_dir() {
        fs::create_dir_all(state.parent().unwrap_or(Path::new("/")))?;
        move_path(&old_state, &state)?;
        moved = true;
    }
    Ok(moved)
}

#[derive(Debug)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Error {}
impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error(e.to_string())
    }
}

pub fn load_config() -> Result<Config, Error> {
    migrate_old_data()?;
    let file = config_file();
    if !file.exists() {
        let cfg = default_config();
        save_config(&cfg)?;
        return Ok(cfg);
    }
    let text = fs::read_to_string(&file)?;
    serde_json::from_str(&text).map_err(|e| Error(format!("{} illisible : {e}", file.display())))
}

pub fn save_config(cfg: &Config) -> io::Result<()> {
    let dir = config_dir();
    fs::create_dir_all(&dir)?;
    let tmp = dir.join("config.tmp");
    let text = serde_json::to_string_pretty(cfg).map_err(io::Error::other)?;
    fs::write(&tmp, text)?;
    fs::rename(&tmp, config_file())
}

/// "PDF, .jpg  png" -> ["pdf", "jpg", "png"]
pub fn normalize_extensions(text: &str) -> Vec<String> {
    text.split([',', ';', ' '])
        .map(|p| p.trim().trim_start_matches('.').to_lowercase())
        .filter(|p| !p.is_empty())
        .collect()
}

// ---------------------------------------------------------------------------
// JSON à la manière de json.dumps (séparateurs « , » et « : »)
// ---------------------------------------------------------------------------

struct PyFormatter;

impl serde_json::ser::Formatter for PyFormatter {
    fn begin_array_value<W: ?Sized + Write>(&mut self, w: &mut W, first: bool) -> io::Result<()> {
        if first {
            Ok(())
        } else {
            w.write_all(b", ")
        }
    }
    fn begin_object_key<W: ?Sized + Write>(&mut self, w: &mut W, first: bool) -> io::Result<()> {
        if first {
            Ok(())
        } else {
            w.write_all(b", ")
        }
    }
    fn begin_object_value<W: ?Sized + Write>(&mut self, w: &mut W) -> io::Result<()> {
        w.write_all(b": ")
    }
}

fn py_json<T: Serialize + ?Sized>(value: &T) -> String {
    let mut out = Vec::new();
    let mut ser = serde_json::Serializer::with_formatter(&mut out, PyFormatter);
    value.serialize(&mut ser).expect("sérialisation JSON");
    String::from_utf8(out).expect("JSON en UTF-8")
}

// ---------------------------------------------------------------------------
// Historique et fichiers à ignorer (après une annulation)
// ---------------------------------------------------------------------------

pub type Entry = Map<String, Value>;

fn add_history(mut fields: Vec<(&str, Value)>) -> io::Result<()> {
    fs::create_dir_all(state_dir())?;
    let mut entry = Entry::new();
    let date = chrono::Local::now().format("%Y-%m-%dT%H:%M:%S").to_string();
    entry.insert("date".into(), Value::from(date));
    for (k, v) in fields.drain(..) {
        entry.insert(k.into(), v);
    }
    let mut f = OpenOptions::new()
        .create(true)
        .append(true)
        .open(history_file())?;
    writeln!(f, "{}", py_json(&entry))
}

fn trim_history() -> io::Result<()> {
    let file = history_file();
    if !file.exists() {
        return Ok(());
    }
    let text = fs::read_to_string(&file)?;
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() > HISTORY_MAX {
        fs::write(&file, lines[lines.len() - HISTORY_MAX..].join("\n") + "\n")?;
    }
    Ok(())
}

/// Les `limit` dernières entrées, de la plus récente à la plus ancienne.
pub fn read_history(limit: usize) -> Vec<Entry> {
    let Ok(text) = fs::read_to_string(history_file()) else {
        return vec![];
    };
    let mut entries: Vec<Entry> = text
        .lines()
        .filter_map(|l| serde_json::from_str::<Entry>(l).ok())
        .collect();
    entries.reverse();
    entries.truncate(limit);
    entries
}

fn write_history(entries_oldest_first: &[Entry]) -> io::Result<()> {
    fs::create_dir_all(state_dir())?;
    let mut out = String::new();
    for e in entries_oldest_first {
        out.push_str(&py_json(e));
        out.push('\n');
    }
    fs::write(history_file(), out)
}

fn load_ignored() -> BTreeSet<String> {
    fs::read_to_string(ignore_file())
        .ok()
        .and_then(|t| serde_json::from_str::<Vec<String>>(&t).ok())
        .map(|v| v.into_iter().collect())
        .unwrap_or_default()
}

fn save_ignored(paths: &BTreeSet<String>) -> io::Result<()> {
    fs::create_dir_all(state_dir())?;
    let list: Vec<&String> = paths.iter().collect();
    fs::write(ignore_file(), py_json(&list))
}

pub fn entry_str<'a>(entry: &'a Entry, key: &str) -> &'a str {
    entry.get(key).and_then(Value::as_str).unwrap_or("")
}

pub fn entry_bool(entry: &Entry, key: &str) -> bool {
    entry.get(key).is_some_and(|v| match v {
        Value::Bool(b) => *b,
        Value::Null => false,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    })
}

fn file_name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn parent_str(p: &Path) -> String {
    path_str(p.parent().unwrap_or(Path::new("")))
}

/// Remet un fichier déplacé à sa place. Renvoie un message pour l'utilisateur.
pub fn undo_move(entry: &Entry) -> io::Result<String> {
    let src = PathBuf::from(entry_str(entry, "source"));
    let dst = PathBuf::from(entry_str(entry, "destination"));
    if !dst.exists() {
        return Ok(format!(
            "« {} » n'est plus dans {}.",
            file_name(&dst),
            parent_str(&dst)
        ));
    }
    if src.exists() {
        return Ok(format!(
            "Un fichier « {} » existe déjà à l'emplacement d'origine.",
            file_name(&src)
        ));
    }
    let _lock = Lock::take()?;
    if let Some(parent) = src.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut ignored = load_ignored();
    ignored.insert(path_str(&src)); // sinon la surveillance le rangerait aussitôt
    save_ignored(&ignored)?;
    move_path(&dst, &src)?;
    let mut entries = read_history(HISTORY_MAX);
    entries.reverse();
    for e in entries.iter_mut() {
        if e.get("date") == entry.get("date")
            && e.get("source") == entry.get("source")
            && e.get("destination") == entry.get("destination")
        {
            e.insert("annule".into(), Value::Bool(true));
        }
    }
    write_history(&entries)?;
    Ok(format!(
        "« {} » est revenu dans {}. Il ne sera plus rangé automatiquement.",
        file_name(&src),
        parent_str(&src)
    ))
}

// ---------------------------------------------------------------------------
// Rangement
// ---------------------------------------------------------------------------

/// Verrou fichier (flock) : un seul rangement à la fois.
pub struct Lock(File);

impl Lock {
    pub fn take() -> io::Result<Lock> {
        fs::create_dir_all(state_dir())?;
        let f = File::create(lock_file())?;
        // SAFETY: descripteur valide, détenu par `f` pendant tout l'appel.
        if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Lock(f))
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        // SAFETY: le descripteur est encore ouvert.
        unsafe { libc::flock(self.0.as_raw_fd(), libc::LOCK_UN) };
    }
}

pub fn rule_matches(rule: &Rule, file: &Path, folder: &Path) -> bool {
    if !rule.active {
        return false;
    }
    let exts: Vec<String> = rule.extensions.iter().map(|e| e.to_lowercase()).collect();
    let prefix = rule.prefixe.trim().to_lowercase();
    if exts.is_empty() && prefix.is_empty() {
        return false; // une règle sans critère ne fait rien
    }
    let source = rule.source.trim();
    if !source.is_empty() && resolve(&expand(source)) != resolve(folder) {
        return false;
    }
    let name = file_name(file).to_lowercase();
    if !exts.is_empty() && !exts.iter().any(|e| name.ends_with(&format!(".{e}"))) {
        return false;
    }
    if !prefix.is_empty() && !name.starts_with(&prefix) {
        return false;
    }
    true
}

/// Découpage nom/extension de pathlib : « archive.tar.gz » -> (« archive.tar », « .gz »).
fn split_suffix(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(i) if i > 0 && i < name.len() - 1 => (&name[..i], &name[i..]),
        _ => (name, ""),
    }
}

/// facture.pdf -> facture (1).pdf, facture (2).pdf...
pub fn free_name(target: &Path) -> PathBuf {
    let name = file_name(target);
    let (stem, suffix) = split_suffix(&name);
    let mut n = 1;
    loop {
        let candidate = target.with_file_name(format!("{stem} ({n}){suffix}"));
        if !candidate.exists() {
            return candidate;
        }
        n += 1;
    }
}

fn delete_file(file: &Path, use_trash: bool) -> io::Result<()> {
    if use_trash {
        match Command::new("gio")
            .arg("trash")
            .arg(file)
            .stdin(Stdio::null())
            .output()
        {
            Ok(out) if out.status.success() => return Ok(()),
            Ok(out) => println!(
                "Corbeille indisponible pour {} ({}), suppression définitive.",
                file.display(),
                String::from_utf8_lossy(&out.stderr).trim()
            ),
            Err(e) => println!(
                "Corbeille indisponible pour {} ({e}), suppression définitive.",
                file.display()
            ),
        }
    }
    fs::remove_file(file)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Déclenché par la surveillance : attend le délai, règles « dès l'arrivée ».
    Direct,
    /// Ouverture de session : toutes les règles.
    Startup,
    /// Bouton « Ranger maintenant » : sans délai, règles « dès l'arrivée ».
    Manual,
}

fn has_ignored_suffix(lower_name: &str) -> bool {
    IGNORED_SUFFIXES.iter().any(|s| lower_name.ends_with(s))
}

pub fn process(mode: Mode) -> Result<usize, Error> {
    let cfg = load_config()?;
    if mode == Mode::Direct {
        if !cfg.actif {
            return Ok(0);
        }
        thread::sleep(Duration::from_secs(cfg.delay_secs()));
    }
    let include_startup = mode == Mode::Startup;
    let mut count = 0;

    let _lock = Lock::take()?;
    let ignored = load_ignored();
    let mut still_ignored = BTreeSet::new();

    for folder_str in &cfg.dossiers {
        let folder = expand(folder_str);
        if !folder.is_dir() {
            continue;
        }
        let mut files: Vec<PathBuf> = match fs::read_dir(&folder) {
            Ok(rd) => rd.filter_map(|e| e.ok().map(|e| e.path())).collect(),
            Err(e) => {
                eprintln!("Erreur sur {} : {e}", folder.display());
                continue;
            }
        };
        files.sort();
        for file in files {
            match process_file(
                &cfg,
                &file,
                &folder,
                include_startup,
                &ignored,
                &mut still_ignored,
            ) {
                Ok(true) => count += 1,
                Ok(false) => {}
                Err(e) => eprintln!("Erreur sur {} : {e}", file.display()),
            }
        }
    }

    if still_ignored != ignored {
        save_ignored(&still_ignored)?;
    }
    trim_history()?;
    Ok(count)
}

/// Traite un fichier. Renvoie vrai s'il a été déplacé ou supprimé.
fn process_file(
    cfg: &Config,
    file: &Path,
    folder: &Path,
    include_startup: bool,
    ignored: &BTreeSet<String>,
    still_ignored: &mut BTreeSet<String>,
) -> io::Result<bool> {
    let link = fs::symlink_metadata(file)?;
    if link.file_type().is_symlink() || !link.is_file() {
        return Ok(false);
    }
    let name = file_name(file);
    if name.starts_with('.') || has_ignored_suffix(&name.to_lowercase()) {
        return Ok(false);
    }
    let key = path_str(file);
    if ignored.contains(&key) {
        still_ignored.insert(key);
        return Ok(false);
    }
    if link.size() == 0 {
        return Ok(false); // fichier vide créé au début d'un téléchargement
    }

    let Some(rule) = cfg.regles.iter().find(|r| rule_matches(r, file, folder)) else {
        return Ok(false);
    };
    if rule.quand == WHEN_STARTUP && !include_startup {
        return Ok(false); // attend le prochain démarrage
    }

    if rule.action == ACTION_DELETE {
        delete_file(file, cfg.corbeille)?;
        add_history(vec![
            ("regle", Value::from(rule.nom.as_str())),
            ("action", Value::from(ACTION_DELETE)),
            ("source", Value::from(key.as_str())),
            ("corbeille", Value::Bool(cfg.corbeille)),
        ])?;
        println!("Supprimé : {key}");
        return Ok(true);
    }

    if rule.destination.is_empty() {
        return Ok(false);
    }
    let dest_dir = expand(&rule.destination);
    if resolve(&dest_dir) == resolve(folder) {
        return Ok(false);
    }
    fs::create_dir_all(&dest_dir)?;
    let mut target = dest_dir.join(&name);
    if target.exists() {
        match cfg.conflit.as_str() {
            CONFLICT_SKIP => return Ok(false),
            CONFLICT_NUMBER => target = free_name(&target),
            _ if target.is_dir() => return Ok(false),
            _ => {} // remplacer l'ancien
        }
    }
    move_path(file, &target)?;
    let target = path_str(&target);
    add_history(vec![
        ("regle", Value::from(rule.nom.as_str())),
        ("action", Value::from(ACTION_MOVE)),
        ("source", Value::from(key.as_str())),
        ("destination", Value::from(target.as_str())),
    ])?;
    println!("Déplacé : {key} -> {target}");
    Ok(true)
}

// ---------------------------------------------------------------------------
// Unités systemd
// ---------------------------------------------------------------------------

fn systemd_escape(value: &str) -> String {
    value.replace('%', "%%")
}

/// Vrai quand Tiroir est installé par le paquet RPM (unités dans /usr/lib).
pub fn system_units_installed() -> bool {
    system_unit_dir().join("tiroir.service").exists()
}

fn watch_lines(cfg: &Config) -> String {
    cfg.dossiers
        .iter()
        .map(|d| format!("PathChanged={}\n", systemd_escape(&path_str(&expand(d)))))
        .collect()
}

pub fn write_units(cfg: &Config) -> io::Result<()> {
    let units = unit_dir();
    fs::create_dir_all(&units)?;
    if system_units_installed() {
        fs::create_dir_all(dropin_dir())?;
        return fs::write(
            dropin_file(),
            format!(
                "# Écrit par Tiroir : dossiers surveillés\n[Path]\n{}",
                watch_lines(cfg)
            ),
        );
    }

    let engine = systemd_escape(&path_str(&engine_path()));
    fs::write(
        units.join("tiroir.service"),
        format!(
            "[Unit]\nDescription=Tiroir - rangement des nouveaux fichiers\n\
             # Pas de limite de démarrages : une rafale de fichiers ne doit pas\n\
             # arrêter la surveillance (tiroir.path échoue avec le service).\n\
             StartLimitIntervalSec=0\n\n\
             [Service]\nType=oneshot\nExecStart=\"{engine}\" --direct\n"
        ),
    )?;
    fs::write(
        units.join("tiroir-demarrage.service"),
        format!(
            "[Unit]\nDescription=Tiroir - rangement et règles de démarrage\n\n\
             [Service]\nType=oneshot\nExecStart=\"{engine}\" --demarrage\n\n\
             [Install]\nWantedBy=default.target\n"
        ),
    )?;
    fs::write(
        units.join("tiroir.path"),
        format!(
            "[Unit]\nDescription=Tiroir - surveillance des dossiers\n\n\
             [Path]\n{}Unit=tiroir.service\n\n[Install]\nWantedBy=default.target\n",
            watch_lines(cfg)
        ),
    )
}

/// systemctl --user, sans tenir compte du résultat : pour les nettoyages
/// (anciennes unités qui peuvent ne plus exister).
fn systemctl(args: &[&str]) {
    let _ = Command::new("systemctl")
        .arg("--user")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// systemctl --user dont l'échec doit être signalé.
fn systemctl_checked(args: &[&str]) -> Result<(), Error> {
    let cmd = format!("systemctl --user {}", args.join(" "));
    let out = Command::new("systemctl")
        .arg("--user")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .output()
        .map_err(|e| Error(format!("{cmd} : {e}")))?;
    if out.status.success() {
        return Ok(());
    }
    let msg = String::from_utf8_lossy(&out.stderr).trim().to_string();
    Err(Error(if msg.is_empty() {
        format!("{cmd} a échoué ({})", out.status)
    } else {
        format!("{cmd} a échoué : {msg}")
    }))
}

/// Écrit les unités et active ou coupe la surveillance selon la configuration.
/// Toutes les commandes systemctl sont lancées ; la première erreur est renvoyée.
pub fn apply_units(cfg: Option<&Config>) -> Result<(), Error> {
    let loaded;
    let cfg = match cfg {
        Some(c) => c,
        None => {
            loaded = load_config()?;
            &loaded
        }
    };
    write_units(cfg)?;
    let steps: &[&[&str]] = if cfg.actif && !cfg.dossiers.is_empty() {
        &[
            &["daemon-reload"],
            // une surveillance arrêtée en échec (ancienne limite de démarrages) repart
            &["reset-failed", "tiroir.path", "tiroir.service"],
            &["enable", "tiroir-demarrage.service"],
            &["enable", "tiroir.path"],
            &["restart", "tiroir.path"], // prend en compte les nouveaux dossiers
        ]
    } else {
        &[
            &["daemon-reload"],
            &["disable", "--now", "tiroir.path"],
            &["disable", "tiroir-demarrage.service"],
        ]
    };
    let mut first_error = None;
    for args in steps {
        // reset-failed échoue quand il n'y a rien à remettre à zéro : sans importance
        if args[0] == "reset-failed" {
            systemctl(args);
            continue;
        }
        if let Err(e) = systemctl_checked(args) {
            eprintln!("Tiroir : {e}");
            first_error.get_or_insert(e);
        }
    }
    match first_error {
        Some(e) => Err(Error(format!(
            "La surveillance n'a pas pu être mise en place. {e}"
        ))),
        None => Ok(()),
    }
}

fn written_by_tiroir(path: &Path, marker: &str) -> bool {
    path.is_file() && fs::read(path).is_ok_and(|b| String::from_utf8_lossy(&b).contains(marker))
}

/// Supprime les unités générées dans ~/.config/systemd/user (ancien mode).
fn remove_user_units() -> bool {
    let mut removed = false;
    for name in UNIT_NAMES {
        let unit = unit_dir().join(name);
        if written_by_tiroir(&unit, "Description=Tiroir - ") && fs::remove_file(&unit).is_ok() {
            removed = true;
        }
    }
    removed
}

/// Retire une copie installée par install.sh dans ~/.local (programme, lanceur,
/// entrée de menu, icône). Les règles et l'historique ne sont pas touchés.
/// Reconnaît la copie Python (`<nom>_engine.py`) comme la copie Rust (`<nom>`).
fn remove_local_install(name: &str, app_id: &str) -> bool {
    let share = local_share();
    let app_dir = share.join(name);
    let has_copy =
        app_dir.join(format!("{name}_engine.py")).exists() || app_dir.join(name).is_file();
    let running_from_it = engine_path().parent().map(Path::to_path_buf) == Some(resolve(&app_dir));
    if !has_copy || running_from_it {
        return false;
    }
    let _ = fs::remove_dir_all(&app_dir);
    let marker = format!("share/{name}/");
    for path in [
        home().join(".local").join("bin").join(name),
        share.join("applications").join(format!("{app_id}.desktop")),
    ] {
        if written_by_tiroir(&path, &marker) {
            let _ = fs::remove_file(&path);
        }
    }
    let icon = share
        .join("icons/hicolor/scalable/apps")
        .join(format!("{app_id}.svg"));
    if icon.exists() {
        let _ = fs::remove_file(&icon);
    }
    let _ = Command::new("update-desktop-database")
        .arg(share.join("applications"))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    true
}

/// Coupe et retire ce que Rangeur (ancien nom de Tiroir) a laissé pour cet
/// utilisateur : services, liens d'activation, drop-in, copie dans ~/.local.
/// Fonctionne que Rangeur ait été installé par script ou par paquet RPM.
pub fn migrate_from_rangeur() -> bool {
    let mut changed = false;
    let units = unit_dir();
    let wants = units.join("default.target.wants");
    let generated: Vec<PathBuf> = OLD_UNIT_NAMES
        .iter()
        .map(|n| units.join(n))
        .filter(|p| written_by_tiroir(p, "Description=Rangeur - "))
        .collect();
    let links: Vec<PathBuf> = OLD_UNIT_NAMES
        .iter()
        .map(|n| wants.join(n))
        .filter(|p| {
            p.symlink_metadata()
                .is_ok_and(|m| m.file_type().is_symlink())
        })
        .collect();
    let dropin = units.join(format!("{OLD_NAME}.path.d"));
    if !generated.is_empty() || !links.is_empty() || dropin.exists() {
        let mut stop = vec!["stop"];
        stop.extend(OLD_UNIT_NAMES);
        systemctl(&stop);
        // rangeur.path et rangeur-demarrage.service ; peut échouer si le paquet est parti
        systemctl(&["disable", OLD_UNIT_NAMES[0], OLD_UNIT_NAMES[2]]);
        for f in generated.iter().chain(links.iter()) {
            let _ = fs::remove_file(f);
        }
        let _ = fs::remove_dir_all(&dropin);
        systemctl(&["daemon-reload"]);
        changed = true;
    }
    if remove_local_install(OLD_NAME, OLD_APP_ID) {
        changed = true;
    }
    changed
}

/// Reprise des anciennes installations quand Tiroir tourne depuis le paquet RPM.
///
/// - ancien script rangement.sh : ses services sont coupés (fichiers laissés en place) ;
/// - ancienne installation de Tiroir par install.sh dans ~/.local : unités, lanceur,
///   entrée de menu et icône sont retirés pour ne pas masquer ceux du paquet.
///   Règles (~/.config/tiroir) et historique (~/.local/state/tiroir) sont gardés.
pub fn migrate_old_installs() -> bool {
    if !system_units_installed()
        || engine_path().parent().map(Path::to_path_buf) == Some(resolve(&legacy_app_dir()))
    {
        return false;
    }
    let mut changed = false;
    let units = unit_dir();

    if LEGACY_SCRIPT_UNITS.iter().any(|u| units.join(u).exists()) {
        let out = Command::new("systemctl")
            .args([
                "--user",
                "is-enabled",
                LEGACY_SCRIPT_UNITS[0],
                LEGACY_SCRIPT_UNITS[1],
            ])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output();
        if out.is_ok_and(|o| {
            String::from_utf8_lossy(&o.stdout)
                .split_whitespace()
                .any(|w| w == "enabled")
        }) {
            let mut cmd = vec!["disable", "--now"];
            cmd.extend(LEGACY_SCRIPT_UNITS);
            systemctl(&cmd);
            changed = true;
        }
    }

    if UNIT_NAMES
        .iter()
        .any(|n| written_by_tiroir(&units.join(n), "Description=Tiroir - "))
    {
        // les liens d'activation pointent vers les anciens fichiers : on les retire d'abord
        systemctl(&["disable", "tiroir.path", "tiroir-demarrage.service"]);
        remove_user_units();
        changed = true;
    }

    if remove_local_install("tiroir", APP_ID) {
        changed = true;
    }
    changed
}

/// Au lancement de l'application installée par RPM : prépare la surveillance
/// pour cet utilisateur si ce n'est pas déjà fait (premier lancement, migration).
pub fn ensure_units() -> Result<bool, Error> {
    let migrated = migrate_from_rangeur();
    if !system_units_installed() {
        if migrated {
            apply_units(None)?;
        }
        return Ok(migrated);
    }
    let migrated = migrate_old_installs() || migrated;
    if migrated || !dropin_file().exists() {
        apply_units(None)?;
        return Ok(true);
    }
    Ok(false)
}

/// Coupe la surveillance et retire ce que Tiroir a écrit dans ~/.config/systemd/user.
/// Les règles et l'historique sont conservés.
pub fn remove_units() -> io::Result<()> {
    systemctl(&[
        "disable",
        "--now",
        "tiroir.path",
        "tiroir-demarrage.service",
    ]);
    remove_user_units();
    let dropin = dropin_file();
    if dropin.exists() {
        fs::remove_file(&dropin)?;
    }
    let _ = fs::remove_dir(dropin_dir());
    systemctl(&["daemon-reload"]);
    Ok(())
}

// ---------------------------------------------------------------------------

pub const USAGE: &str = "\
Tiroir - rangement automatique des fichiers.

Usage :
    tiroir               ouvre l'application
    tiroir --direct      rangement déclenché par la surveillance (avec délai)
    tiroir --demarrage   rangement à l'ouverture de session (toutes les règles)
    tiroir --manuel      rangement immédiat
    tiroir --appliquer   (ré)écrit les unités systemd selon la configuration
    tiroir --retirer     coupe la surveillance et retire les unités de l'utilisateur
                         (à lancer avant de désinstaller le paquet RPM)
";

/// Modes en ligne de commande. Renvoie None si l'argument n'en est pas un.
pub fn run_cli(mode: &str) -> Option<i32> {
    let result: Result<(), Error> = match mode {
        "--appliquer" => {
            migrate_from_rangeur();
            apply_units(None)
        }
        "--retirer" => remove_units().map_err(Error::from).map(|()| {
            println!("Surveillance coupée. Tes règles restent dans ~/.config/tiroir.");
        }),
        "--direct" | "--demarrage" | "--manuel" => {
            let m = match mode {
                "--direct" => Mode::Direct,
                "--demarrage" => Mode::Startup,
                _ => Mode::Manual,
            };
            process(m).map(|n| {
                if n > 0 {
                    println!("{n} fichier(s) traité(s).");
                }
            })
        }
        _ => return None,
    };
    Some(match result {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("Tiroir : {e}");
            1
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensions() {
        assert_eq!(
            normalize_extensions("PDF, .jpg  png;;.WebP"),
            ["pdf", "jpg", "png", "webp"]
        );
        assert!(normalize_extensions(" , . ").is_empty());
    }

    #[test]
    fn suffixes_like_pathlib() {
        assert_eq!(split_suffix("facture.pdf"), ("facture", ".pdf"));
        assert_eq!(split_suffix("a.tar.gz"), ("a.tar", ".gz"));
        assert_eq!(split_suffix("LISEZMOI"), ("LISEZMOI", ""));
        assert_eq!(split_suffix("bizarre."), ("bizarre.", ""));
    }

    #[test]
    fn python_json_separators() {
        let mut e = Entry::new();
        e.insert("date".into(), Value::from("2026-12-08T10:00:00"));
        e.insert("regle".into(), Value::from("Télé"));
        e.insert("corbeille".into(), Value::Bool(true));
        assert_eq!(
            py_json(&e),
            r#"{"date": "2026-12-08T10:00:00", "regle": "Télé", "corbeille": true}"#
        );
        assert_eq!(py_json(&vec!["a", "b"]), r#"["a", "b"]"#);
    }

    #[test]
    fn delay_like_python_int() {
        let mut c = Config {
            delai: Value::from(3.9),
            ..default_config()
        };
        assert_eq!(c.delay_secs(), 3);
        c.delai = Value::from(-2);
        assert_eq!(c.delay_secs(), 0);
        c.delai = Value::from("5");
        assert_eq!(c.delay_secs(), 5);
    }

    #[test]
    fn config_keeps_unknown_keys_and_order() {
        let text = r#"{"version": 1, "futur": {"x": 1}, "regles": [{"nom": "A", "extensions": ["pdf"], "couleur": "bleu"}]}"#;
        let cfg: Config = serde_json::from_str(text).unwrap();
        assert!(cfg.actif && cfg.corbeille);
        assert_eq!(cfg.conflit, CONFLICT_NUMBER);
        assert_eq!(cfg.regles[0].action, ACTION_MOVE);
        let out = serde_json::to_string(&cfg).unwrap();
        assert!(out.starts_with(r#"{"version":1,"actif":true,"delai":3,"conflit":"numeroter","corbeille":true,"dossiers":[],"regles":[{"nom":"A","active":true"#), "{out}");
        assert!(out.contains(r#""couleur":"bleu""#) && out.contains(r#""futur":{"x":1}"#));
    }
}
