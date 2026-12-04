//! Connexion IMAP : une session "opérations" partagée (sérialisée par un verrou, comme le serveur Node)
//! et une session dédiée à la surveillance temps réel (IDLE sur la boîte de réception).

use super::config::{Account, Security};
use anyhow::{anyhow, Result};
use async_imap::types::{Fetch, NameAttribute};
use futures::TryStreamExt;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tokio::net::TcpStream;
use tokio::sync::{broadcast, Mutex, RwLock};

pub type Stream = tokio_native_tls::TlsStream<TcpStream>;
pub type Session = async_imap::Session<Stream>;

/// Connecteur TLS. Certificat invalide accepté seulement si le compte le demande (pont local).
pub fn tls_connector(accept_invalid: bool) -> Result<tokio_native_tls::TlsConnector> {
    let mut b = tokio_native_tls::native_tls::TlsConnector::builder();
    if accept_invalid {
        b.danger_accept_invalid_certs(true).danger_accept_invalid_hostnames(true);
    }
    Ok(tokio_native_tls::TlsConnector::from(b.build()?))
}

/// Erreur de connexion distinguée selon l'étape, pour un message clair à l'écran.
#[derive(Debug)]
pub enum ConnectError {
    Unreachable(String),
    Tls(String),
    Auth(String),
}

impl std::fmt::Display for ConnectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ConnectError::Unreachable(e) => write!(f, "{} : {e}", crate::server::i18n::tr("Serveur IMAP injoignable", "IMAP server unreachable")),
            ConnectError::Tls(e) => write!(f, "{} : {e}", crate::server::i18n::tr("Connexion chiffrée impossible avec le serveur IMAP", "Unable to establish an encrypted connection with the IMAP server")),
            ConnectError::Auth(e) => write!(f, "{} : {e}", crate::server::i18n::tr("Identifiants refusés par le serveur", "The server rejected the credentials")),
        }
    }
}

impl std::error::Error for ConnectError {}

pub async fn connect(account: &Account) -> Result<Session> {
    let s = &account.imap;
    let tcp = tokio::time::timeout(Duration::from_secs(15), TcpStream::connect((s.host.as_str(), s.port)))
        .await
        .map_err(|_| ConnectError::Unreachable(format!("{}:{} {}", s.host, s.port, crate::server::i18n::tr("ne répond pas", "is not responding"))))?
        .map_err(|e| ConnectError::Unreachable(format!("{}:{} : {e}", s.host, s.port)))?;
    let tls = tls_connector(account.accept_invalid_certs)?;
    let stream = match s.security {
        Security::Tls => tls.connect(&s.host, tcp).await.map_err(|e| ConnectError::Tls(e.to_string()))?,
        Security::Starttls => {
            let mut plain = async_imap::Client::new(tcp);
            plain.read_response().await?.ok_or_else(|| anyhow!(crate::server::i18n::tr("Pas de réponse du serveur IMAP", "No response from the IMAP server")))?;
            plain.run_command_and_check_ok("STARTTLS", None).await.map_err(|e| {
                ConnectError::Tls(format!("{} {} ({}) : {e}", crate::server::i18n::tr("ce serveur ne propose pas STARTTLS sur le port", "this server does not offer STARTTLS on port"), s.port, crate::server::i18n::tr("essaie SSL/TLS, port 993", "try SSL/TLS, port 993")))
            })?;
            tls.connect(&s.host, plain.into_inner()).await.map_err(|e| ConnectError::Tls(e.to_string()))?
        }
    };
    let mut client = async_imap::Client::new(stream);
    if s.security == Security::Tls {
        client.read_response().await?.ok_or_else(|| anyhow!(crate::server::i18n::tr("Pas de réponse du serveur IMAP", "No response from the IMAP server")))?;
    }
    let session = match account.oauth {
        Some(provider) => {
            let token = oauth_token(account, provider).await?;
            client
                .authenticate("XOAUTH2", super::oauth::XOAuth2 { user: account.username.clone(), token })
                .await
                .map_err(|(e, _)| ConnectError::Auth(e.to_string()))?
        }
        None => client.login(&account.username, &account.pass).await.map_err(|(e, _)| ConnectError::Auth(e.to_string()))?,
    };
    Ok(session)
}

