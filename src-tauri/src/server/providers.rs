//! Fournisseurs de messagerie : réglages connus et détection automatique des serveurs.
//!
//! Ordre de détection : liste intégrée, base publique de Thunderbird (ISPDB), fichier de
//! configuration publié par le domaine, serveur de réception (MX) du domaine, noms habituels.

use super::config::{Account, Security, Server};
use regex::Regex;
use serde::Serialize;
use std::time::Duration;

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Auth {
    /// Mot de passe habituel du compte.
    Password,
    /// Mot de passe d'application à créer chez le fournisseur.
    AppPassword,
    /// Connexion par le navigateur (OAuth) obligatoire.
    OAuthMicrosoft,
}

pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    domains: &'static [&'static str],
    /// Suffixes de serveurs MX qui désignent ce fournisseur (domaines personnalisés).
    mx: &'static [&'static str],
    imap: (&'static str, u16, Security),
    smtp: (&'static str, u16, Security),
    pub sent_copy: Option<bool>,
    pub auth: Auth,
    pub help: Option<&'static str>,
    accept_invalid_certs: bool,
}

use Security::{Starttls as STARTTLS, Tls as TLS};

pub static PRESETS: &[Preset] = &[
    Preset { id: "free", name: "Free", domains: &["free.fr"], mx: &["free.fr"], imap: ("imap.free.fr", 993, TLS), smtp: ("smtp.free.fr", 465, TLS), sent_copy: Some(true), auth: Auth::Password, help: None, accept_invalid_certs: false },
    Preset { id: "gmail", name: "Gmail", domains: &["gmail.com", "googlemail.com"], mx: &["google.com", "googlemail.com"], imap: ("imap.gmail.com", 993, TLS), smtp: ("smtp.gmail.com", 465, TLS), sent_copy: Some(false), auth: Auth::AppPassword, help: Some("https://myaccount.google.com/apppasswords"), accept_invalid_certs: false },
    Preset { id: "outlook", name: "Outlook", domains: &["outlook.com", "outlook.fr", "hotmail.com", "hotmail.fr", "live.com", "live.fr", "msn.com"], mx: &["outlook.com", "protection.outlook.com"], imap: ("outlook.office365.com", 993, TLS), smtp: ("smtp-mail.outlook.com", 587, STARTTLS), sent_copy: Some(false), auth: Auth::OAuthMicrosoft, help: None, accept_invalid_certs: false },
    Preset { id: "yahoo", name: "Yahoo", domains: &["yahoo.com", "yahoo.fr", "ymail.com", "rocketmail.com"], mx: &["yahoodns.net"], imap: ("imap.mail.yahoo.com", 993, TLS), smtp: ("smtp.mail.yahoo.com", 465, TLS), sent_copy: None, auth: Auth::AppPassword, help: Some("https://login.yahoo.com/account/security/app-passwords"), accept_invalid_certs: false },
    Preset { id: "aol", name: "AOL", domains: &["aol.com", "aol.fr"], mx: &[], imap: ("imap.aol.com", 993, TLS), smtp: ("smtp.aol.com", 465, TLS), sent_copy: None, auth: Auth::AppPassword, help: Some("https://login.aol.com/account/security/app-passwords"), accept_invalid_certs: false },
    Preset { id: "icloud", name: "iCloud", domains: &["icloud.com", "me.com", "mac.com"], mx: &["icloud.com"], imap: ("imap.mail.me.com", 993, TLS), smtp: ("smtp.mail.me.com", 587, STARTTLS), sent_copy: None, auth: Auth::AppPassword, help: Some("https://account.apple.com/account/manage"), accept_invalid_certs: false },
    Preset { id: "orange", name: "Orange", domains: &["orange.fr", "wanadoo.fr"], mx: &["orange.fr"], imap: ("imap.orange.fr", 993, TLS), smtp: ("smtp.orange.fr", 465, TLS), sent_copy: Some(true), auth: Auth::Password, help: None, accept_invalid_certs: false },
    Preset { id: "sfr", name: "SFR", domains: &["sfr.fr", "neuf.fr", "cegetel.net", "club-internet.fr"], mx: &["sfr.fr"], imap: ("imap.sfr.fr", 993, TLS), smtp: ("smtp.sfr.fr", 465, TLS), sent_copy: Some(true), auth: Auth::Password, help: None, accept_invalid_certs: false },
    Preset { id: "laposte", name: "La Poste", domains: &["laposte.net"], mx: &["laposte.net"], imap: ("imap.laposte.net", 993, TLS), smtp: ("smtp.laposte.net", 465, TLS), sent_copy: Some(true), auth: Auth::Password, help: None, accept_invalid_certs: false },
    Preset { id: "gmx", name: "GMX", domains: &["gmx.fr", "gmx.com", "gmx.net", "gmx.de"], mx: &["gmx.net"], imap: ("imap.gmx.net", 993, TLS), smtp: ("mail.gmx.net", 465, TLS), sent_copy: None, auth: Auth::Password, help: None, accept_invalid_certs: false },
    Preset { id: "webde", name: "WEB.DE", domains: &["web.de"], mx: &["web.de"], imap: ("imap.web.de", 993, TLS), smtp: ("smtp.web.de", 587, STARTTLS), sent_copy: None, auth: Auth::Password, help: None, accept_invalid_certs: false },
    Preset { id: "fastmail", name: "Fastmail", domains: &["fastmail.com", "fastmail.fm"], mx: &["messagingengine.com"], imap: ("imap.fastmail.com", 993, TLS), smtp: ("smtp.fastmail.com", 465, TLS), sent_copy: None, auth: Auth::AppPassword, help: Some("https://app.fastmail.com/settings/security/apps"), accept_invalid_certs: false },
    Preset { id: "zoho", name: "Zoho", domains: &["zoho.com", "zohomail.com", "zohomail.eu"], mx: &["zoho.com", "zoho.eu"], imap: ("imap.zoho.eu", 993, TLS), smtp: ("smtp.zoho.eu", 465, TLS), sent_copy: None, auth: Auth::Password, help: None, accept_invalid_certs: false },
    Preset { id: "yandex", name: "Yandex", domains: &["yandex.com", "yandex.ru", "ya.ru"], mx: &["yandex.net", "yandex.ru"], imap: ("imap.yandex.com", 993, TLS), smtp: ("smtp.yandex.com", 465, TLS), sent_copy: None, auth: Auth::AppPassword, help: Some("https://id.yandex.com/security/app-passwords"), accept_invalid_certs: false },
    Preset { id: "infomaniak", name: "Infomaniak", domains: &["ik.me", "ikmail.com"], mx: &["infomaniak.ch"], imap: ("mail.infomaniak.com", 993, TLS), smtp: ("mail.infomaniak.com", 465, TLS), sent_copy: None, auth: Auth::Password, help: None, accept_invalid_certs: false },
    Preset { id: "proton", name: "Proton Mail (via Proton Bridge)", domains: &["proton.me", "protonmail.com", "protonmail.ch", "pm.me"], mx: &["protonmail.ch"], imap: ("127.0.0.1", 1143, STARTTLS), smtp: ("127.0.0.1", 1025, STARTTLS), sent_copy: Some(false), auth: Auth::AppPassword, help: Some("https://proton.me/mail/bridge"), accept_invalid_certs: true },
];

pub fn domain_of(email: &str) -> String {
    email.rsplit('@').next().unwrap_or("").trim().to_lowercase()
}

fn by_domain(domain: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.domains.contains(&domain))
}

