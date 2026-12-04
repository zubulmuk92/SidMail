//! Liste, conversations, recherche et lecture : même comportement que l'ancien serveur Node.

use super::imap::{quote, Imap};
use super::mime::{self, Leaf, Person, SUMMARY_HEADERS};
use anyhow::{anyhow, Result};
use async_imap::imap_proto::SectionPath;
use async_imap::types::Flag;
use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Mutex;

pub const PAGE_SIZE: usize = 50;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub uid: u32,
    pub folder: String,
    pub message_id: Option<String>,
    pub thread_key: String,
    pub subject: String,
    pub date: Option<String>,
    pub from: Option<Person>,
    pub to: Vec<Person>,
    pub cc: Vec<Person>,
    pub size: u32,
    pub seen: bool,
    pub flagged: bool,
    pub answered: bool,
    pub draft: bool,
    pub has_attachments: bool,
    pub snippet: String,
    pub category: &'static str,
}

/// Caches mémoire : aperçus (bornés) et derniers messages bruts (pour les pièces jointes).
pub struct Caches {
    /// Dossier des messages gardés sur disque pour ce compte.
    dir: std::path::PathBuf,
    snippets: Mutex<HashMap<String, String>>,
    raw: Mutex<VecDeque<(String, Vec<u8>)>>,
    /// Serveur dont les réponses aux lectures partielles sont illisibles (espace manquant après "<0>") :
    /// on lit alors la partie entière.
    no_partial: std::sync::atomic::AtomicBool,
}

const SNIPPET_MAX: usize = 20_000;
/// Taille maximale de la copie locale des messages, par compte.
const DISK_MAX: u64 = 400 * 1024 * 1024;

impl Caches {
    pub fn new(account_id: &str) -> Self {
        let dir = super::config::data_dir().join("cache").join(account_id);
        Self { dir, snippets: Default::default(), raw: Default::default(), no_partial: Default::default() }
    }

    fn disk_path(&self, folder: &str, uid: u32) -> std::path::PathBuf {
        use sha2::{Digest, Sha256};
        let hash: String = Sha256::digest(folder.as_bytes()).iter().take(8).map(|b| format!("{b:02x}")).collect();
        self.dir.join(hash).join(format!("{uid}.eml"))
    }

    /// Supprime les plus anciens messages gardés quand la copie locale dépasse sa taille maximale.
    pub fn prune_disk(&self) {
        let mut files: Vec<(std::time::SystemTime, u64, std::path::PathBuf)> = vec![];
        let Ok(folders) = std::fs::read_dir(&self.dir) else { return };
        for folder in folders.flatten() {
            let Ok(entries) = std::fs::read_dir(folder.path()) else { continue };
            for e in entries.flatten() {
                if let Ok(meta) = e.metadata() {
                    files.push((meta.modified().unwrap_or(std::time::UNIX_EPOCH), meta.len(), e.path()));
                }
            }
        }
        let mut total: u64 = files.iter().map(|f| f.1).sum();
        if total <= DISK_MAX { return; }
        files.sort_by_key(|f| f.0);
        for (_, len, path) in files {
            if total <= DISK_MAX * 3 / 4 { break; }
            if std::fs::remove_file(path).is_ok() { total -= len; }
        }
    }
}
const RAW_MAX: usize = 15;

