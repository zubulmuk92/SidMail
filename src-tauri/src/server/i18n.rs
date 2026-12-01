//! Langue des messages du moteur (erreurs, notifications, menu de l'icône) : français ou anglais.

use std::sync::atomic::{AtomicBool, Ordering};

static ENGLISH: AtomicBool = AtomicBool::new(false);

/// Applique le réglage "system", "fr" ou "en".
pub fn set(language: &str) {
    let english = match language {
        "en" => true,
        "fr" => false,
        _ => sys_locale::get_locale().map(|l| !l.to_lowercase().starts_with("fr")).unwrap_or(false),
    };
    ENGLISH.store(english, Ordering::Relaxed);
}

pub fn english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

/// Texte dans la langue courante.
pub fn tr(fr: &'static str, en: &'static str) -> &'static str {
    if english() { en } else { fr }
}

/// Ponctuation : en français les deux-points sont précédés d'une espace, pas en anglais.
pub fn punct(message: String) -> String {
    if english() { message.replace(" : ", ": ") } else { message }
}