pub fn by_id(id: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.id == id)
}

fn account_from(email: &str, p: &Preset) -> Account {
    let server = |(h, port, s): (&str, u16, Security)| Server { host: h.into(), port, security: s };
    Account {
        id: String::new(),
        user: email.to_string(),
        username: email.to_string(),
        name: String::new(),
        imap: server(p.imap),
        smtp: server(p.smtp),
        sent_copy: p.sent_copy,
        accept_invalid_certs: p.accept_invalid_certs,
        provider: Some(p.id.to_string()),
        oauth: None,
        pass: String::new(),
    }
}

/// Compte préréglé chez un fournisseur donné (connexion par navigateur, domaines personnalisés compris).
pub fn preset_account_for(email: &str, provider_id: &str) -> Option<Account> {
    by_id(provider_id).map(|p| account_from(email, p))
}

/// Compte préréglé si le domaine est connu (sans réseau).
pub fn preset_account(email: &str) -> Option<Account> {
    by_domain(&domain_of(email)).map(|p| account_from(email, p))
}

/// Résultat de la détection, renvoyé à l'écran de connexion.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Discovery {
    pub found: bool,
    pub source: &'static str,
    pub provider: Option<String>,
    pub provider_name: Option<String>,
    pub username: String,
    pub imap: Server,
    pub smtp: Server,
    pub auth: Auth,
    pub help: Option<String>,
    pub accept_invalid_certs: bool,
    /// Connexion par le navigateur proposée (si l'app est déclarée chez ce fournisseur).
    pub oauth: Option<super::oauth::Provider>,
}

