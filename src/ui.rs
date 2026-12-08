// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Antoine

//! Interface GTK 4 / libadwaita. Elle ne fait qu'éditer la configuration et
//! (ré)écrire les unités systemd ; le rangement lui-même passe par le moteur.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use adw::prelude::*;
use gtk::{gio, glib};

use tiroir::engine::{self, Config, Entry, Rule};
use tiroir::update::{self, Release};

const CONFLICT_CHOICES: [(&str, &str); 3] = [
    (engine::CONFLICT_NUMBER, "Garder les deux (numéroter)"),
    (engine::CONFLICT_OVERWRITE, "Remplacer l'ancien"),
    (engine::CONFLICT_SKIP, "Laisser le nouveau en place"),
];
const ACTION_CHOICES: [(&str, &str); 2] = [
    (engine::ACTION_MOVE, "Déplacer vers un dossier"),
    (engine::ACTION_DELETE, "Supprimer"),
];
const WHEN_CHOICES: [(&str, &str); 2] = [
    (engine::WHEN_NOW, "Dès l'arrivée du fichier"),
    (engine::WHEN_STARTUP, "Seulement au démarrage"),
];

pub fn run(args: &[String]) -> glib::ExitCode {
    let app = adw::Application::builder()
        .application_id(engine::APP_ID)
        .build();
    app.connect_activate(|app| {
        if let Some(win) = app.active_window() {
            win.present();
            return;
        }
        match engine::load_config() {
            Ok(cfg) => MainWindow::build(app, cfg).window.present(),
            Err(e) => error_window(app, &e.to_string()).present(),
        }
    });
    app.run_with_args(args)
}

// ---------------------------------------------------------------------------
// Petites aides
// ---------------------------------------------------------------------------

fn combo(title: &str, choices: &[(&str, &str)], current: &str) -> adw::ComboRow {
    let labels: Vec<&str> = choices.iter().map(|(_, l)| *l).collect();
    let row = adw::ComboRow::builder().title(title).build();
    row.set_model(Some(&gtk::StringList::new(&labels)));
    let pos = choices.iter().position(|(k, _)| *k == current).unwrap_or(0);
    row.set_selected(pos as u32);
    row
}