/// Découpe une recherche en mots, en gardant ensemble ce qui est entre guillemets (de:"jean dupont").
fn tokens(q: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut quoted = false;
    for c in q.chars() {
        match c {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => {
                if !cur.is_empty() { out.push(std::mem::take(&mut cur)); }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() { out.push(cur); }
    out
}

/// "2026-12-01" ou "01/12/2026" vers le format de date IMAP ("1-Dec-2026").
fn imap_date(v: &str) -> Option<String> {
    let d = chrono::NaiveDate::parse_from_str(v, "%Y-%m-%d").or_else(|_| chrono::NaiveDate::parse_from_str(v, "%d/%m/%Y")).ok()?;
    Some(d.format("%-d-%b-%Y").to_string())
}

/// Critères de recherche IMAP. Mots libres : objet, expéditeur, destinataire ou contenu.
/// Opérateurs (français ou anglais) : de: / from:, à: / to:, objet: / subject:, a:pj / has:attachment,
/// est:nonlu|lu|suivi / is:unread|read|starred, avant: / before:, après: / after:.
pub fn criteria(imap: &Imap, q: &str, filter: &str) -> String {
    criteria_with(&|s| imap.text(s), q, filter)
}

fn criteria_with(text: &dyn Fn(&str) -> String, q: &str, filter: &str) -> String {
    let mut parts: Vec<String> = vec![];
    let mut words: Vec<String> = vec![];
    const ATTACHMENT: &str = "HEADER Content-Type \"multipart/mixed\"";
    for tok in tokens(q.trim()) {
        let known = tok.split_once(':').and_then(|(k, v)| {
            if v.is_empty() { return None; }
            let lv = v.to_lowercase();
            match k.to_lowercase().as_str() {
                "de" | "from" => Some(format!("FROM {}", text(v))),
                "à" | "to" => Some(format!("TO {}", text(v))),
                "a" | "has" | "avec" if ["pj", "pièce", "piece", "attachment", "attachments", "fichier"].contains(&lv.as_str()) => Some(ATTACHMENT.to_string()),
                "a" => Some(format!("TO {}", text(v))),
                "objet" | "sujet" | "subject" => Some(format!("SUBJECT {}", text(v))),
                "est" | "is" => match lv.as_str() {
                    "nonlu" | "non-lu" | "unread" => Some("UNSEEN".into()),
                    "lu" | "read" => Some("SEEN".into()),
                    "suivi" | "starred" | "flagged" => Some("FLAGGED".into()),
                    _ => None,
                },
                "avant" | "before" => imap_date(v).map(|d| format!("BEFORE {d}")),
                "après" | "apres" | "after" | "depuis" | "since" => imap_date(v).map(|d| format!("SINCE {d}")),
                _ => None,
            }
        });
        match known {
            Some(p) => parts.push(p),
            None => words.push(tok),
        }
    }
    if !words.is_empty() {
        let v = text(&words.join(" "));
        parts.push(format!("OR OR OR SUBJECT {v} FROM {v} TO {v} BODY {v}"));
    }
    match filter {
        "unread" => parts.push("UNSEEN".into()),
        "flagged" => parts.push("FLAGGED".into()),
        "attachments" => parts.push(ATTACHMENT.into()),
        _ => {}
    }
    let body = if parts.is_empty() { "ALL".to_string() } else { parts.join(" ") };
    // Recherche accentuée : le serveur doit savoir que la requête est en UTF-8.
    if q.is_ascii() { body } else { format!("CHARSET UTF-8 {body}") }
}

#[cfg(test)]
mod search_tests {
    use super::*;

    #[test]
    fn operators() {
        let quote = |s: &str| format!("\"{s}\"");
        let c = |q: &str| criteria_with(&quote, q, "");
        assert_eq!(c(""), "ALL");
        assert_eq!(c("facture"), "OR OR OR SUBJECT \"facture\" FROM \"facture\" TO \"facture\" BODY \"facture\"");
        assert_eq!(c("de:marie est:nonlu"), "FROM \"marie\" UNSEEN");
        assert_eq!(c("from:\"jean dupont\" a:pj"), "FROM \"jean dupont\" HEADER Content-Type \"multipart/mixed\"");
        assert_eq!(c("objet:devis avant:2026-12-01 after:15/11/2026"), "SUBJECT \"devis\" BEFORE 1-Dec-2026 SINCE 15-Nov-2026");
        assert_eq!(c("a:marie compte rendu"), "TO \"marie\" OR OR OR SUBJECT \"compte rendu\" FROM \"compte rendu\" TO \"compte rendu\" BODY \"compte rendu\"");
        // Un mot contenant deux-points sans opérateur connu reste du texte.
        assert!(c("https://exemple.fr").contains("SUBJECT \"https://exemple.fr\""));
        assert!(c("de:rené").starts_with("CHARSET UTF-8 FROM"));
    }
}

fn has(flags: &[Flag], f: Flag) -> bool {
    flags.iter().any(|x| *x == f)
}

impl Caches {
    pub async fn summaries(&self, imap: &Imap, folder: &str, uids: &[u32]) -> Result<Vec<Summary>> {
        self.summaries_on(imap, folder, uids, false).await
    }

    /// Comme summaries ; `aux` : sur la connexion de fond, pour lire deux dossiers à la fois.
    pub async fn summaries_on(&self, imap: &Imap, folder: &str, uids: &[u32], aux: bool) -> Result<Vec<Summary>> {
        if uids.is_empty() {
            return Ok(vec![]);
        }
        let query = format!("(UID FLAGS RFC822.SIZE BODYSTRUCTURE BODY.PEEK[HEADER.FIELDS ({SUMMARY_HEADERS})])");
        let fetches = imap.uid_fetch_on(aux, folder, uids, &query).await?;
        let mut rows = vec![];
        let mut text_parts: Vec<(u32, Leaf)> = vec![];
        for f in &fetches {
            let Some(uid) = f.uid else { continue };
            let flags: Vec<Flag> = f.flags().collect();
            let h = mime::parse_headers(f.header().unwrap_or_default());
            let mut all = vec![];
            if let Some(bs) = f.bodystructure() {
                mime::leaves(bs, vec![], &mut all);
            }
            let has_attachments = all.iter().any(Leaf::is_attachment);
            if let Some(i) = mime::text_leaf(&all).map(|l| all.iter().position(|x| std::ptr::eq(x, l)).unwrap()) {
                text_parts.push((uid, all.swap_remove(i)));
            }
            rows.push(Summary {
                uid,
                folder: folder.to_string(),
                thread_key: h.thread_key.clone().unwrap_or_else(|| format!("uid:{uid}")),
                message_id: h.message_id,
                subject: h.subject,
                date: h.date,
                from: h.from,
                to: h.to,
                cc: h.cc,
                size: f.size.unwrap_or(0),
                seen: has(&flags, Flag::Seen),
                flagged: has(&flags, Flag::Flagged),
                answered: has(&flags, Flag::Answered),
                draft: has(&flags, Flag::Draft),
                has_attachments,
                snippet: String::new(),
                category: h.category,
            });
        }
        if let Err(e) = self.load_snippets(imap, folder, text_parts, aux).await {
            eprintln!("[aperçus] {e:#}");
        }
        let cache = self.snippets.lock().unwrap();
        for r in &mut rows {
            r.snippet = cache.get(&format!("{folder}:{}", r.uid)).cloned().unwrap_or_default();
        }
        rows.sort_by(|a, b| b.uid.cmp(&a.uid));
        Ok(rows)
    }

    /// Un FETCH partiel par numéro de partie, pour les messages sans aperçu en cache.
    async fn load_snippets(&self, imap: &Imap, folder: &str, parts: Vec<(u32, Leaf)>, aux: bool) -> Result<()> {
        let mut groups: HashMap<String, Vec<(u32, Leaf)>> = HashMap::new();
        {
            let cache = self.snippets.lock().unwrap();
            for (uid, leaf) in parts {
                if !cache.contains_key(&format!("{folder}:{uid}")) {
                    groups.entry(leaf.key()).or_default().push((uid, leaf));
                }
            }
        }
        for (key, group) in groups {
            let max = if group.iter().any(|(_, l)| l.mime == "text/html") { 8000 } else { 2000 };
            let uids: Vec<u32> = group.iter().map(|(u, _)| *u).collect();
            use std::sync::atomic::Ordering;
            let fetches = if self.no_partial.load(Ordering::Relaxed) {
                imap.uid_fetch_on(aux, folder, &uids, &format!("(UID BODY.PEEK[{key}])")).await?
            } else {
                match imap.uid_fetch_on(aux, folder, &uids, &format!("(UID BODY.PEEK[{key}]<0.{max}>)")).await {
                    Ok(f) => f,
                    Err(e) => {
                        eprintln!("[aperçus] lecture partielle refusée, lecture complète : {e:#}");
                        self.no_partial.store(true, Ordering::Relaxed);
                        imap.uid_fetch_on(aux, folder, &uids, &format!("(UID BODY.PEEK[{key}])")).await?
                    }
                }
            };
            let path = SectionPath::Part(group[0].1.path.clone(), None);
            let mut cache = self.snippets.lock().unwrap();
            for f in &fetches {
                let (Some(uid), Some(data)) = (f.uid, f.section(&path)) else { continue };
                if let Some((_, leaf)) = group.iter().find(|(u, _)| *u == uid) {
                    cache.insert(format!("{folder}:{uid}"), mime::decode_snippet(data, leaf));
                }
            }
            if cache.len() > SNIPPET_MAX {
                cache.clear();
            }
        }
        Ok(())
    }

    pub async fn list(&self, imap: &Imap, folder: &str, page: usize, q: &str, filter: &str) -> Result<Value> {
        let uids = imap.uid_search(folder, &criteria(imap, q, filter)).await?;
        let slice: Vec<u32> = uids.iter().skip(page * PAGE_SIZE).take(PAGE_SIZE).copied().collect();
        let messages = self.summaries(imap, folder, &slice).await?;
        Ok(serde_json::json!({
            "total": uids.len(), "page": page, "pageSize": PAGE_SIZE,
            "hasMore": (page + 1) * PAGE_SIZE < uids.len(), "messages": messages,
        }))
    }

    /// Messages d'une conversation dans plusieurs dossiers, du plus ancien au plus récent.
    pub async fn thread(&self, imap: &Imap, key: &str, folders: &[String]) -> Result<Vec<Summary>> {
        if key.is_empty() || key.starts_with("uid:") {
            return Ok(vec![]);
        }
        let k = quote(key);
        let query = format!("OR OR HEADER Message-ID {k} HEADER References {k} HEADER In-Reply-To {k}");
        let mut out = vec![];
        let mut seen_folders = HashSet::new();
        for folder in folders.iter().filter(|f| seen_folders.insert(f.as_str())) {
            match imap.uid_search(folder, &query).await {
                Ok(uids) => {
                    // Limite connue : 50 derniers messages d'un fil par dossier.
                    let uids: Vec<u32> = uids.into_iter().take(50).collect();
                    out.extend(self.summaries(imap, folder, &uids).await.unwrap_or_default());
                }
                Err(e) => eprintln!("[conversation] {folder}: {e:#}"),
            }
        }
        out.sort_by(|a, b| a.date.cmp(&b.date));
        let mut ids = HashSet::new();
        out.retain(|m| m.message_id.as_ref().map(|id| ids.insert(id.clone())).unwrap_or(true));
        Ok(out)
    }

    pub async fn search_all(&self, imap: &Imap, q: &str, folders: &[String]) -> Vec<Value> {
        let mut results = vec![];
        for folder in folders {
            let Ok(uids) = imap.uid_search(folder, &criteria(imap, q, "")).await else { continue };
            if uids.is_empty() {
                continue;
            }
            let top: Vec<u32> = uids.iter().take(15).copied().collect();
            if let Ok(messages) = self.summaries(imap, folder, &top).await {
                results.push(serde_json::json!({ "folder": folder, "total": uids.len(), "messages": messages }));
            }
        }
        results
    }

    // ---- Lecture ------------------------------------------------------------------------

    /// Message brut et ses drapeaux. Une copie est gardée sur disque : un message déjà lu se rouvre
    /// sans le retélécharger, et reste lisible hors connexion.
    pub async fn raw(&self, imap: &Imap, folder: &str, uid: u32) -> Result<(Vec<u8>, Vec<Flag<'static>>)> {
        let key = format!("{folder}:{uid}");
        let not_found = || anyhow!(crate::server::i18n::tr("Message introuvable", "Message not found"));
        let path = self.disk_path(folder, uid);
        let in_memory = self.raw.lock().unwrap().iter().find(|(k, _)| *k == key).map(|(_, b)| b.clone());
        let local = in_memory.or_else(|| std::fs::read(&path).ok());

        if let Some(bytes) = local {
            // On ne redemande que les drapeaux et la taille, pour vérifier que la copie est bien ce message.
            match imap.uid_fetch(folder, &[uid], "(UID FLAGS RFC822.SIZE)").await {
                Ok(fetches) => {
                    let f = fetches.iter().find(|f| f.uid == Some(uid)).ok_or_else(not_found)?;
                    if f.size.map(|s| s as usize == bytes.len()).unwrap_or(true) {
                        self.remember(&key, &bytes);
                        return Ok((bytes, f.flags().map(owned_flag).collect()));
                    }
                }
                // Hors connexion : la copie locale suffit pour lire.
                Err(e) if super::imap::is_connection_error(&e) => return Ok((bytes, vec![Flag::Seen])),
                Err(e) => return Err(e),
            }
        }
        let fetches = imap.uid_fetch(folder, &[uid], "(UID FLAGS BODY.PEEK[])").await?;
        let f = fetches.iter().find(|f| f.uid == Some(uid)).ok_or_else(not_found)?;
        let body = f.body().ok_or_else(not_found)?.to_vec();
        self.remember(&key, &body);
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
            let _ = std::fs::write(&path, &body);
        }
        Ok((body, f.flags().map(owned_flag).collect()))
    }

    fn remember(&self, key: &str, bytes: &[u8]) {
        let mut cache = self.raw.lock().unwrap();
        cache.retain(|(k, _)| k != key);
        cache.push_back((key.to_string(), bytes.to_vec()));
        while cache.len() > RAW_MAX { cache.pop_front(); }
    }

    pub async fn read(&self, imap: &Imap, folder: &str, uid: u32) -> Result<Value> {
        let (raw, flags) = self.raw(imap, folder, uid).await?;
        mime::message_json(&raw, folder, uid, has(&flags, Flag::Seen), has(&flags, Flag::Flagged), has(&flags, Flag::Draft))
            .ok_or_else(|| anyhow!(crate::server::i18n::tr("Message illisible", "Unreadable message")))
    }

    pub async fn attachment(&self, imap: &Imap, folder: &str, uid: u32, index: usize) -> Result<Option<mime::AttachmentData>> {
        let (raw, _) = self.raw(imap, folder, uid).await?;
        Ok(mime::attachment(&raw, index))
    }

    pub fn forget(&self, folder: &str, uids: &[u32]) {
        let keys: HashSet<String> = uids.iter().map(|u| format!("{folder}:{u}")).collect();
        self.raw.lock().unwrap().retain(|(k, _)| !keys.contains(k));
        for u in uids {
            let _ = std::fs::remove_file(self.disk_path(folder, *u));
        }
    }
}

fn owned_flag(f: Flag) -> Flag<'static> {
    match f {
        Flag::Seen => Flag::Seen,
        Flag::Answered => Flag::Answered,
        Flag::Flagged => Flag::Flagged,
        Flag::Deleted => Flag::Deleted,
        Flag::Draft => Flag::Draft,
        Flag::Recent => Flag::Recent,
        Flag::MayCreate => Flag::MayCreate,
        Flag::Custom(c) => Flag::Custom(std::borrow::Cow::Owned(c.into_owned())),
    }
}