fn from_account(a: Account, source: &'static str, p: Option<&Preset>) -> Discovery {
    Discovery {
        found: true,
        source,
        provider: p.map(|p| p.id.to_string()),
        provider_name: p.map(|p| p.name.to_string()),
        username: a.username,
        imap: a.imap,
        smtp: a.smtp,
        auth: p.map(|p| p.auth).unwrap_or(Auth::Password),
        help: p.and_then(|p| p.help).map(String::from),
        accept_invalid_certs: a.accept_invalid_certs,
        oauth: p.and_then(|p| match p.id {
            "outlook" => Some(super::oauth::Provider::Microsoft),
            "gmail" => Some(super::oauth::Provider::Google),
            _ => None,
        }).filter(|o| super::oauth::configured(*o)),
    }
}

pub async fn discover(email: &str) -> Discovery {
    let domain = domain_of(email);
    if let Some(p) = by_domain(&domain) {
        return from_account(account_from(email, p), "Fournisseur connu", Some(p));
    }
    let http = reqwest::Client::builder().timeout(Duration::from_secs(6)).build().ok();
    if let Some(http) = &http {
        for url in [
            format!("https://autoconfig.thunderbird.net/v1.1/{domain}"),
            format!("https://autoconfig.{domain}/mail/config-v1.1.xml?emailaddress={email}"),
            format!("https://{domain}/.well-known/autoconfig/mail/config-v1.1.xml"),
        ] {
            if let Some(a) = fetch_autoconfig(http, &url, email).await {
                return from_account(a, "Configuration publiée", None);
            }
        }
    }
    // Domaine personnalisé hébergé chez un grand fournisseur (Google Workspace, Microsoft 365…).
    if let Some(mx) = mx_host(&domain).await {
        if let Some(p) = PRESETS.iter().find(|p| p.mx.iter().any(|s| mx.ends_with(s))) {
            let mut a = account_from(email, p);
            a.username = email.to_string();
            return from_account(a, "Hébergeur du domaine", Some(p));
        }
        if let (Some(http), Some(base)) = (&http, registrable(&mx)) {
            if let Some(a) = fetch_autoconfig(http, &format!("https://autoconfig.thunderbird.net/v1.1/{base}"), email).await {
                return from_account(a, "Hébergeur du domaine", None);
            }
        }
    }
    // Derniers recours : noms habituels, vérifiés par une simple connexion.
    for (imap, smtp) in [(format!("imap.{domain}"), format!("smtp.{domain}")), (format!("mail.{domain}"), format!("mail.{domain}"))] {
        if reachable(&imap, 993).await {
            let smtp_server = if reachable(&smtp, 465).await {
                Server { host: smtp, port: 465, security: Security::Tls }
            } else {
                Server { host: smtp, port: 587, security: Security::Starttls }
            };
            let a = Account {
                id: String::new(), user: email.into(), username: email.into(), name: String::new(),
                imap: Server { host: imap, port: 993, security: Security::Tls }, smtp: smtp_server,
                sent_copy: None, accept_invalid_certs: false, provider: None, oauth: None, pass: String::new(),
            };
            return from_account(a, "Serveurs devinés", None);
        }
    }
    let mut d = from_account(
        Account {
            id: String::new(), user: email.into(), username: email.into(), name: String::new(),
            imap: Server { host: format!("imap.{domain}"), port: 993, security: Security::Tls },
            smtp: Server { host: format!("smtp.{domain}"), port: 465, security: Security::Tls },
            sent_copy: None, accept_invalid_certs: false, provider: None, oauth: None, pass: String::new(),
        },
        "À compléter",
        None,
    );
    d.found = false;
    d
}

async fn reachable(host: &str, port: u16) -> bool {
    matches!(tokio::time::timeout(Duration::from_secs(4), tokio::net::TcpStream::connect((host, port))).await, Ok(Ok(_)))
}

async fn mx_host(domain: &str) -> Option<String> {
    let resolver = hickory_resolver::TokioResolver::builder_tokio().ok()?.build();
    let lookup = tokio::time::timeout(Duration::from_secs(5), resolver.mx_lookup(domain)).await.ok()?.ok()?;
    lookup
        .iter()
        .min_by_key(|mx| mx.preference())
        .map(|mx| mx.exchange().to_utf8().trim_end_matches('.').to_lowercase())
}