/// Jeton d'accès OAuth du compte ; enregistre le nouveau jeton de renouvellement s'il a changé.
pub async fn oauth_token(account: &Account, provider: super::oauth::Provider) -> Result<String> {
    let (token, rotated) = super::oauth::access_token(&account.id, provider, &account.pass).await?;
    if let Some(new_refresh) = rotated {
        let mut a = account.clone();
        a.pass = new_refresh;
        let _ = super::config::save_account(&a);
    }
    Ok(token)
}

/// Ce que sait faire le serveur (relevé à la connexion).
#[derive(Default)]
pub struct Caps {
    pub r#move: AtomicBool,
    pub uidplus: AtomicBool,
    pub literal_plus: AtomicBool,
    pub idle: AtomicBool,
}

impl Caps {
    async fn read(&self, session: &mut Session) {
        if let Ok(c) = session.capabilities().await {
            self.r#move.store(c.has_str("MOVE"), Ordering::Relaxed);
            self.uidplus.store(c.has_str("UIDPLUS"), Ordering::Relaxed);
            self.literal_plus.store(c.has_str("LITERAL+") || c.has_str("LITERAL-"), Ordering::Relaxed);
            self.idle.store(c.has_str("IDLE"), Ordering::Relaxed);
        }
    }
}

// ---- Noms de dossiers : UTF-7 modifié (RFC 3501) -----------------------------------