fn choice(choices: &[(&'static str, &str)], row: &adw::ComboRow) -> &'static str {
    choices
        .get(row.selected() as usize)
        .unwrap_or(&choices[0])
        .0
}

fn icon_button(icon: &str, tooltip: &str, callback: impl Fn() + 'static) -> gtk::Button {
    let btn = gtk::Button::from_icon_name(icon);
    btn.set_tooltip_text(Some(tooltip));
    btn.add_css_class("flat");
    btn.set_valign(gtk::Align::Center);
    btn.connect_clicked(move |_| callback());
    btn
}

fn plain_row(title: &str, subtitle: &str) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.set_use_markup(false);
    row.set_title(title);
    row.set_subtitle(subtitle);
    row
}

fn toast(overlay: &adw::ToastOverlay, message: &str) {
    overlay.add_toast(adw::Toast::new(&glib::markup_escape_text(message)));
}

fn choose_folder(
    parent: &impl IsA<gtk::Window>,
    title: &str,
    initial: &str,
    callback: impl FnOnce(String) + 'static,
) {
    let dialog = gtk::FileDialog::builder().title(title).modal(true).build();
    if !initial.is_empty() && Path::new(initial).is_dir() {
        dialog.set_initial_folder(Some(&gio::File::for_path(initial)));
    }
    dialog.select_folder(Some(parent), gio::Cancellable::NONE, move |result| {
        // Err : annulé
        if let Some(path) = result.ok().and_then(|f| f.path()) {
            callback(path.to_string_lossy().into_owned());
        }
    });
}

pub fn describe(rule: &Rule) -> String {
    let mut parts = Vec::new();
    if !rule.extensions.is_empty() {
        parts.push(
            rule.extensions
                .iter()
                .map(|e| format!(".{e}"))
                .collect::<Vec<_>>()
                .join(", "),
        );
    }
    if !rule.prefixe.is_empty() {
        parts.push(format!("nom commençant par « {} »", rule.prefixe));
    }
    let what = if parts.is_empty() {
        "aucun critère".to_string()
    } else {
        parts.join(" et ")
    };
    let action = if rule.action == engine::ACTION_DELETE {
        "supprimer".to_string()
    } else if rule.destination.is_empty() {
        "→ (destination à choisir)".to_string()
    } else {
        format!("→ {}", engine::short(&rule.destination))
    };
    let when = if rule.quand == engine::WHEN_STARTUP {
        "au démarrage"
    } else {
        "dès l'arrivée"
    };
    let src = if rule.source.is_empty() {
        String::new()
    } else {
        format!(" · depuis {}", engine::short(&rule.source))
    };
    format!("{what} · {action} · {when}{src}")
}

fn history_date(date: &str) -> String {
    use chrono::{DateTime, NaiveDate, NaiveDateTime};
    for fmt in [
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%dT%H:%M:%S%.f",
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%dT%H:%M",
    ] {
        if let Ok(d) = NaiveDateTime::parse_from_str(date, fmt) {
            return d.format("%d/%m %H:%M").to_string();
        }
    }
    if let Ok(d) = DateTime::parse_from_rfc3339(date) {
        return d.format("%d/%m %H:%M").to_string();
    }
    if let Ok(d) = NaiveDate::parse_from_str(date, "%Y-%m-%d") {
        return d.format("%d/%m 00:00").to_string();
    }
    String::new()
}

fn error_window(app: &adw::Application, message: &str) -> adw::ApplicationWindow {
    let page = adw::StatusPage::builder()
        .icon_name("dialog-error-symbolic")
        .title("Configuration illisible")
        .description(glib::markup_escape_text(&format!(
            "{message}\n\nCorrige ou supprime ce fichier, puis relance Tiroir."
        )))
        .build();
    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    view.set_content(Some(&page));
    adw::ApplicationWindow::builder()
        .application(app)
        .title("Tiroir")
        .default_width(600)
        .default_height(400)
        .content(&view)
        .build()
}

// ---------------------------------------------------------------------------
// Fenêtre d'édition d'une règle
// ---------------------------------------------------------------------------

fn rule_dialog(
    parent: &adw::ApplicationWindow,
    rule: Rule,
    folders: &[String],
    on_save: impl Fn(Rule) + 'static,
) {
    let dialog = adw::Dialog::builder()
        .title("Règle")
        .content_width(540)
        .build();
    let toasts = adw::ToastOverlay::new();
    let view = adw::ToolbarView::new();
    let header = adw::HeaderBar::builder()
        .show_start_title_buttons(false)
        .show_end_title_buttons(false)
        .build();
    let cancel = gtk::Button::with_label("Annuler");
    let save = gtk::Button::with_label("Enregistrer");
    save.add_css_class("suggested-action");
    header.pack_start(&cancel);
    header.pack_end(&save);
    view.add_top_bar(&header);

    let page = adw::PreferencesPage::new();

    let g1 = adw::PreferencesGroup::builder().title("Règle").build();
    let name_row = adw::EntryRow::builder()
        .title("Nom")
        .text(rule.nom.as_str())
        .build();
    let active_row = adw::SwitchRow::builder()
        .title("Règle active")
        .active(rule.active)
        .build();
    g1.add(&name_row);
    g1.add(&active_row);
    page.add(&g1);

    let g2 = adw::PreferencesGroup::builder()
        .title("Quels fichiers")
        .description("Remplis au moins l'un des deux champs. Les majuscules ne comptent pas.")
        .build();
    let ext_row = adw::EntryRow::builder()
        .title("Extensions, séparées par des virgules (ex. : pdf, jpg)")
        .text(rule.extensions.join(", "))
        .build();
    let prefix_row = adw::EntryRow::builder()
        .title("Le nom commence par (facultatif)")
        .text(rule.prefixe.as_str())
        .build();
    let mut sources: Vec<String> = vec![String::new()];
    sources.extend(folders.iter().cloned());
    if !rule.source.is_empty() && !sources.contains(&rule.source) {
        sources.push(rule.source.clone());
    }
    let mut labels = vec!["Tous les dossiers surveillés".to_string()];
    labels.extend(sources[1..].iter().map(|s| engine::short(s)));
    let source_row = adw::ComboRow::builder().title("Dans le dossier").build();
    let label_refs: Vec<&str> = labels.iter().map(String::as_str).collect();
    source_row.set_model(Some(&gtk::StringList::new(&label_refs)));
    let current = sources.iter().position(|s| *s == rule.source).unwrap_or(0);
    source_row.set_selected(current as u32);
    g2.add(&ext_row);
    g2.add(&prefix_row);
    g2.add(&source_row);
    page.add(&g2);

    let g3 = adw::PreferencesGroup::builder().title("Que faire").build();
    let action_row = combo("Action", &ACTION_CHOICES, &rule.action);
    let when_row = combo("Quand", &WHEN_CHOICES, &rule.quand);
    let destination = Rc::new(RefCell::new(rule.destination.clone()));
    let dest_row = plain_row(
        "Dossier de destination",
        &if rule.destination.is_empty() {
            "Aucun dossier choisi".to_string()
        } else {
            engine::short(&rule.destination)
        },
    );
    {
        let (parent, destination, dest_row2) =
            (parent.clone(), destination.clone(), dest_row.clone());
        dest_row.add_suffix(&icon_button(
            "folder-open-symbolic",
            "Choisir le dossier",
            move || {
                let (destination, dest_row) = (destination.clone(), dest_row2.clone());
                let initial = destination.borrow().clone();
                choose_folder(&parent, "Dossier de destination", &initial, move |path| {
                    dest_row.set_subtitle(&engine::short(&path));
                    *destination.borrow_mut() = path;
                });
            },
        ));
    }
    g3.add(&action_row);
    g3.add(&when_row);
    g3.add(&dest_row);
    page.add(&g3);

    let update_visibility = {
        let (action_row, dest_row) = (action_row.clone(), dest_row.clone());
        move || dest_row.set_visible(choice(&ACTION_CHOICES, &action_row) == engine::ACTION_MOVE)
    };
    update_visibility();
    action_row.connect_selected_notify(move |_| update_visibility());

    toasts.set_child(Some(&page));
    view.set_content(Some(&toasts));
    dialog.set_child(Some(&view));

    {
        let dialog2 = dialog.clone();
        cancel.connect_clicked(move |_| {
            dialog2.close();
        });
    }
    let dialog2 = dialog.clone();
    save.connect_clicked(move |_| {
        let exts = engine::normalize_extensions(&ext_row.text());
        let prefix = prefix_row.text().trim().to_string();
        let action = choice(&ACTION_CHOICES, &action_row);
        if exts.is_empty() && prefix.is_empty() {
            toast(
                &toasts,
                "Indique au moins une extension ou un début de nom.",
            );
            return;
        }
        let dest = destination.borrow().clone();
        if action == engine::ACTION_MOVE && dest.is_empty() {
            toast(&toasts, "Choisis le dossier de destination.");
            return;
        }
        let name = name_row.text().trim().to_string();
        let mut saved = rule.clone();
        saved.nom = if name.is_empty() {
            "Règle sans nom".into()
        } else {
            name
        };
        saved.active = active_row.is_active();
        saved.extensions = exts;
        saved.prefixe = prefix;
        saved.source = sources
            .get(source_row.selected() as usize)
            .cloned()
            .unwrap_or_default();
        saved.action = action.into();
        saved.quand = choice(&WHEN_CHOICES, &when_row).into();
        saved.destination = if action == engine::ACTION_MOVE {
            dest
        } else {
            String::new()
        };
        on_save(saved);
        dialog2.close();
    });

    dialog.present(Some(parent));
}

// ---------------------------------------------------------------------------
// Fenêtre principale
// ---------------------------------------------------------------------------

struct MainWindow {
    window: adw::ApplicationWindow,
    toasts: adw::ToastOverlay,
    cfg: RefCell<Config>,
    sort_button: gtk::Button,
    active_row: adw::SwitchRow,
    delay_row: adw::SpinRow,
    conflict_row: adw::ComboRow,
    trash_row: adw::SwitchRow,
    g_folders: adw::PreferencesGroup,
    g_rules: adw::PreferencesGroup,
    g_history: adw::PreferencesGroup,
    rows_folders: RefCell<Vec<gtk::Widget>>,
    rows_rules: RefCell<Vec<gtk::Widget>>,
    rows_history: RefCell<Vec<gtk::Widget>>,
    /// Une seule écriture des unités systemd à la fois.
    apply_lock: Arc<Mutex<()>>,
    // --- mises à jour
    banner: adw::Banner,
    update_auto_row: adw::SwitchRow,
    update_row: adw::ActionRow,
    update_button: gtk::Button,
    release: RefCell<Option<Release>>,
    update_busy: std::cell::Cell<bool>,
}

type Win = Rc<MainWindow>;

impl MainWindow {
    fn build(app: &adw::Application, cfg: Config) -> Win {
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title("Tiroir")
            .default_width(760)
            .default_height(860)
            .build();
        let toasts = adw::ToastOverlay::new();
        let view = adw::ToolbarView::new();
        let header = adw::HeaderBar::new();
        let sort_button = gtk::Button::with_label("Ranger maintenant");
        sort_button.add_css_class("suggested-action");
        sort_button.set_tooltip_text(Some("Applique les règles « dès l'arrivée » tout de suite"));
        header.pack_end(&sort_button);
        view.add_top_bar(&header);
        let banner = adw::Banner::new("");
        banner.set_button_label(Some("Voir"));
        view.add_top_bar(&banner);

        let page = adw::PreferencesPage::new();

        // --- Réglages généraux
        let g = adw::PreferencesGroup::builder()
            .title("Rangement automatique")
            .build();
        let active_row = adw::SwitchRow::builder()
            .title("Rangement automatique")
            .subtitle("Range les fichiers dès leur arrivée, même quand Tiroir est fermé")
            .active(cfg.actif)
            .build();
        let delay_row = adw::SpinRow::with_range(0.0, 60.0, 1.0);
        delay_row.set_title("Délai avant rangement");
        delay_row.set_subtitle("En secondes, pour laisser le navigateur finir le téléchargement");
        delay_row.set_value(cfg.delay_secs() as f64);
        let conflict_row = combo(
            "Si un fichier du même nom existe déjà",
            &CONFLICT_CHOICES,
            &cfg.conflit,
        );
        // Le choix s'affiche sous le titre : à côté, il était coupé (« Garder les deux (numérot… »).
        conflict_row.set_use_subtitle(true);
        let trash_row = adw::SwitchRow::builder()
            .title("Supprimer vers la corbeille")
            .subtitle("Désactivé : la suppression est définitive")
            .active(cfg.corbeille)
            .build();
        g.add(&active_row);
        g.add(&delay_row);
        g.add(&conflict_row);
        g.add(&trash_row);
        page.add(&g);

        // --- Mises à jour
        let g_update = adw::PreferencesGroup::builder()
            .title("Mises à jour")
            .build();
        let update_auto_row = adw::SwitchRow::builder()
            .title("Rechercher les mises à jour au lancement")
            .subtitle("Demande à GitHub s'il existe une version plus récente. Rien n'est installé sans ton accord.")
            .active(cfg.maj_auto)
            .build();
        let update_row = plain_row(
            &format!(
                "Version installée : {}",
                update::display_version(update::CURRENT_VERSION)
            ),
            "",
        );
        let update_button = gtk::Button::with_label("Rechercher");
        update_button.set_valign(gtk::Align::Center);
        update_row.add_suffix(&update_button);
        g_update.add(&update_auto_row);
        g_update.add(&update_row);
        page.add(&g_update);

        // --- Dossiers surveillés
        let g_folders = adw::PreferencesGroup::builder()
            .title("Dossiers surveillés")
            .description(
                "Tiroir regarde les fichiers posés directement dans ces dossiers \
                 (pas dans leurs sous-dossiers).",
            )
            .build();
        page.add(&g_folders);

        // --- Règles
        let g_rules = adw::PreferencesGroup::builder()
            .title("Règles")
            .description(
                "Lues de haut en bas : la première règle qui correspond s'applique. \
                 Place les règles précises (début de nom) avant les règles générales.",
            )
            .build();
        page.add(&g_rules);

        // --- Historique
        let g_history = adw::PreferencesGroup::builder()
            .title("Derniers fichiers traités")
            .build();
        page.add(&g_history);

        toasts.set_child(Some(&page));
        view.set_content(Some(&toasts));
        window.set_content(Some(&view));

        let win = Rc::new(MainWindow {
            window,
            toasts,
            cfg: RefCell::new(cfg),
            sort_button,
            active_row,
            delay_row,
            conflict_row,
            trash_row,
            g_folders,
            g_rules,
            g_history,
            rows_folders: RefCell::new(vec![]),
            rows_rules: RefCell::new(vec![]),
            rows_history: RefCell::new(vec![]),
            apply_lock: Arc::new(Mutex::new(())),
            banner,
            update_auto_row,
            update_row,
            update_button,
            release: RefCell::new(None),
            update_busy: std::cell::Cell::new(false),
        });
        {
            let w = win.clone();
            win.banner.connect_button_clicked(move |_| w.show_release());
            let w = win.clone();
            win.update_button
                .connect_clicked(move |_| w.check_updates(true));
            let w = win.clone();
            win.update_auto_row.connect_active_notify(move |r| {
                w.cfg.borrow_mut().maj_auto = r.is_active();
                w.save(false);
            });
        }

        {
            let w = win.clone();
            win.g_folders.set_header_suffix(Some(&icon_button(
                "list-add-symbolic",
                "Ajouter un dossier",
                move || w.add_folder(),
            )));
            let w = win.clone();
            win.g_rules.set_header_suffix(Some(&icon_button(
                "list-add-symbolic",
                "Ajouter une règle",
                move || w.add_rule(),
            )));
            let w = win.clone();
            win.g_history.set_header_suffix(Some(&icon_button(
                "view-refresh-symbolic",
                "Actualiser",
                move || w.refresh_history(),
            )));
            let w = win.clone();
            win.sort_button.connect_clicked(move |_| w.sort_now());
            let w = win.clone();
            win.active_row
                .connect_active_notify(move |_| w.general_changed());
            let w = win.clone();
            win.delay_row
                .connect_value_notify(move |_| w.general_changed());
            let w = win.clone();
            win.conflict_row
                .connect_selected_notify(move |_| w.general_changed());
            let w = win.clone();
            win.trash_row
                .connect_active_notify(move |_| w.general_changed());
        }

        win.refresh_folders();
        win.refresh_rules();
        win.refresh_history();
        if win.cfg.borrow().maj_auto {
            win.check_updates(false);
        }

        // Installation par paquet RPM : met en place la surveillance pour cet
        // utilisateur au premier lancement (et reprend une ancienne installation).
        let lock = win.apply_lock.clone();
        let w = win.clone();
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(move || {
                let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
                engine::ensure_units().map_err(|e| e.to_string())
            })
            .await;
            w.report_units(result.map(|r| r.map(|_| ())));
        });
        win
    }

    // ----- mises à jour
    fn alert(&self, heading: &str, body: &str) {
        let dialog = adw::AlertDialog::new(Some(heading), Some(body));
        dialog.add_response("ok", "Compris");
        dialog.present(Some(&self.window));
    }

    /// Recherche une nouvelle version. En automatique (au lancement), rien ne
    /// s'affiche sauf si une version est disponible.
    fn check_updates(self: &Rc<Self>, manual: bool) {
        if self.update_busy.get() {
            return;
        }
        self.update_busy.set(true);
        self.update_button.set_sensitive(false);
        self.update_row.set_subtitle("Recherche en cours…");
        let w = self.clone();
        glib::spawn_future_local(async move {
            let result = update::check().await;
            w.update_busy.set(false);
            w.update_button.set_sensitive(true);
            match result {
                Ok(update::Check::Available(release)) => {
                    let v = release.version();
                    w.update_row
                        .set_subtitle(&format!("Version {v} disponible."));
                    w.banner.set_title(&format!("Tiroir {v} est disponible."));
                    w.banner.set_button_label(Some("Voir"));
                    w.banner.set_revealed(true);
                    *w.release.borrow_mut() = Some(release);
                    if manual {
                        w.show_release();
                    }
                }
                Ok(update::Check::UpToDate) => {
                    w.update_row.set_subtitle("Tiroir est à jour.");
                    if manual {
                        w.toast("Tiroir est à jour.");
                    }
                }
                Ok(update::Check::NoRelease) => {
                    w.update_row
                        .set_subtitle("Aucune version publiée sur GitHub pour l'instant.");
                }
                Err(e) => {
                    w.update_row.set_subtitle(&e);
                    if manual {
                        w.toast(&e);
                    }
                }
            }
        });
    }

    fn show_release(self: &Rc<Self>) {
        let Some(release) = self.release.borrow().clone() else {
            return;
        };
        let v = release.version();
        let notes = update::plain_notes(release.body.as_deref().unwrap_or(""), 500);
        let can_install = update::installed_by_rpm() && release.rpm_asset().is_some();
        let mut body = format!(
            "Version installée : {}\n\n{notes}",
            update::display_version(update::CURRENT_VERSION)
        );
        if !update::installed_by_rpm() {
            body.push_str(
                "\n\nTiroir n'a pas été installé par le paquet RPM : récupère la nouvelle \
                 version depuis sa page (ou relance install.sh après un git pull).",
            );
        } else if release.rpm_asset().is_none() {
            body.push_str("\n\nCette version ne contient pas de paquet RPM pour cette machine.");
        } else {
            body.push_str(
                "\n\nLe paquet sera téléchargé, vérifié (somme SHA-256) puis installé avec dnf ; \
                 ton mot de passe sera demandé.",
            );
        }
        let dialog =
            adw::AlertDialog::new(Some(&format!("Tiroir {v} est disponible")), Some(&body));
        dialog.add_response("later", "Plus tard");
        dialog.add_response("page", "Voir sur GitHub");
        if can_install {
            dialog.add_response("install", "Installer");
            dialog.set_response_appearance("install", adw::ResponseAppearance::Suggested);
            dialog.set_default_response(Some("install"));
        }
        dialog.set_close_response("later");
        let w = self.clone();
        dialog.connect_response(None, move |_, answer| match answer {
            "page" => {
                gtk::UriLauncher::new(&release.html_url).launch(
                    Some(&w.window),
                    gio::Cancellable::NONE,
                    |_| {},
                );
            }
            "install" => w.install_release(release.clone()),
            _ => {}
        });
        dialog.present(Some(&self.window));
    }

    fn install_release(self: &Rc<Self>, release: Release) {
        if self.update_busy.replace(true) {
            return;
        }
        let v = release.version();
        self.banner
            .set_title(&format!("Téléchargement de Tiroir {v}…"));
        self.banner.set_button_label(None);
        self.banner.set_revealed(true);
        self.update_button.set_sensitive(false);
        let w = self.clone();
        glib::spawn_future_local(async move {
            let result = async {
                let rpm = update::download(&release).await?;
                w.banner.set_title(&format!("Installation de Tiroir {v}…"));
                update::install(&rpm).await
            }
            .await;
            w.update_busy.set(false);
            w.update_button.set_sensitive(true);
            match result {
                Ok(()) => {
                    w.banner.set_revealed(false);
                    w.update_row
                        .set_subtitle(&format!("Tiroir {v} est installé."));
                    let dialog = adw::AlertDialog::new(
                        Some(&format!("Tiroir {v} est installé")),
                        Some("Relance Tiroir pour utiliser la nouvelle version. Le rangement automatique utilise déjà la nouvelle version."),
                    );
                    dialog.add_response("later", "Plus tard");
                    dialog.add_response("restart", "Relancer Tiroir");
                    dialog.set_response_appearance("restart", adw::ResponseAppearance::Suggested);
                    let w2 = w.clone();
                    dialog.connect_response(None, move |_, answer| {
                        if answer == "restart" {
                            w2.restart();
                        }
                    });
                    dialog.present(Some(&w.window));
                }
                Err(e) => {
                    w.banner.set_title(&format!("Tiroir {v} est disponible."));
                    w.banner.set_button_label(Some("Voir"));
                    w.alert("Mise à jour non installée", &e);
                }
            }
        });
    }

    /// Relance l'application : un petit shell attend que celle-ci soit fermée.
    fn restart(&self) {
        let spawned = gio::Subprocess::newv(
            &[
                std::ffi::OsStr::new("sh"),
                std::ffi::OsStr::new("-c"),
                std::ffi::OsStr::new("sleep 1; exec /usr/bin/tiroir"),
            ],
            gio::SubprocessFlags::NONE,
        );
        if spawned.is_ok() {
            if let Some(app) = self.window.application() {
                app.quit();
            }
        }
    }

    /// Signale un échec de systemctl dans une boîte de dialogue (le texte peut être long).
    fn report_units(&self, result: Result<Result<(), String>, Box<dyn std::any::Any + Send>>) {
        let message = match result {
            Ok(Ok(())) => return,
            Ok(Err(e)) => e,
            Err(_) => "La mise en place de la surveillance s'est arrêtée.".to_string(),
        };
        eprintln!("{message}");
        let dialog = adw::AlertDialog::new(
            Some("Rangement automatique indisponible"),
            Some(&format!(
                "{message}\n\nLes règles sont enregistrées, mais les fichiers ne seront pas \
                 rangés automatiquement. « Ranger maintenant » fonctionne toujours."
            )),
        );
        dialog.add_response("ok", "Compris");
        dialog.present(Some(&self.window));
    }

    // ----- utilitaires
    fn toast(&self, message: &str) {
        toast(&self.toasts, message);
    }

    fn clear(group: &adw::PreferencesGroup, rows: &RefCell<Vec<gtk::Widget>>) {
        for row in rows.borrow_mut().drain(..) {
            group.remove(&row);
        }
    }

    fn push(
        group: &adw::PreferencesGroup,
        rows: &RefCell<Vec<gtk::Widget>>,
        row: &impl IsA<gtk::Widget>,
    ) {
        group.add(row);
        rows.borrow_mut().push(row.clone().upcast());
    }

    fn save(self: &Rc<Self>, apply_units: bool) {
        let cfg = self.cfg.borrow().clone();
        if let Err(e) = engine::save_config(&cfg) {
            self.toast(&format!("Enregistrement impossible : {e}"));
            return;
        }
        if apply_units {
            let lock = self.apply_lock.clone();
            let w = self.clone();
            glib::spawn_future_local(async move {
                let result = gio::spawn_blocking(move || {
                    let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
                    engine::apply_units(Some(&cfg)).map_err(|e| e.to_string())
                })
                .await;
                w.report_units(result);
            });
        }
    }

    // ----- réglages généraux
    fn general_changed(self: &Rc<Self>) {
        let changed = {
            let mut cfg = self.cfg.borrow_mut();
            let was_active = cfg.actif;
            cfg.actif = self.active_row.is_active();
            cfg.delai = serde_json::Value::from(self.delay_row.value() as i64);
            cfg.conflit = choice(&CONFLICT_CHOICES, &self.conflict_row).into();
            cfg.corbeille = self.trash_row.is_active();
            was_active != cfg.actif
        };
        self.save(changed);
        if changed {
            self.toast(if self.cfg.borrow().actif {
                "Rangement automatique activé."
            } else {
                "Rangement automatique coupé."
            });
        }
    }

    // ----- dossiers
    fn refresh_folders(self: &Rc<Self>) {
        Self::clear(&self.g_folders, &self.rows_folders);
        let folders = self.cfg.borrow().dossiers.clone();
        if folders.is_empty() {
            let row = plain_row(
                "Aucun dossier surveillé",
                "Ajoute un dossier avec le bouton +",
            );
            Self::push(&self.g_folders, &self.rows_folders, &row);
        }
        for (i, folder) in folders.iter().enumerate() {
            let row = plain_row(&engine::short(folder), "");
            row.add_prefix(&gtk::Image::from_icon_name("folder-symbolic"));
            if !Path::new(folder).is_dir() {
                row.set_subtitle("Dossier introuvable");
            }
            let w = self.clone();
            row.add_suffix(&icon_button(
                "user-trash-symbolic",
                "Ne plus surveiller",
                move || w.remove_folder(i),
            ));
            Self::push(&self.g_folders, &self.rows_folders, &row);
        }
    }

    fn add_folder(self: &Rc<Self>) {
        let w = self.clone();
        let home = engine::home().to_string_lossy().into_owned();
        choose_folder(&self.window, "Dossier à surveiller", &home, move |path| {
            if w.cfg.borrow().dossiers.contains(&path) {
                w.toast("Ce dossier est déjà surveillé.");
                return;
            }
            w.cfg.borrow_mut().dossiers.push(path);
            w.save(true);
            w.refresh_folders();
        });
    }

    fn remove_folder(self: &Rc<Self>, index: usize) {
        let removed = {
            let mut cfg = self.cfg.borrow_mut();
            if index >= cfg.dossiers.len() {
                return;
            }
            cfg.dossiers.remove(index)
        };
        self.save(true);
        self.refresh_folders();
        self.toast(&format!(
            "{} n'est plus surveillé.",
            engine::short(&removed)
        ));
    }

    // ----- règles
    fn refresh_rules(self: &Rc<Self>) {
        Self::clear(&self.g_rules, &self.rows_rules);
        let rules = self.cfg.borrow().regles.clone();
        if rules.is_empty() {
            let row = plain_row("Aucune règle", "Ajoute une règle avec le bouton +");
            Self::push(&self.g_rules, &self.rows_rules, &row);
        }
        let n = rules.len();
        for (i, rule) in rules.iter().enumerate() {
            let row = plain_row(&rule.nom, &describe(rule));
            row.set_subtitle_lines(3);
            row.set_tooltip_text(Some("Cliquer pour modifier la règle"));
            row.set_activatable(true);
            let w = self.clone();
            row.connect_activated(move |_| w.edit_rule(i));

            let switch = gtk::Switch::builder()
                .active(rule.active)
                .valign(gtk::Align::Center)
                .build();
            switch.set_tooltip_text(Some("Activer ou désactiver la règle"));
            let w = self.clone();
            switch.connect_active_notify(move |s| w.toggle_rule(i, s.is_active()));
            row.add_prefix(&switch);

            let w = self.clone();
            let up = icon_button("go-up-symbolic", "Monter", move || w.move_rule(i, -1));
            up.set_sensitive(i > 0);
            let w = self.clone();
            let down = icon_button("go-down-symbolic", "Descendre", move || w.move_rule(i, 1));
            down.set_sensitive(i + 1 < n);
            row.add_suffix(&up);
            row.add_suffix(&down);
            let w = self.clone();
            row.add_suffix(&icon_button(
                "user-trash-symbolic",
                "Supprimer la règle",
                move || w.delete_rule(i),
            ));
            Self::push(&self.g_rules, &self.rows_rules, &row);
        }
    }

    fn toggle_rule(self: &Rc<Self>, index: usize, active: bool) {
        if let Some(r) = self.cfg.borrow_mut().regles.get_mut(index) {
            r.active = active;
        }
        self.save(false);
    }

    fn move_rule(self: &Rc<Self>, index: usize, delta: isize) {
        let moved = {
            let mut cfg = self.cfg.borrow_mut();
            let j = index as isize + delta;
            if j >= 0 && (j as usize) < cfg.regles.len() && index < cfg.regles.len() {
                cfg.regles.swap(index, j as usize);
                true
            } else {
                false
            }
        };
        if moved {
            self.save(false);
            self.refresh_rules();
        }
    }

    fn add_rule(self: &Rc<Self>) {
        let w = self.clone();
        let folders = self.cfg.borrow().dossiers.clone();
        rule_dialog(&self.window, Rule::default(), &folders, move |rule| {
            w.cfg.borrow_mut().regles.push(rule);
            w.save(false);
            w.refresh_rules();
        });
    }

    fn edit_rule(self: &Rc<Self>, index: usize) {
        let Some(rule) = self.cfg.borrow().regles.get(index).cloned() else {
            return;
        };
        let w = self.clone();
        let folders = self.cfg.borrow().dossiers.clone();
        rule_dialog(&self.window, rule, &folders, move |rule| {
            if let Some(r) = w.cfg.borrow_mut().regles.get_mut(index) {
                *r = rule;
            }
            w.save(false);
            w.refresh_rules();
        });
    }

    fn delete_rule(self: &Rc<Self>, index: usize) {
        let Some(name) = self.cfg.borrow().regles.get(index).map(|r| r.nom.clone()) else {
            return;
        };
        let dialog = adw::AlertDialog::new(
            Some(&format!("Supprimer la règle « {name} » ?")),
            Some("Les fichiers déjà rangés ne bougent pas."),
        );
        dialog.add_response("cancel", "Annuler");
        dialog.add_response("delete", "Supprimer");
        dialog.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("cancel"));
        dialog.set_close_response("cancel");
        let w = self.clone();
        dialog.connect_response(None, move |_, answer| {
            if answer == "delete" {
                {
                    let mut cfg = w.cfg.borrow_mut();
                    if index < cfg.regles.len() {
                        cfg.regles.remove(index);
                    }
                }
                w.save(false);
                w.refresh_rules();
            }
        });
        dialog.present(Some(&self.window));
    }

    // ----- rangement manuel
    fn sort_now(self: &Rc<Self>) {
        self.sort_button.set_sensitive(false);
        let w = self.clone();
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(|| engine::process(engine::Mode::Manual)).await;
            let msg = match result {
                Ok(Ok(0)) => "Rien à ranger.".to_string(),
                Ok(Ok(n)) => format!("{n} fichier(s) rangé(s)."),
                Ok(Err(e)) => format!("Erreur : {e}"),
                Err(_) => "Erreur : le rangement s'est arrêté.".to_string(),
            };
            w.sort_button.set_sensitive(true);
            w.toast(&msg);
            w.refresh_history();
        });
    }

    // ----- historique
    fn refresh_history(self: &Rc<Self>) {
        Self::clear(&self.g_history, &self.rows_history);
        let entries = engine::read_history(30);
        if entries.is_empty() {
            let row = plain_row("Aucun fichier traité pour l'instant", "");
            Self::push(&self.g_history, &self.rows_history, &row);
        }
        for entry in entries {
            let source = engine::entry_str(&entry, "source");
            let name = Path::new(source)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let when = history_date(engine::entry_str(&entry, "date"));
            let is_move = engine::entry_str(&entry, "action") == engine::ACTION_MOVE;
            let what = if engine::entry_str(&entry, "action") == engine::ACTION_DELETE {
                if engine::entry_bool(&entry, "corbeille") {
                    "mis à la corbeille"
                } else {
                    "supprimé"
                }
                .to_string()
            } else {
                let dest = Path::new(engine::entry_str(&entry, "destination"));
                let parent = dest.parent().map(|p| p.to_string_lossy().into_owned());
                format!(
                    "→ {}",
                    engine::short(parent.as_deref().filter(|p| !p.is_empty()).unwrap_or("."))
                )
            };
            let mut subtitle = format!("{when} · {} · {what}", engine::entry_str(&entry, "regle"));
            let undone = engine::entry_bool(&entry, "annule");
            if undone {
                subtitle.push_str(" · annulé");
            }
            let row = plain_row(&name, &subtitle);
            if is_move && !undone {
                let w = self.clone();
                row.add_suffix(&icon_button(
                    "edit-undo-symbolic",
                    "Remettre à sa place",
                    move || w.undo(entry.clone()),
                ));
            }
            Self::push(&self.g_history, &self.rows_history, &row);
        }
    }

    fn undo(self: &Rc<Self>, entry: Entry) {
        let w = self.clone();
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(move || engine::undo_move(&entry)).await;
            match result {
                Ok(Ok(msg)) => w.toast(&msg),
                Ok(Err(e)) => w.toast(&format!("Impossible d'annuler : {e}")),
                Err(_) => w.toast("Impossible d'annuler."),
            }
            w.refresh_history();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn description_of_rules() {
        let r = Rule {
            nom: "PDF".into(),
            extensions: vec!["pdf".into(), "ps".into()],
            prefixe: "CE3".into(),
            source: "/ailleurs/Téléchargements".into(),
            destination: "/ailleurs/PDF".into(),
            ..Rule::default()
        };
        assert_eq!(
            describe(&r),
            ".pdf, .ps et nom commençant par « CE3 » · → /ailleurs/PDF · dès l'arrivée · depuis /ailleurs/Téléchargements"
        );
        let r = Rule {
            action: engine::ACTION_DELETE.into(),
            quand: engine::WHEN_STARTUP.into(),
            ..Rule::default()
        };
        assert_eq!(describe(&r), "aucun critère · supprimer · au démarrage");
    }

    #[test]
    fn dates() {
        assert_eq!(history_date("2026-12-08T09:05:41"), "08/12 09:05");
        assert_eq!(history_date("2026-12-08T09:05:41.123456"), "08/12 09:05");
        assert_eq!(history_date("n'importe quoi"), "");
    }
}
