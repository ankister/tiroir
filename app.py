#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Antoine
"""Tiroir - interface graphique (GTK4 / libadwaita)."""

import sys
import threading
from datetime import datetime
from pathlib import Path

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Adw", "1")
from gi.repository import Adw, Gio, GLib, Gtk  # noqa: E402

sys.path.insert(0, str(Path(__file__).resolve().parent))
import tiroir_engine as eng  # noqa: E402

HOME = str(Path.home())

CONFLICT_CHOICES = [
    (eng.CONFLICT_NUMBER, "Garder les deux (numéroter)"),
    (eng.CONFLICT_OVERWRITE, "Remplacer l'ancien"),
    (eng.CONFLICT_SKIP, "Laisser le nouveau en place"),
]
ACTION_CHOICES = [
    (eng.ACTION_MOVE, "Déplacer vers un dossier"),
    (eng.ACTION_DELETE, "Supprimer"),
]
WHEN_CHOICES = [
    (eng.WHEN_NOW, "Dès l'arrivée du fichier"),
    (eng.WHEN_STARTUP, "Seulement au démarrage"),
]


def short(path: str) -> str:
    """/home/antoine/Téléchargements -> ~/Téléchargements"""
    if path == HOME:
        return "~"
    if path.startswith(HOME + "/"):
        return "~" + path[len(HOME):]
    return path


def combo(title: str, choices: list, current: str) -> Adw.ComboRow:
    row = Adw.ComboRow(title=title)
    row.set_model(Gtk.StringList.new([label for _, label in choices]))
    keys = [k for k, _ in choices]
    row.set_selected(keys.index(current) if current in keys else 0)
    return row


def icon_button(icon: str, tooltip: str, callback, *args) -> Gtk.Button:
    btn = Gtk.Button.new_from_icon_name(icon)
    btn.set_tooltip_text(tooltip)
    btn.add_css_class("flat")
    btn.set_valign(Gtk.Align.CENTER)
    btn.connect("clicked", lambda _b: callback(*args))
    return btn


def choose_folder(window: Gtk.Window, title: str, callback, initial: str = "") -> None:
    dialog = Gtk.FileDialog(title=title, modal=True)
    if initial and Path(initial).is_dir():
        dialog.set_initial_folder(Gio.File.new_for_path(initial))

    def done(dlg, result):
        try:
            folder = dlg.select_folder_finish(result)
        except GLib.Error:
            return                                  # annulé
        if folder and folder.get_path():
            callback(folder.get_path())

    dialog.select_folder(window, None, done)


def describe(rule: dict) -> str:
    parts = []
    if rule.get("extensions"):
        parts.append(", ".join("." + e for e in rule["extensions"]))
    if rule.get("prefixe"):
        parts.append(f"nom commençant par « {rule['prefixe']} »")
    what = " et ".join(parts) or "aucun critère"
    if rule.get("action") == eng.ACTION_DELETE:
        action = "supprimer"
    else:
        action = "→ " + short(rule.get("destination", "") or "(destination à choisir)")
    when = "au démarrage" if rule.get("quand") == eng.WHEN_STARTUP else "dès l'arrivée"
    src = f" · depuis {short(rule['source'])}" if rule.get("source") else ""
    return f"{what} · {action} · {when}{src}"


# ---------------------------------------------------------------------------
# Fenêtre d'édition d'une règle
# ---------------------------------------------------------------------------