pub fn decode_utf7(s: &str) -> String {
    use base64::Engine;
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        let Some(end) = after.find('-') else { out.push_str(&rest[i..]); return out; };
        let chunk = &after[..end];
        if chunk.is_empty() {
            out.push('&');
        } else {
            let b64 = chunk.replace(',', "/");
            let bytes = base64::engine::general_purpose::STANDARD_NO_PAD.decode(b64.trim_end_matches('=')).unwrap_or_default();
            let units: Vec<u16> = bytes.chunks(2).filter(|c| c.len() == 2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
            out.push_str(&String::from_utf16_lossy(&units));
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

pub fn encode_utf7(s: &str) -> String {
    use base64::Engine;
    let mut out = String::new();
    let mut pending: Vec<u16> = Vec::new();
    let flush = |pending: &mut Vec<u16>, out: &mut String| {
        if pending.is_empty() { return; }
        let bytes: Vec<u8> = pending.iter().flat_map(|u| u.to_be_bytes()).collect();
        let b64 = base64::engine::general_purpose::STANDARD_NO_PAD.encode(bytes).replace('/', ",");
        out.push('&');
        out.push_str(&b64);
        out.push('-');
        pending.clear();
    };
    for ch in s.chars() {
        if (' '..='~').contains(&ch) {
            flush(&mut pending, &mut out);
            if ch == '&' { out.push_str("&-"); } else { out.push(ch); }
        } else {
            let mut buf = [0u16; 2];
            pending.extend_from_slice(ch.encode_utf16(&mut buf));
        }
    }
    flush(&mut pending, &mut out);
    out
}

const ALL_FLAG: &str = "\\All";

/// Chaîne entre guillemets pour une commande IMAP.
pub fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Comme `quote`, mais une chaîne accentuée part en littéral non bloquant si le serveur le permet
/// (LITERAL+), sinon entre guillemets en UTF-8, ce que la plupart des serveurs acceptent.
pub fn quote_text(s: &str, literal_plus: bool) -> String {
    if !s.is_ascii() && literal_plus {
        format!("{{{}+}}\r\n{}", s.len(), s)
    } else {
        quote(s)
    }
}

/// Nombre de messages désignés par commande. Au-delà, la ligne envoyée devient si longue
/// que certains serveurs (Free) cessent de répondre : les actions en masse sont donc découpées.
const BATCH: usize = 150;

pub fn uid_set(uids: &[u32]) -> String {
    uids.iter().map(|u| u.to_string()).collect::<Vec<_>>().join(",")
}

// ---- Dossiers -------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    pub path: String,
    pub name: String,
    pub delimiter: String,
    pub parent: Option<String>,
    pub special_use: Option<String>,
    pub unseen: u32,
    pub total: u32,
    pub selectable: bool,
}

#[derive(Clone, Debug, Default, Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Special {
    pub sent: Option<String>,
    /// Gmail : "Tous les messages", qui contient tout (exclu de la recherche globale pour éviter les doublons).
    pub all: Option<String>,
    pub drafts: Option<String>,
    pub trash: Option<String>,
    pub junk: Option<String>,
    pub archive: Option<String>,
    pub snoozed: Option<String>,
}

#[derive(Clone, Copy)]
pub enum Kind { Sent, Drafts, Trash, Junk, Archive, Snoozed }

impl Kind {
    fn default_name(self) -> &'static str {
        match self { Kind::Sent => "Sent", Kind::Drafts => "Drafts", Kind::Trash => "Trash", Kind::Junk => "Junk", Kind::Archive => "Archives", Kind::Snoozed => "Rappels" }
    }
    pub fn matches_name(self, name: &str) -> bool {
        let n = name.to_lowercase();
        match self {
            // Noms usuels en français, anglais, allemand, espagnol et italien.
            Kind::Sent => ["sent", "sent items", "sent messages", "sent mail", "envoyés", "envoyes", "éléments envoyés", "messages envoyés",
                "gesendet", "gesendete objekte", "gesendete elemente", "enviados", "elementos enviados", "inviata", "posta inviata", "inviati"].contains(&n.as_str()),
            Kind::Drafts => ["draft", "drafts", "brouillon", "brouillons", "entwürfe", "entwurf", "borradores", "bozze"].contains(&n.as_str()),
            Kind::Trash => ["trash", "bin", "deleted", "deleted items", "deleted messages", "corbeille", "éléments supprimés",
                "papierkorb", "gelöschte elemente", "papelera", "elementos eliminados", "cestino", "posta eliminata"].contains(&n.as_str()),
            Kind::Junk => ["junk", "spam", "junk e-mail", "junk email", "bulk mail", "courrier indésirable", "indésirables", "pourriel",
                "spamverdacht", "correo no deseado", "posta indesiderata"].contains(&n.as_str()),
            Kind::Archive => ["archive", "archives", "archiv", "archivo", "archivio"].contains(&n.as_str()),
            Kind::Snoozed => n == "rappels",
        }
    }
    fn get(self, s: &Special) -> &Option<String> {
        match self { Kind::Sent => &s.sent, Kind::Drafts => &s.drafts, Kind::Trash => &s.trash, Kind::Junk => &s.junk, Kind::Archive => &s.archive, Kind::Snoozed => &s.snoozed }
    }
    fn get_mut(self, s: &mut Special) -> &mut Option<String> {
        match self { Kind::Sent => &mut s.sent, Kind::Drafts => &mut s.drafts, Kind::Trash => &mut s.trash, Kind::Junk => &mut s.junk, Kind::Archive => &mut s.archive, Kind::Snoozed => &mut s.snoozed }
    }
}

struct RawFolder {
    path: String,
    delimiter: String,
    special_use: Option<&'static str>,
    selectable: bool,
}

// ---- Session partagée --------------------------------------------------------------

struct Ops {
    session: Session,
    selected: Option<String>,
    last_used: Instant,
}

pub struct Imap {
    pub account: Account,
    pub caps: Caps,
    ops: Mutex<Option<Ops>>,
    /// Seconde connexion pour les tâches de fond (compteurs des dossiers, carnet d'adresses).
    aux: Mutex<Option<Ops>>,
    special: RwLock<Option<Special>>,
    pub events: broadcast::Sender<Value>,
}

pub fn is_connection_error(e: &anyhow::Error) -> bool {
    if e.downcast_ref::<ConnectError>().map(|c| !matches!(c, ConnectError::Auth(_))).unwrap_or(false) {
        return true;
    }
    matches!(e.downcast_ref::<async_imap::error::Error>(), Some(async_imap::error::Error::Io(_) | async_imap::error::Error::ConnectionLost))
        || e.downcast_ref::<std::io::Error>().is_some()
}

