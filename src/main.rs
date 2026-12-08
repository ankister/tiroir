// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Antoine

//! Tiroir : range automatiquement les fichiers qui arrivent dans des dossiers
//! surveillés. Un seul programme : sans option, il ouvre l'interface ; avec
//! --direct, --demarrage, --manuel, --appliquer ou --retirer, il fait le
//! travail du moteur sans charger l'interface (c'est ce qu'appelle systemd).

use tiroir::engine;
mod ui;

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if let Some(mode) = args.get(1) {
        if let Some(code) = engine::run_cli(mode) {
            return std::process::ExitCode::from(code as u8);
        }
        if mode == "--aide" {
            print!("{}", engine::USAGE);
            return std::process::ExitCode::SUCCESS;
        }
    }
    if ui::run(&args) == gtk::glib::ExitCode::SUCCESS {
        std::process::ExitCode::SUCCESS
    } else {
        std::process::ExitCode::FAILURE
    }
}