class RuleDialog(Adw.Dialog):
    def __init__(self, window, rule: dict, folders: list, on_save):
        super().__init__(title="Règle", content_width=540, content_height=680)
        self.window = window
        self.rule = dict(rule)
        self.on_save = on_save
        self.destination = rule.get("destination", "")

        self.toasts = Adw.ToastOverlay()
        view = Adw.ToolbarView()
        header = Adw.HeaderBar(show_start_title_buttons=False, show_end_title_buttons=False)
        cancel = Gtk.Button(label="Annuler")
        cancel.connect("clicked", lambda _b: self.close())
        save = Gtk.Button(label="Enregistrer")
        save.add_css_class("suggested-action")
        save.connect("clicked", self._save)
        header.pack_start(cancel)
        header.pack_end(save)
        view.add_top_bar(header)

        page = Adw.PreferencesPage()

        g1 = Adw.PreferencesGroup(title="Règle")
        self.name_row = Adw.EntryRow(title="Nom")
        self.name_row.set_text(rule.get("nom", ""))
        self.active_row = Adw.SwitchRow(title="Règle active")
        self.active_row.set_active(rule.get("active", True))
        g1.add(self.name_row)
        g1.add(self.active_row)
        page.add(g1)

        g2 = Adw.PreferencesGroup(
            title="Quels fichiers",
            description="Remplis au moins l'un des deux champs. "
                        "Les majuscules ne comptent pas.")
        self.ext_row = Adw.EntryRow(title="Extensions, séparées par des virgules (ex. : pdf, jpg)")
        self.ext_row.set_text(", ".join(rule.get("extensions", [])))
        self.prefix_row = Adw.EntryRow(title="Le nom commence par (facultatif)")
        self.prefix_row.set_text(rule.get("prefixe", ""))
        self.sources = [""] + list(folders)
        if rule.get("source") and rule["source"] not in self.sources:
            self.sources.append(rule["source"])
        self.source_row = Adw.ComboRow(title="Dans le dossier")
        self.source_row.set_model(Gtk.StringList.new(
            ["Tous les dossiers surveillés"] + [short(s) for s in self.sources[1:]]))
        self.source_row.set_selected(self.sources.index(rule.get("source", "")))
        g2.add(self.ext_row)
        g2.add(self.prefix_row)
        g2.add(self.source_row)
        page.add(g2)

        g3 = Adw.PreferencesGroup(title="Que faire")
        self.action_row = combo("Action", ACTION_CHOICES, rule.get("action", eng.ACTION_MOVE))
        self.when_row = combo("Quand", WHEN_CHOICES, rule.get("quand", eng.WHEN_NOW))
        self.dest_row = Adw.ActionRow(title="Dossier de destination")
        self.dest_row.set_use_markup(False)
        self.dest_row.set_subtitle(short(self.destination) or "Aucun dossier choisi")
        self.dest_row.add_suffix(icon_button("folder-open-symbolic", "Choisir le dossier",
                                             self._pick_destination))
        g3.add(self.action_row)
        g3.add(self.when_row)
        g3.add(self.dest_row)
        page.add(g3)

        self.action_row.connect("notify::selected", lambda *_: self._update_visibility())
        self._update_visibility()

        self.toasts.set_child(page)
        view.set_content(self.toasts)
        self.set_child(view)

    def _update_visibility(self):
        is_move = ACTION_CHOICES[self.action_row.get_selected()][0] == eng.ACTION_MOVE
        self.dest_row.set_visible(is_move)

    def _pick_destination(self):
        def chosen(path):
            self.destination = path
            self.dest_row.set_subtitle(short(path))
        choose_folder(self.window, "Dossier de destination", chosen, self.destination)

    def _error(self, message):
        self.toasts.add_toast(Adw.Toast.new(GLib.markup_escape_text(message)))

    def _save(self, _button):
        exts = eng.normalize_extensions(self.ext_row.get_text())
        prefix = self.prefix_row.get_text().strip()
        action = ACTION_CHOICES[self.action_row.get_selected()][0]
        if not exts and not prefix:
            self._error("Indique au moins une extension ou un début de nom.")
            return
        if action == eng.ACTION_MOVE and not self.destination:
            self._error("Choisis le dossier de destination.")
            return
        self.rule.update({
            "nom": self.name_row.get_text().strip() or "Règle sans nom",
            "active": self.active_row.get_active(),
            "extensions": exts,
            "prefixe": prefix,
            "source": self.sources[self.source_row.get_selected()],
            "action": action,
            "quand": WHEN_CHOICES[self.when_row.get_selected()][0],
            "destination": self.destination if action == eng.ACTION_MOVE else "",
        })
        self.on_save(self.rule)
        self.close()