impl Imap {
    pub fn new(account: Account) -> Self {
        let (events, _) = broadcast::channel(64);
        Self { account, caps: Caps::default(), ops: Mutex::new(None), aux: Mutex::new(None), special: RwLock::new(None), events }
    }

    /// Exécute `f` sur la session partagée, avec le dossier `folder` sélectionné (en nom affiché).
    /// Reconnecte si la session est tombée.
    pub async fn run<R>(&self, folder: Option<&str>, f: impl AsyncFnOnce(&mut Session) -> Result<R>) -> Result<R> {
        self.run_on(&self.ops, folder, f).await
    }

    /// Comme run, sur la connexion des tâches de fond : n'attend pas derrière l'interface.
    pub async fn run_aux<R>(&self, folder: Option<&str>, f: impl AsyncFnOnce(&mut Session) -> Result<R>) -> Result<R> {
        self.run_on(&self.aux, folder, f).await
    }

    async fn run_on<R>(&self, pool: &Mutex<Option<Ops>>, folder: Option<&str>, f: impl AsyncFnOnce(&mut Session) -> Result<R>) -> Result<R> {
        let mut guard = pool.lock().await;
        let mut attempt = 0;
        loop {
            attempt += 1;
            if guard.is_none() {
                let mut session = connect(&self.account).await?;
                self.caps.read(&mut session).await;
                *guard = Some(Ops { session, selected: None, last_used: Instant::now() });
            }
            let ops = guard.as_mut().unwrap();
            let prepared: Result<()> = async {
                // Connexion inactive depuis un moment : on vérifie qu'elle répond encore.
                if ops.last_used.elapsed() > Duration::from_secs(240) {
                    ops.session.noop().await?;
                }
                if let Some(name) = folder {
                    if ops.selected.as_deref() != Some(name) {
                        ops.selected = None;
                        ops.session.select(encode_utf7(name)).await?;
                        ops.selected = Some(name.to_string());
                    }
                }
                Ok(())
            }
            .await;
            match prepared {
                Ok(()) => break,
                Err(e) if attempt == 1 && is_connection_error(&e) => { *guard = None; continue; }
                Err(e) => { if is_connection_error(&e) { *guard = None; } return Err(e); }
            }
        }
        let ops = guard.as_mut().unwrap();
        let result = f(&mut ops.session).await;
        ops.last_used = Instant::now();
        // Les réponses spontanées du serveur s'accumulent : on vide la file pour ne jamais bloquer.
        while ops.session.unsolicited_responses.try_recv().is_ok() {}
        if let Err(e) = &result {
            if is_connection_error(e) { *guard = None; }
        }
        result
    }

    async fn raw_folders(&self) -> Result<Vec<RawFolder>> {
        self.run(None, async |s| {
            let names: Vec<_> = s.list(Some(""), Some("*")).await?.try_collect().await?;
            Ok(names
                .iter()
                .map(|n| {
                    let attrs = n.attributes();
                    let special_use = attrs.iter().find_map(|a| match a {
                        NameAttribute::Sent => Some("\\Sent"),
                        NameAttribute::Drafts => Some("\\Drafts"),
                        NameAttribute::Junk => Some("\\Junk"),
                        NameAttribute::Archive => Some("\\Archive"),
                        NameAttribute::Trash => Some("\\Trash"),
                        NameAttribute::All => Some(ALL_FLAG),
                        _ => None,
                    });
                    RawFolder {
                        path: decode_utf7(n.name()),
                        delimiter: n.delimiter().unwrap_or("/").to_string(),
                        special_use,
                        selectable: !attrs.iter().any(|a| matches!(a, NameAttribute::NoSelect)),
                    }
                })
                .collect())
        })
        .await
    }