/// "mx1.mail.ovh.net" -> "ovh.net" (approximation suffisante pour interroger la base Thunderbird).
fn registrable(host: &str) -> Option<String> {
    let parts: Vec<&str> = host.split('.').filter(|p| !p.is_empty()).collect();
    (parts.len() >= 2).then(|| parts[parts.len() - 2..].join("."))
}

async fn fetch_autoconfig(http: &reqwest::Client, url: &str, email: &str) -> Option<Account> {
    let res = http.get(url).send().await.ok()?;
    if !res.status().is_success() {
        return None;
    }
    parse_autoconfig(&res.text().await.ok()?, email)
}

/// Lecture du format "clientConfig" de Thunderbird (premier serveur IMAP et premier serveur SMTP).
pub fn parse_autoconfig(xml: &str, email: &str) -> Option<Account> {
    let block = |kind: &str, tag: &str| -> Option<String> {
        let re = Regex::new(&format!(r#"(?s)<{tag}[^>]*type="{kind}"[^>]*>(.*?)</{tag}>"#)).ok()?;
        re.captures(xml).map(|c| c[1].to_string())
    };
    let field = |b: &str, name: &str| -> Option<String> {
        Regex::new(&format!(r"<{name}>\s*([^<]*?)\s*</{name}>")).ok()?.captures(b).map(|c| c[1].to_string())
    };
    let local = email.split('@').next().unwrap_or("");
    let domain = domain_of(email);
    let expand = |s: String| s.replace("%EMAILADDRESS%", email).replace("%EMAILLOCALPART%", local).replace("%EMAILDOMAIN%", &domain);
    let server = |b: &str| -> Option<Server> {
        let security = match field(b, "socketType")?.to_uppercase().as_str() {
            "SSL" | "TLS" => Security::Tls,
            "STARTTLS" => Security::Starttls,
            _ => return None, // jamais de connexion en clair
        };
        Some(Server { host: expand(field(b, "hostname")?), port: field(b, "port")?.parse().ok()?, security })
    };
    let imap_block = block("imap", "incomingServer")?;
    let smtp_block = block("smtp", "outgoingServer")?;
    Some(Account {
        id: String::new(),
        user: email.into(),
        username: field(&imap_block, "username").map(expand).unwrap_or_else(|| email.into()),
        name: String::new(),
        imap: server(&imap_block)?,
        smtp: server(&smtp_block)?,
        sent_copy: None,
        accept_invalid_certs: false,
        provider: None,
        oauth: None,
        pass: String::new(),
    })
}

/// Message d'erreur de connexion adapté au fournisseur.
pub fn login_hint(provider: Option<&str>) -> Option<String> {
    let p = by_id(provider?)?;
    match p.auth {
        Auth::AppPassword => Some(format!(
            "{} {}{}",
            p.name,
            crate::server::i18n::tr("demande un mot de passe d'application, différent du mot de passe habituel", "requires an app password, different from your usual password"),
            p.help.map(|h| format!(" : {h}")).unwrap_or_default()
        )),
        Auth::OAuthMicrosoft => Some(format!("{} {}", p.name, crate::server::i18n::tr("exige la connexion par le navigateur (bouton « Se connecter avec Microsoft »).", "requires browser sign-in (“Sign in with Microsoft” button)."))),
        Auth::Password => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_and_autoconfig() {
        let a = preset_account("jean@gmail.com").unwrap();
        assert_eq!(a.imap.host, "imap.gmail.com");
        assert_eq!(a.sent_copy, Some(false));
        let xml = r#"<clientConfig><emailProvider id="x">
            <incomingServer type="pop3"><hostname>pop.x.fr</hostname><port>995</port><socketType>SSL</socketType></incomingServer>
            <incomingServer type="imap"><hostname>imap.x.fr</hostname><port>143</port><socketType>STARTTLS</socketType><username>%EMAILLOCALPART%</username></incomingServer>
            <outgoingServer type="smtp"><hostname>smtp.x.fr</hostname><port>587</port><socketType>STARTTLS</socketType></outgoingServer>
        </emailProvider></clientConfig>"#;
        let a = parse_autoconfig(xml, "jean@x.fr").unwrap();
        assert_eq!((a.imap.host.as_str(), a.imap.port, a.imap.security), ("imap.x.fr", 143, Security::Starttls));
        assert_eq!(a.username, "jean");
        assert_eq!(a.smtp.port, 587);
        let plain = xml.replace("STARTTLS", "plain");
        assert!(parse_autoconfig(&plain, "jean@x.fr").is_none(), "pas de connexion en clair");
        assert_eq!(registrable("mx1.mail.ovh.net").as_deref(), Some("ovh.net"));
    }
}