# ---------------------------------------------------------------------------
# Fenêtre principale
# ---------------------------------------------------------------------------

class MainWindow(Adw.ApplicationWindow):
    def __init__(self, app):
        super().__init__(application=app, title="Tiroir",
                         default_width=760, default_height=860)
        self.cfg = eng.load_config()
        self._apply_lock = threading.Lock()
        self._rows = {"folders": [], "rules": [], "history": []}

        self.toasts = Adw.ToastOverlay()
        view = Adw.ToolbarView()
        header = Adw.HeaderBar()
        sort_now = Gtk.Button(label="Ranger maintenant")
        sort_now.add_css_class("suggested-action")
        sort_now.set_tooltip_text("Applique les règles « dès l'arrivée » tout de suite")
        sort_now.connect("clicked", self._sort_now)
        header.pack_end(sort_now)
        self.sort_button = sort_now
        view.add_top_bar(header)

        page = Adw.PreferencesPage()

        # --- Réglages généraux
        g = Adw.PreferencesGroup(title="Rangement automatique")
        self.active_row = Adw.SwitchRow(
            title="Rangement automatique",
            subtitle="Range les fichiers dès leur arrivée, même quand Tiroir est fermé")
        self.active_row.set_active(self.cfg.get("actif", True))
        self.delay_row = Adw.SpinRow.new_with_range(0, 60, 1)
        self.delay_row.set_title("Délai avant rangement")
        self.delay_row.set_subtitle("En secondes, pour laisser le navigateur finir le téléchargement")
        self.delay_row.set_value(self.cfg.get("delai", 3))
        self.conflict_row = combo("Si un fichier du même nom existe déjà",
                                  CONFLICT_CHOICES, self.cfg.get("conflit", eng.CONFLICT_NUMBER))
        self.trash_row = Adw.SwitchRow(
            title="Supprimer vers la corbeille",
            subtitle="Désactivé : la suppression est définitive")
        self.trash_row.set_active(self.cfg.get("corbeille", True))
        for row in (self.active_row, self.delay_row, self.conflict_row, self.trash_row):
            g.add(row)
        page.add(g)

        self.active_row.connect("notify::active", self._general_changed)
        self.delay_row.connect("notify::value", self._general_changed)
        self.conflict_row.connect("notify::selected", self._general_changed)
        self.trash_row.connect("notify::active", self._general_changed)

        # --- Dossiers surveillés
        self.g_folders = Adw.PreferencesGroup(
            title="Dossiers surveillés",
            description="Tiroir regarde les fichiers posés directement dans ces dossiers "
                        "(pas dans leurs sous-dossiers).")
        self.g_folders.set_header_suffix(
            icon_button("list-add-symbolic", "Ajouter un dossier", self._add_folder))
        page.add(self.g_folders)

        # --- Règles
        self.g_rules = Adw.PreferencesGroup(
            title="Règles",
            description="Lues de haut en bas : la première règle qui correspond s'applique. "
                        "Place les règles précises (début de nom) avant les règles générales.")
        self.g_rules.set_header_suffix(
            icon_button("list-add-symbolic", "Ajouter une règle", self._add_rule))
        page.add(self.g_rules)

        # --- Historique
        self.g_history = Adw.PreferencesGroup(title="Derniers fichiers traités")
        self.g_history.set_header_suffix(
            icon_button("view-refresh-symbolic", "Actualiser", self._refresh_history))
        page.add(self.g_history)

        self.toasts.set_child(page)
        view.set_content(self.toasts)
        self.set_content(view)

        self._refresh_folders()
        self._refresh_rules()
        self._refresh_history()

        # Installation par paquet RPM : met en place la surveillance pour cet
        # utilisateur au premier lancement (et reprend une ancienne installation).
        threading.Thread(target=self._ensure_units, daemon=True).start()

    def _ensure_units(self):
        with self._apply_lock:
            try:
                eng.ensure_units()
            except OSError as e:
                print(f"Mise en place de la surveillance impossible : {e}", file=sys.stderr)

    # ----- utilitaires
    def toast(self, message):
        self.toasts.add_toast(Adw.Toast.new(GLib.markup_escape_text(message)))

    def _clear(self, key, group):
        for row in self._rows[key]:
            group.remove(row)
        self._rows[key] = []

    def save(self, apply_units=False):
        eng.save_config(self.cfg)
        if apply_units:
            cfg = dict(self.cfg)

            def worker():
                with self._apply_lock:
                    eng.apply_units(cfg)
            threading.Thread(target=worker, daemon=True).start()

    # ----- réglages généraux
    def _general_changed(self, *_):
        was_active = self.cfg.get("actif", True)
        self.cfg["actif"] = self.active_row.get_active()
        self.cfg["delai"] = int(self.delay_row.get_value())
        self.cfg["conflit"] = CONFLICT_CHOICES[self.conflict_row.get_selected()][0]
        self.cfg["corbeille"] = self.trash_row.get_active()
        self.save(apply_units=was_active != self.cfg["actif"])
        if was_active != self.cfg["actif"]:
            self.toast("Rangement automatique activé." if self.cfg["actif"]
                       else "Rangement automatique coupé.")

    # ----- dossiers
    def _refresh_folders(self):
        self._clear("folders", self.g_folders)
        if not self.cfg["dossiers"]:
            row = Adw.ActionRow(title="Aucun dossier surveillé",
                                subtitle="Ajoute un dossier avec le bouton +")
            self.g_folders.add(row)
            self._rows["folders"].append(row)
        for i, folder in enumerate(self.cfg["dossiers"]):
            row = Adw.ActionRow(title=short(folder))
            row.set_use_markup(False)
            row.add_prefix(Gtk.Image.new_from_icon_name("folder-symbolic"))
            if not Path(folder).is_dir():
                row.set_subtitle("Dossier introuvable")
            row.add_suffix(icon_button("user-trash-symbolic", "Ne plus surveiller",
                                       self._remove_folder, i))
            self.g_folders.add(row)
            self._rows["folders"].append(row)

    def _add_folder(self):
        def chosen(path):
            if path in self.cfg["dossiers"]:
                self.toast("Ce dossier est déjà surveillé.")
                return
            self.cfg["dossiers"].append(path)
            self.save(apply_units=True)
            self._refresh_folders()
        choose_folder(self, "Dossier à surveiller", chosen, HOME)

    def _remove_folder(self, index):
        removed = self.cfg["dossiers"].pop(index)
        self.save(apply_units=True)
        self._refresh_folders()
        self.toast(f"{short(removed)} n'est plus surveillé.")

    # ----- règles
    def _refresh_rules(self):
        self._clear("rules", self.g_rules)
        rules = self.cfg["regles"]
        if not rules:
            row = Adw.ActionRow(title="Aucune règle", subtitle="Ajoute une règle avec le bouton +")
            self.g_rules.add(row)
            self._rows["rules"].append(row)
        for i, rule in enumerate(rules):
            row = Adw.ActionRow(title=rule["nom"], subtitle=describe(rule))
            row.set_use_markup(False)
            row.set_subtitle_lines(3)
            row.set_tooltip_text("Cliquer pour modifier la règle")
            row.set_activatable(True)
            row.connect("activated", lambda _r, idx=i: self._edit_rule(idx))

            switch = Gtk.Switch(active=rule.get("active", True), valign=Gtk.Align.CENTER)
            switch.set_tooltip_text("Activer ou désactiver la règle")
            switch.connect("notify::active", self._toggle_rule, i)
            row.add_prefix(switch)

            up = icon_button("go-up-symbolic", "Monter", self._move_rule, i, -1)
            up.set_sensitive(i > 0)
            down = icon_button("go-down-symbolic", "Descendre", self._move_rule, i, 1)
            down.set_sensitive(i < len(rules) - 1)
            row.add_suffix(up)
            row.add_suffix(down)
            row.add_suffix(icon_button("user-trash-symbolic", "Supprimer la règle",
                                       self._delete_rule, i))
            self.g_rules.add(row)
            self._rows["rules"].append(row)

    def _toggle_rule(self, switch, _pspec, index):
        self.cfg["regles"][index]["active"] = switch.get_active()
        self.save()

    def _move_rule(self, index, delta):
        rules = self.cfg["regles"]
        j = index + delta
        if 0 <= j < len(rules):
            rules[index], rules[j] = rules[j], rules[index]
            self.save()
            self._refresh_rules()

    def _add_rule(self):
        def saved(rule):
            self.cfg["regles"].append(rule)
            self.save()
            self._refresh_rules()
        RuleDialog(self, eng.new_rule(), self.cfg["dossiers"], saved).present(self)

    def _edit_rule(self, index):
        def saved(rule):
            self.cfg["regles"][index] = rule
            self.save()
            self._refresh_rules()
        RuleDialog(self, self.cfg["regles"][index], self.cfg["dossiers"], saved).present(self)

    def _delete_rule(self, index):
        rule = self.cfg["regles"][index]
        dialog = Adw.AlertDialog.new(f"Supprimer la règle « {rule['nom']} » ?",
                                     "Les fichiers déjà rangés ne bougent pas.")
        dialog.add_response("cancel", "Annuler")
        dialog.add_response("delete", "Supprimer")
        dialog.set_response_appearance("delete", Adw.ResponseAppearance.DESTRUCTIVE)
        dialog.set_default_response("cancel")
        dialog.set_close_response("cancel")

        def response(_d, answer):
            if answer == "delete":
                del self.cfg["regles"][index]
                self.save()
                self._refresh_rules()
        dialog.connect("response", response)
        dialog.present(self)

    # ----- rangement manuel
    def _sort_now(self, _button):
        self.sort_button.set_sensitive(False)

        def worker():
            try:
                n = eng.process("--manuel")
                msg = f"{n} fichier(s) rangé(s)." if n else "Rien à ranger."
            except Exception as e:  # noqa: BLE001
                msg = f"Erreur : {e}"
            GLib.idle_add(self._sort_done, msg)
        threading.Thread(target=worker, daemon=True).start()

    def _sort_done(self, msg):
        self.sort_button.set_sensitive(True)
        self.toast(msg)
        self._refresh_history()
        return False

    # ----- historique
    def _refresh_history(self):
        self._clear("history", self.g_history)
        entries = eng.read_history(30)
        if not entries:
            row = Adw.ActionRow(title="Aucun fichier traité pour l'instant")
            self.g_history.add(row)
            self._rows["history"].append(row)
        for entry in entries:
            name = Path(entry.get("source", "")).name
            try:
                when = datetime.fromisoformat(entry["date"]).strftime("%d/%m %H:%M")
            except (KeyError, ValueError):
                when = ""
            if entry.get("action") == eng.ACTION_DELETE:
                what = "mis à la corbeille" if entry.get("corbeille") else "supprimé"
            else:
                what = "→ " + short(str(Path(entry.get("destination", "")).parent))
            subtitle = f"{when} · {entry.get('regle', '')} · {what}"
            if entry.get("annule"):
                subtitle += " · annulé"
            row = Adw.ActionRow(title=name, subtitle=subtitle)
            row.set_use_markup(False)
            if entry.get("action") == eng.ACTION_MOVE and not entry.get("annule"):
                row.add_suffix(icon_button("edit-undo-symbolic", "Remettre à sa place",
                                           self._undo, entry))
            self.g_history.add(row)
            self._rows["history"].append(row)

    def _undo(self, entry):
        try:
            self.toast(eng.undo_move(entry))
        except OSError as e:
            self.toast(f"Impossible d'annuler : {e}")
        self._refresh_history()


class TiroirApp(Adw.Application):
    def __init__(self):
        super().__init__(application_id=eng.APP_ID,
                         flags=Gio.ApplicationFlags.DEFAULT_FLAGS)

    def do_activate(self):
        win = self.props.active_window or MainWindow(self)
        win.present()


if __name__ == "__main__":
    sys.exit(TiroirApp().run(sys.argv))