    pub async fn folders(&self) -> Result<Vec<Folder>> {
        let raw = self.raw_folders().await?;
        // Tous les compteurs en une seule prise de la connexion de fond.
        let paths: Vec<String> = raw.iter().filter(|f| f.selectable).map(|f| f.path.clone()).collect();
        let counts: std::collections::HashMap<String, (u32, u32)> = self.run_aux(None, async |s| {
            let mut m = std::collections::HashMap::new();
            for p in &paths {
                if let Ok(mb) = s.status(encode_utf7(p), "(MESSAGES UNSEEN)").await {
                    m.insert(p.clone(), (mb.unseen.unwrap_or(0), mb.exists));
                }
            }
            Ok(m)
        }).await?;
        let mut out = Vec::with_capacity(raw.len());
        for f in raw {
            let (unseen, total) = counts.get(&f.path).copied().unwrap_or((0, 0));
            let (parent, name) = match f.path.rfind(f.delimiter.as_str()) {
                Some(i) if !f.delimiter.is_empty() => (Some(f.path[..i].to_string()), f.path[i + f.delimiter.len()..].to_string()),
                _ => (None, f.path.clone()),
            };
            let special_use = if f.path.eq_ignore_ascii_case("INBOX") { Some("\\Inbox".to_string()) } else { f.special_use.map(String::from) };
            out.push(Folder { path: f.path, name, delimiter: f.delimiter, parent, special_use, unseen, total, selectable: f.selectable });
        }
        Ok(out)
    }

    /// Chemins des dossiers sélectionnables, sans compteurs (rapide).
    pub async fn folder_paths(&self) -> Result<Vec<String>> {
        Ok(self.raw_folders().await?.into_iter().filter(|f| f.selectable).map(|f| f.path).collect())
    }

    pub async fn status(&self, path: &str) -> Result<(u32, u32)> {
        let path = encode_utf7(path);
        self.run_aux(None, async |s| {
            let mb = s.status(&path, "(MESSAGES UNSEEN)").await?;
            Ok((mb.unseen.unwrap_or(0), mb.exists))
        })
        .await
    }

    pub async fn special(&self) -> Result<Special> {
        if let Some(s) = self.special.read().await.clone() {
            return Ok(s);
        }
        // Dernier résultat connu, gardé sur disque : pas besoin du réseau pour démarrer.
        if let Some(s) = std::fs::read_to_string(self.special_file()).ok().and_then(|t| serde_json::from_str::<Special>(&t).ok()) {
            *self.special.write().await = Some(s.clone());
            return Ok(s);
        }
        self.refresh_special().await
    }

    fn special_file(&self) -> std::path::PathBuf {
        super::config::data_dir().join(format!("special-{}.json", self.account.id))
    }

    async fn save_special(&self) {
        if let Some(s) = self.special.read().await.as_ref() {
            let _ = std::fs::write(self.special_file(), serde_json::to_string(s).unwrap_or_default());
        }
    }

    /// Recalcule les dossiers spéciaux auprès du serveur et les mémorise.
    pub async fn refresh_special(&self) -> Result<Special> {
        let raw = self.raw_folders().await?;
        let mut s = Special::default();
        for kind in [Kind::Sent, Kind::Drafts, Kind::Trash, Kind::Junk, Kind::Archive, Kind::Snoozed] {
            let use_flag = match kind { Kind::Sent => Some("\\Sent"), Kind::Drafts => Some("\\Drafts"), Kind::Trash => Some("\\Trash"), Kind::Junk => Some("\\Junk"), Kind::Archive => Some("\\Archive"), Kind::Snoozed => None };
            // Attribut SPECIAL-USE d'abord, puis nom connu au premier niveau, puis n'importe où.
            let leaf = |f: &&RawFolder| f.path.rsplit(f.delimiter.as_str()).next().unwrap_or(&f.path).to_string();
            let top = |f: &&RawFolder| !f.path.contains(f.delimiter.as_str());
            let found = raw.iter().find(|f| use_flag.is_some() && f.special_use == use_flag)
                .or_else(|| raw.iter().find(|f| top(f) && kind.matches_name(&leaf(f))))
                .or_else(|| raw.iter().find(|f| kind.matches_name(&leaf(f))));
            *kind.get_mut(&mut s) = found.map(|f| f.path.clone());
        }
        // Gmail : archiver revient à ranger dans "Tous les messages" (retirer le libellé Boîte de réception).
        if s.archive.is_none() {
            s.archive = raw.iter().find(|f| f.special_use == Some(ALL_FLAG)).map(|f| f.path.clone());
        }
        s.all = raw.iter().find(|f| f.special_use == Some(ALL_FLAG)).map(|f| f.path.clone());
        *self.special.write().await = Some(s.clone());
        self.save_special().await;
        Ok(s)
    }

