// Pas de console noire en plus de la fenêtre, en version finale.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    sidmail_lib::run()
}
