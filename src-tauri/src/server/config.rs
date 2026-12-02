//! Comptes et emplacements. Les mots de passe sont rangés dans le coffre du système
//! (Gestionnaire d'identification sous Windows, Trousseau sous macOS, Secret Service sous Linux) ;
//! en développement, MAIL_USER / MAIL_PASS (fichier .env indiqué par SIDMAIL_ENV) prennent le relais.

use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const KEYRING_SERVICE: &str = if cfg!(debug_assertions) { "SidMail-dev" } else { "SidMail" };

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Security {
    /// Connexion chiffrée dès le départ (993, 465).
    Tls,
    /// Connexion en clair puis passage au chiffrement (143, 587).
    Starttls,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Server {
    pub host: String,
    pub port: u16,
    pub security: Security,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: String,
    /// Adresse e-mail, utilisée comme expéditeur.
    pub user: String,
    /// Identifiant de connexion (souvent l'adresse elle-même).
    pub username: String,
    #[serde(default)]
    pub name: String,
    pub imap: Server,
    pub smtp: Server,
    /// Le client doit-il copier lui-même les envois dans « Envoyés » ? None : à découvrir au premier envoi.
    #[serde(default)]
    pub sent_copy: Option<bool>,
    /// Certificat auto-signé accepté (uniquement pour un pont local, type Proton Bridge).
    #[serde(default)]
    pub accept_invalid_certs: bool,
    #[serde(default)]
    pub provider: Option<String>,
    /// Connexion par le navigateur : "pass" contient alors le jeton de renouvellement.
    #[serde(default)]
    pub oauth: Option<super::oauth::Provider>,
    #[serde(skip)]
    pub pass: String,
}

/// Dossier des données de l'application, selon le système.
pub fn data_dir() -> PathBuf {
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    // Dossier imposé (tests automatiques, installations portables).
    if let Some(dir) = env("SIDMAIL_DATA_DIR") {
        let _ = std::fs::create_dir_all(&dir);
        return dir;
    }
    let base = if cfg!(windows) {
        env("APPDATA")
    } else if cfg!(target_os = "macos") {
        env("HOME").map(|h| h.join("Library/Application Support"))
    } else {
        env("XDG_DATA_HOME").or_else(|| env("HOME").map(|h| h.join(".local/share")))
    };
    // La version de développement a ses propres données, pour ne jamais toucher à l'app installée.
    let name = if cfg!(debug_assertions) { "SidMail-dev" } else { "SidMail" };
    let dir = base.unwrap_or_else(|| PathBuf::from(".")).join(name);
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn accounts_file() -> PathBuf {
    data_dir().join("accounts.json")
}

fn read_list() -> Vec<Account> {
    std::fs::read_to_string(accounts_file()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn write_list(list: &[Account]) -> Result<()> {
    let tmp = accounts_file().with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(list)?)?;
    std::fs::rename(tmp, accounts_file())?;
    Ok(())
}

fn keyring(id: &str) -> Result<keyring::Entry> {
    keyring::Entry::new(KEYRING_SERVICE, &format!("account:{id}")).map_err(|e| anyhow!("{} : {e}", crate::server::i18n::tr("Coffre du système indisponible", "System keychain unavailable")))
}

/// Compte de développement décrit par le fichier .env (jamais enregistré).
fn dev_account() -> Option<Account> {
    if let Ok(path) = std::env::var("SIDMAIL_ENV") {
        let _ = dotenvy::from_path(path);
    }
    let (user, pass) = (std::env::var("MAIL_USER").ok()?, std::env::var("MAIL_PASS").ok()?);
    let mut a = super::providers::preset_account(&user)?;
    a.id = "dev".into();
    a.pass = pass;
    a.name = std::env::var("MAIL_NAME").unwrap_or_default();
    Some(a)
}

/// Ancienne version (un seul compte Free, fichier "account") : conversion au nouveau format.
fn migrate_legacy() {
    let legacy = data_dir().join("account");
    let Ok(user) = std::fs::read_to_string(&legacy).map(|s| s.trim().to_string()) else { return };
    let Ok(pass) = keyring::Entry::new(KEYRING_SERVICE, &user).and_then(|e| e.get_password()) else { return };
    if let Some(mut a) = super::providers::preset_account(&user) {
        a.pass = pass;
        if save_account(&a).is_ok() {
            let _ = keyring::Entry::new(KEYRING_SERVICE, &user).and_then(|e| e.delete_credential());
            let _ = std::fs::remove_file(legacy);
        }
    }
}

/// Comptes enregistrés, avec leur mot de passe.
pub fn load_accounts() -> Vec<Account> {
    if let Some(dev) = dev_account() {
        return vec![dev];
    }
    migrate_legacy();
    read_list()
        .into_iter()
        .filter_map(|mut a| {
            a.pass = keyring(&a.id).ok()?.get_password().ok()?;
            Some(a)
        })
        .collect()
}

/// Ajoute ou remplace un compte (mot de passe dans le coffre, le reste dans accounts.json).
pub fn save_account(a: &Account) -> Result<()> {
    if a.id == "dev" {
        return Ok(());
    }
    keyring(&a.id)?.set_password(&a.pass).map_err(|e| anyhow!("{} : {e}", crate::server::i18n::tr("Impossible d'enregistrer le mot de passe", "Unable to store the password")))?;
    let mut list = read_list();
    list.retain(|x| x.id != a.id);
    list.push(a.clone());
    write_list(&list)
}

/// Met à jour les réglages découverts d'un compte (sans toucher au mot de passe).
pub fn update_meta(a: &Account) {
    let mut list = read_list();
    if let Some(x) = list.iter_mut().find(|x| x.id == a.id) {
        *x = a.clone();
        let _ = write_list(&list);
    }
}

pub fn remove_account(id: &str) -> Result<()> {
    if let Ok(e) = keyring(id) {
        let _ = e.delete_credential();
    }
    let mut list = read_list();
    list.retain(|x| x.id != id);
    write_list(&list)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ancienne version : fichier "account" + mot de passe rangé sous l'adresse. Conversion au nouveau format.
    #[test]
    fn migrates_legacy_single_account() {
        let dir = std::env::temp_dir().join(format!("sidmail-mig-{}", uuid::Uuid::new_v4()));
        std::env::set_var("SIDMAIL_DATA_DIR", &dir);
        std::env::remove_var("SIDMAIL_ENV");
        std::env::remove_var("MAIL_USER");
        let email = format!("migration-{}@free.fr", uuid::Uuid::new_v4().simple());
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("account"), &email).unwrap();
        // Sans coffre de mots de passe (machine d'intégration continue sous Linux), rien à vérifier.
        if let Err(e) = keyring::Entry::new(KEYRING_SERVICE, &email).unwrap().set_password("ancien-mdp") {
            eprintln!("test ignoré, coffre indisponible : {e}");
            return;
        }

        let accounts = load_accounts();
        assert_eq!(accounts.len(), 1);
        let a = &accounts[0];
        assert_eq!((a.user.as_str(), a.pass.as_str(), a.imap.host.as_str()), (email.as_str(), "ancien-mdp", "imap.free.fr"));
        assert_eq!(a.sent_copy, Some(true));
        assert!(!dir.join("account").exists(), "ancien fichier retiré");
        assert!(keyring::Entry::new(KEYRING_SERVICE, &email).unwrap().get_password().is_err(), "ancienne entrée retirée");

        remove_account(&a.id).unwrap();
        assert!(load_accounts().is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }
}