    /// Dossier spécial, créé s'il n'existe pas encore (Archives, Rappels…).
    pub async fn ensure(&self, kind: Kind) -> Result<String> {
        let s = self.special().await?;
        if let Some(p) = kind.get(&s) {
            return Ok(p.clone());
        }
        // Certains serveurs (Courier, Cyrus) rangent tout sous "INBOX." : on suit leur structure.
        let raw = self.raw_folders().await.unwrap_or_default();
        let others: Vec<&RawFolder> = raw.iter().filter(|f| !f.path.eq_ignore_ascii_case("INBOX")).collect();
        let prefix = match raw.first().map(|f| f.delimiter.clone()) {
            Some(d) if !d.is_empty() && !others.is_empty() && others.iter().all(|f| f.path.to_uppercase().starts_with(&format!("INBOX{d}"))) => format!("INBOX{d}"),
            _ => String::new(),
        };
        let name = format!("{prefix}{}", kind.default_name());
        let enc = encode_utf7(&name);
        let _ = self.run(None, async |sess| Ok(sess.create(&enc).await?)).await;
        if let Some(cache) = self.special.write().await.as_mut() {
            *kind.get_mut(cache) = Some(name.clone());
        }
        self.save_special().await;
        Ok(name)
    }

    pub async fn reset_special(&self) {
        let _ = std::fs::remove_file(self.special_file());
        *self.special.write().await = None;
    }

    // ---- Opérations courantes sur les messages ------------------------------------------

    pub async fn uid_search(&self, folder: &str, query: &str) -> Result<Vec<u32>> {
        let query = query.to_string();
        self.run(Some(folder), async |s| {
            let set: HashSet<u32> = s.uid_search(&query).await?;
            let mut v: Vec<u32> = set.into_iter().collect();
            v.sort_unstable_by(|a, b| b.cmp(a));
            Ok(v)
        })
        .await
    }

    /// (uid, date de réception) des messages de `folder` qui correspondent à `query`. Une seule sélection
    /// du dossier ; `aux` : sur la connexion de fond, pour en interroger deux à la fois.
    pub async fn dated(&self, folder: &str, query: &str, aux: bool) -> Result<Vec<(u32, i64)>> {
        let query = query.to_string();
        self.run_on(if aux { &self.aux } else { &self.ops }, Some(folder), async |s| {
            let wanted: Option<HashSet<u32>> = if query == "ALL" { None } else { Some(s.uid_search(&query).await?) };
            if wanted.as_ref().is_some_and(|w| w.is_empty()) {
                return Ok(vec![]);
            }
            let fetches: Vec<Fetch> = s.uid_fetch("1:*", "(UID INTERNALDATE)").await?.try_collect().await?;
            Ok(fetches.iter()
                .filter_map(|f| f.uid.filter(|u| wanted.as_ref().is_none_or(|w| w.contains(u))).map(|u| (u, f.internal_date().map(|d| d.timestamp()).unwrap_or(0))))
                .collect())
        })
        .await
    }

    pub async fn uid_fetch(&self, folder: &str, uids: &[u32], query: &str) -> Result<Vec<Fetch>> {
        self.uid_fetch_on(false, folder, uids, query).await
    }

    /// Comme uid_fetch ; `aux` : sur la connexion de fond.
    pub async fn uid_fetch_on(&self, aux: bool, folder: &str, uids: &[u32], query: &str) -> Result<Vec<Fetch>> {
        let mut out = vec![];
        for chunk in uids.chunks(BATCH) {
            let (set, query) = (uid_set(chunk), query.to_string());
            let part: Vec<Fetch> = self.run_on(if aux { &self.aux } else { &self.ops }, Some(folder), async |s| Ok(s.uid_fetch(&set, &query).await?.try_collect().await?)).await?;
            out.extend(part);
        }
        Ok(out)
    }

    pub async fn store_flags(&self, folder: &str, uids: &[u32], add: bool, flag: &str) -> Result<()> {
        let q = format!("{}FLAGS.SILENT ({flag})", if add { "+" } else { "-" });
        for chunk in uids.chunks(BATCH) {
            let set = uid_set(chunk);
            self.run(Some(folder), async |s| {
                let _: Vec<_> = s.uid_store(&set, &q).await?.try_collect().await?;
                Ok(())
            })
            .await?;
        }
        Ok(())
    }

    /// Chaîne de recherche adaptée au serveur (accents).
    pub fn text(&self, s: &str) -> String {
        quote_text(s, self.caps.literal_plus.load(Ordering::Relaxed))
    }

    /// Déplacement : MOVE si le serveur le connaît, sinon copie puis suppression.
    pub async fn move_to(&self, folder: &str, uids: &[u32], to: &str) -> Result<()> {
        let to = encode_utf7(to);
        let has_move = self.caps.r#move.load(Ordering::Relaxed);
        for chunk in uids.chunks(BATCH) {
            let set = uid_set(chunk);
            self.run(Some(folder), async |s| {
                if has_move {
                    return Ok(s.uid_mv(&set, &to).await?);
                }
                s.uid_copy(&set, &to).await?;
                let _: Vec<_> = s.uid_store(&set, "+FLAGS.SILENT (\\Deleted)").await?.try_collect().await?;
                expunge(s, &set).await
            })
            .await?;
        }
        Ok(())
    }

    pub async fn delete(&self, folder: &str, uids: &[u32]) -> Result<()> {
        for chunk in uids.chunks(BATCH) {
            let set = uid_set(chunk);
            self.run(Some(folder), async |s| {
                let _: Vec<_> = s.uid_store(&set, "+FLAGS.SILENT (\\Deleted)").await?.try_collect().await?;
                expunge(s, &set).await
            })
            .await?;
        }
        Ok(())
    }

    pub async fn append(&self, folder: &str, flags: &str, raw: &[u8]) -> Result<()> {
        let folder = encode_utf7(folder);
        let flags = flags.to_string();
        let first = self.run(None, async |s| Ok(s.append(&folder, Some(&flags), None, raw).await?)).await;
        if first.is_ok() {
            return first;
        }
        // Une session fermée par le serveur pendant une pause ne se voit qu'ici, sous la forme d'un refus
        // (et laisse la connexion inutilisable) : on repart d'une connexion neuve, une seule fois.
        *self.ops.lock().await = None;
        self.run(None, async |s| Ok(s.append(&folder, Some(&flags), None, raw).await?)).await
    }

    pub async fn create(&self, path: &str) -> Result<()> {
        let p = encode_utf7(path);
        self.run(None, async |s| Ok(s.create(&p).await?)).await?;
        self.reset_special().await;
        Ok(())
    }

    pub async fn rename(&self, from: &str, to: &str) -> Result<()> {
        let (a, b) = (encode_utf7(from), encode_utf7(to));
        // Un dossier sélectionné ne doit pas être renommé : on désélectionne en sélectionnant INBOX.
        self.run(Some("INBOX"), async |s| Ok(s.rename(&a, &b).await?)).await?;
        self.reset_special().await;
        Ok(())
    }

    pub async fn delete_folder(&self, path: &str) -> Result<()> {
        let p = encode_utf7(path);
        self.run(Some("INBOX"), async |s| Ok(s.delete(&p).await?)).await
    }

    /// Nombre de messages (STATUS : ne change pas le dossier sélectionné).
    pub async fn exists(&self, folder: &str) -> Result<u32> {
        Ok(self.status(folder).await?.1)
    }

    pub fn emit(&self, event: Value) {
        let _ = self.events.send(event);
    }
}

async fn expunge(s: &mut Session, set: &str) -> Result<()> {
    let done = match s.uid_expunge(set).await {
        Ok(stream) => { let _: Vec<_> = stream.try_collect().await?; true }
        Err(_) => false,
    };
    if !done {
        // Serveur sans UIDPLUS : EXPUNGE classique.
        let _: Vec<_> = s.expunge().await?.try_collect().await?;
    }
    Ok(())
}

// ---- Surveillance temps réel ---------------------------------------------------------

/// Boucle IDLE sur la boîte de réception : annonce les nouveaux messages et les changements.
pub async fn watch(account: Account, events: broadcast::Sender<Value>) {
    loop {
        if let Err(e) = watch_once(&account, &events).await {
            eprintln!("[idle] {e:#}");
        }
        tokio::time::sleep(Duration::from_secs(15)).await;
    }
}

async fn watch_once(account: &Account, events: &broadcast::Sender<Value>) -> Result<()> {
    let mut session = connect(account).await?;
    let mb = session.select("INBOX").await?;
    // Repère : tout message dont l'UID dépasse ce seuil est arrivé après le dernier passage.
    let mut next_uid = mb.uid_next.unwrap_or(1);
    let can_idle = session.capabilities().await.map(|c| c.has_str("IDLE")).unwrap_or(false);
    loop {
        let timeout = if can_idle {
            let mut idle = session.idle();
            idle.init().await?;
            let (wait, _stop) = idle.wait_with_timeout(Duration::from_secs(20 * 60));
            let response = wait.await?;
            session = idle.done().await?;
            matches!(response, async_imap::extensions::idle::IdleResponse::Timeout)
        } else {
            // Serveur sans IDLE : vérification chaque minute.
            tokio::time::sleep(Duration::from_secs(60)).await;
            false
        };
        while session.unsolicited_responses.try_recv().is_ok() {}
        if timeout {
            session.noop().await?;
        }
        let mb = session.select("INBOX").await?;
        let uid_next = mb.uid_next.unwrap_or(next_uid);
        if uid_next > next_uid {
            let fresh = new_messages(&mut session, next_uid).await.unwrap_or_default();
            next_uid = uid_next;
            if !fresh.is_empty() {
                let _ = events.send(json!({
                    "type": "new", "folder": "INBOX", "count": fresh.len(),
                    "latest": fresh.last(), "messages": fresh,
                }));
                continue;
            }
        }
        if !timeout {
            let _ = events.send(json!({ "type": "changed", "folder": "INBOX" }));
        }
    }
}

/// Nouveaux messages non lus depuis l'UID donné (un message remis dans la boîte et déjà lu n'est pas annoncé).
async fn new_messages(session: &mut Session, from_uid: u32) -> Result<Vec<Value>> {
    let fetches: Vec<Fetch> = session
        .uid_fetch(format!("{from_uid}:*"), "(UID FLAGS BODY.PEEK[HEADER.FIELDS (FROM SUBJECT)])")
        .await?
        .try_collect()
        .await?;
    let mut out = vec![];
    for f in &fetches {
        // "N:*" renvoie toujours au moins le dernier message, même s'il est plus ancien.
        let Some(uid) = f.uid.filter(|u| *u >= from_uid) else { continue };
        if f.flags().any(|fl| matches!(fl, async_imap::types::Flag::Seen)) { continue; }
        let Some(m) = f.header().and_then(|h| mail_parser::MessageParser::default().parse_headers(h)) else { continue };
        out.push(json!({
            "uid": uid,
            "from": m.from().and_then(|a| a.first()).map(|a| json!({ "name": a.name().unwrap_or(""), "address": a.address().unwrap_or("") })),
            "subject": m.subject().filter(|s| !s.trim().is_empty()).unwrap_or(crate::server::i18n::tr("(sans objet)", "(no subject)")),
        }));
    }
    Ok(out)
}
