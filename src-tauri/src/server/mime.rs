//! Tout ce qui touche au contenu des messages : structure MIME, aperçus, lecture, construction.

use async_imap::imap_proto::{BodyContentCommon, BodyStructure, ContentEncoding};
use base64::Engine;
use mail_parser::{Addr, Address, HeaderValue, MessageParser, MimeHeaders};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Person {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub address: String,
}

fn person(a: &Addr) -> Person {
    Person { name: a.name().unwrap_or("").trim().to_string(), address: a.address().unwrap_or("").trim().to_string() }
}

pub fn people(a: Option<&Address>) -> Vec<Person> {
    a.map(|a| a.iter().map(person).filter(|p| !p.address.is_empty()).collect()).unwrap_or_default()
}

/// Date d'un message en ISO 8601 (UTC).
pub fn iso_date(d: Option<&mail_parser::DateTime>) -> Option<String> {
    let ts = d?.to_timestamp();
    chrono::DateTime::from_timestamp(ts, 0).map(|d| d.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
}

pub fn bracket(id: &str) -> String {
    if id.starts_with('<') { id.to_string() } else { format!("<{id}>") }
}

fn id_list(v: &HeaderValue) -> Vec<String> {
    match v {
        HeaderValue::Text(t) => vec![bracket(t)],
        HeaderValue::TextList(l) => l.iter().map(|t| bracket(t)).collect(),
        _ => vec![],
    }
}

// ---- Structure MIME ---------------------------------------------------------------------

pub struct Leaf {
    pub path: Vec<u32>,
    pub mime: String,
    pub disposition: Option<String>,
    pub has_name: bool,
    pub encoding: String,
    pub charset: Option<String>,
}

impl Leaf {
    pub fn is_attachment(&self) -> bool {
        self.disposition.as_deref() == Some("attachment")
            || (self.disposition.as_deref() != Some("inline") && self.has_name && !self.mime.starts_with("text/"))
    }
    pub fn key(&self) -> String {
        self.path.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(".")
    }
}

fn param(params: &Option<Vec<(std::borrow::Cow<str>, std::borrow::Cow<str>)>>, key: &str) -> Option<String> {
    params.as_ref()?.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v.to_string())
}

pub fn leaves(bs: &BodyStructure, path: Vec<u32>, out: &mut Vec<Leaf>) {
    let leaf = |common: &BodyContentCommon, enc: &ContentEncoding, path: Vec<u32>| Leaf {
        path: if path.is_empty() { vec![1] } else { path },
        mime: format!("{}/{}", common.ty.ty, common.ty.subtype).to_lowercase(),
        disposition: common.disposition.as_ref().map(|d| d.ty.to_lowercase()),
        has_name: param(&common.ty.params, "name").is_some()
            || common.disposition.as_ref().and_then(|d| param(&d.params, "filename")).is_some(),
        encoding: match enc {
            ContentEncoding::Base64 => "base64".into(),
            ContentEncoding::QuotedPrintable => "quoted-printable".into(),
            _ => "8bit".into(),
        },
        charset: param(&common.ty.params, "charset"),
    };
    match bs {
        BodyStructure::Multipart { bodies, .. } => {
            for (i, b) in bodies.iter().enumerate() {
                let mut p = path.clone();
                p.push(i as u32 + 1);
                leaves(b, p, out);
            }
        }
        BodyStructure::Basic { common, other, .. } | BodyStructure::Text { common, other, .. } | BodyStructure::Message { common, other, .. } => {
            out.push(leaf(common, &other.transfer_encoding, path));
        }
    }
}

/// Partie texte à utiliser pour l'aperçu : text/plain de préférence, sinon text/html.
pub fn text_leaf(all: &[Leaf]) -> Option<&Leaf> {
    let parts: Vec<&Leaf> = all.iter().filter(|l| !l.is_attachment()).collect();
    parts.iter().find(|l| l.mime == "text/plain").or_else(|| parts.iter().find(|l| l.mime == "text/html")).copied()
}

// ---- Aperçus ---------------------------------------------------------------------------

pub fn html_to_text(html: &str, width: usize) -> String {
    html2text::config::plain()
        .string_from_read(html.as_bytes(), width)
        .unwrap_or_default()
}

pub fn decode_snippet(raw: &[u8], leaf: &Leaf) -> String {
    let bytes: Vec<u8> = match leaf.encoding.as_str() {
        "base64" => {
            let s: String = raw.iter().map(|&b| b as char).filter(|c| c.is_ascii_alphanumeric() || *c == '+' || *c == '/').collect();
            let cut = s.len() - s.len() % 4;
            base64::engine::general_purpose::STANDARD.decode(&s[..cut]).unwrap_or_default()
        }
        "quoted-printable" => quoted_printable::decode(raw, quoted_printable::ParseMode::Robust).unwrap_or_else(|_| raw.to_vec()),
        _ => raw.to_vec(),
    };
    let enc = leaf.charset.as_deref().and_then(|c| encoding_rs::Encoding::for_label(c.as_bytes())).unwrap_or(encoding_rs::UTF_8);
    let (text, _, _) = enc.decode(&bytes);
    let text = if leaf.mime == "text/html" { html_to_text(&strip_head(&text), 10_000) } else { text.into_owned() };
    clean_snippet(&text)
}

fn strip_head(html: &str) -> String {
    // Les styles du <head> n'ont rien à faire dans un aperçu.
    let lower = html.to_lowercase();
    match (lower.find("<head"), lower.find("</head>")) {
        (Some(a), Some(b)) if b > a => format!("{}{}", &html[..a], &html[b + 7..]),
        _ => html.to_string(),
    }
}

fn clean_snippet(text: &str) -> String {
    let mut out = String::with_capacity(220);
    let mut in_brackets = 0;
    let mut last_space = true;
    for ch in text.chars() {
        match ch {
            '[' => in_brackets += 1,
            ']' if in_brackets > 0 => in_brackets -= 1,
            _ if in_brackets > 0 => {}
            c if c.is_whitespace() => { if !last_space { out.push(' '); last_space = true; } }
            c => { out.push(c); last_space = false; }
        }
        if out.chars().count() >= 200 { break; }
    }
    out.trim().to_string()
}

// ---- En-têtes de liste -----------------------------------------------------------------

pub const SUMMARY_HEADERS: &str = "FROM TO CC SUBJECT DATE MESSAGE-ID IN-REPLY-TO REFERENCES LIST-UNSUBSCRIBE LIST-ID PRECEDENCE AUTO-SUBMITTED";

pub struct Headers {
    pub message_id: Option<String>,
    pub thread_key: Option<String>,
    pub subject: String,
    pub date: Option<String>,
    pub from: Option<Person>,
    pub to: Vec<Person>,
    pub cc: Vec<Person>,
    /// "person", "newsletter" ou "notification" (boîte triée).
    pub category: &'static str,
}

/// Classe un message : liste de diffusion = newsletter ; expéditeur automatique = notification ; sinon une personne.
fn categorize(m: &mail_parser::Message, from: Option<&Person>) -> &'static str {
    let has = |h: &'static str| m.header_raw(h).map(|v| !v.trim().is_empty()).unwrap_or(false);
    // Une réponse dans un fil reste une conversation, même via une liste (ex. notifications GitHub exclues plus bas).
    let addr = from.map(|p| p.address.to_lowercase()).unwrap_or_default();
    let local = addr.split('@').next().unwrap_or("");
    let robot = ["noreply", "no-reply", "no_reply", "donotreply", "do-not-reply", "ne-pas-repondre", "nepasrepondre", "notification", "notifications", "notify", "mailer-daemon", "postmaster", "alert", "alerts", "bounce"]
        .iter()
        .any(|k| local.contains(k));
    let auto = m.header_raw("Auto-Submitted").map(|v| !v.trim().eq_ignore_ascii_case("no")).unwrap_or(false);
    let bulk = m.header_raw("Precedence").map(|v| { let v = v.trim().to_lowercase(); v == "bulk" || v == "list" || v == "junk" }).unwrap_or(false);
    if robot || auto {
        "notification"
    } else if has("List-Unsubscribe") || has("List-Id") || bulk {
        "newsletter"
    } else {
        "person"
    }
}

/// Clé de conversation : premier identifiant de References (message d'origine), sinon In-Reply-To, sinon le message.
pub fn parse_headers(raw: &[u8]) -> Headers {
    let Some(m) = MessageParser::default().parse_headers(raw) else {
        return Headers { message_id: None, thread_key: None, subject: crate::server::i18n::tr("(sans objet)", "(no subject)").into(), date: None, from: None, to: vec![], cc: vec![], category: "person" };
    };
    let message_id = m.message_id().map(bracket);
    let refs = id_list(m.references());
    let reply = id_list(m.in_reply_to());
    let thread_key = refs.first().cloned().or_else(|| reply.first().cloned()).or_else(|| message_id.clone());
    let from = people(m.from()).into_iter().next();
    Headers {
        category: categorize(&m, from.as_ref()),
        message_id,
        thread_key,
        subject: m.subject().filter(|s| !s.trim().is_empty()).unwrap_or(crate::server::i18n::tr("(sans objet)", "(no subject)")).to_string(),
        date: iso_date(m.date()),
        from,
        to: people(m.to()),
        cc: people(m.cc()),
    }
}

// ---- Lecture ---------------------------------------------------------------------------

fn has_remote_content(html: &str) -> bool {
    let l: String = html.to_lowercase().split_whitespace().collect();
    ["src=\"http", "src='http", "src=http", "url(http", "url(\"http", "url('http"].iter().any(|p| l.contains(p))
        || (l.contains("<link") && l.contains("href=\"http"))
}

/// Expéditeur et lien de désabonnement, d'après les seuls en-têtes (grand ménage).
pub fn sender_info(raw: &[u8]) -> (Option<Person>, Option<String>) {
    match MessageParser::default().parse_headers(raw) {
        Some(m) => (people(m.from()).into_iter().next(), unsubscribe_link(m.header_raw("List-Unsubscribe"))),
        None => (None, None),
    }
}

fn unsubscribe_link(raw: Option<&str>) -> Option<String> {
    let raw = raw?;
    let links: Vec<&str> = raw.split(',').filter_map(|p| p.trim().strip_prefix('<')?.split('>').next()).collect();
    links.iter().find(|l| l.starts_with("http")).or_else(|| links.iter().find(|l| l.starts_with("mailto:"))).map(|s| s.to_string())
}

/// Message complet pour l'interface (même forme que l'ancien serveur Node).
pub fn message_json(raw: &[u8], folder: &str, uid: u32, seen: bool, flagged: bool, draft: bool) -> Option<Value> {
    let m = MessageParser::default().parse(raw)?;
    let html = m.html_bodies().find(|p| p.is_text_html()).and_then(|p| p.text_contents()).unwrap_or("").to_string();
    let text = m.body_text(0).map(|t| t.into_owned()).unwrap_or_default();
    let mut inline = serde_json::Map::new();
    let mut attachments = vec![];
    let mut invite: Option<Value> = None;
    for (index, a) in m.attachments().enumerate() {
        let ct = a.content_type().map(|c| format!("{}/{}", c.ctype(), c.subtype().unwrap_or("octet-stream")).to_lowercase()).unwrap_or_else(|| "application/octet-stream".into());
        // Invitation d'agenda (.ics) : on en extrait l'essentiel pour l'afficher en carte.
        if invite.is_none() && (ct == "text/calendar" || a.attachment_name().map(|n| n.to_lowercase().ends_with(".ics")).unwrap_or(false)) {
            invite = parse_invite(&String::from_utf8_lossy(a.contents())).map(|mut v| { v["index"] = json!(index); v });
        }
        let disposition = a.content_disposition().map(|d| d.ctype().to_lowercase());
        if let (Some(cid), true, false) = (a.content_id(), ct.starts_with("image/"), disposition.as_deref() == Some("attachment")) {
            let cid = cid.trim_matches(|c| c == '<' || c == '>');
            inline.insert(cid.to_string(), json!(format!("data:{ct};base64,{}", base64::engine::general_purpose::STANDARD.encode(a.contents()))));
        } else {
            attachments.push(json!({ "index": index, "filename": a.attachment_name().unwrap_or("piece-jointe"), "size": a.contents().len(), "contentType": ct }));
        }
    }
    Some(json!({
        "uid": uid,
        "folder": folder,
        "subject": m.subject().filter(|s| !s.trim().is_empty()).unwrap_or(crate::server::i18n::tr("(sans objet)", "(no subject)")),
        "date": iso_date(m.date()),
        "messageId": m.message_id().map(bracket),
        "inReplyTo": id_list(m.in_reply_to()).into_iter().next(),
        "references": id_list(m.references()),
        "from": people(m.from()).into_iter().next(),
        "to": people(m.to()),
        "cc": people(m.cc()),
        "bcc": people(m.bcc()),
        "replyTo": people(m.reply_to()).into_iter().next(),
        "hasRemoteContent": has_remote_content(&html),
        "html": html,
        "text": text,
        "seen": seen,
        "flagged": flagged,
        "draft": draft,
        "attachments": attachments,
        "inline": inline,
        "unsubscribe": unsubscribe_link(m.header_raw("List-Unsubscribe")),
        "invite": invite,
    }))
}

/// Lecture minimale d'un fichier iCalendar : premier événement, champs utiles à l'affichage.
/// Les dates sont renvoyées telles quelles ("20261201T140000Z", "20261201") : l'interface les met en forme.
pub fn parse_invite(text: &str) -> Option<Value> {
    // Les lignes longues sont repliées (retour à la ligne suivi d'une espace).
    let unfolded = text.replace("\r\n ", "").replace("\r\n\t", "").replace("\n ", "").replace("\n\t", "");
    let clean = |v: &str| v.replace("\\n", " ").replace("\\N", " ").replace("\\,", ",").replace("\\;", ";").trim().to_string();
    let mut event = serde_json::Map::new();
    let mut method = String::new();
    let mut in_event = false;
    for line in unfolded.lines() {
        let line = line.trim_end();
        if line.eq_ignore_ascii_case("BEGIN:VEVENT") { in_event = true; continue; }
        if line.eq_ignore_ascii_case("END:VEVENT") { break; }
        let Some((key, value)) = line.split_once(':') else { continue };
        let name = key.split(';').next().unwrap_or("").to_uppercase();
        if !in_event {
            if name == "METHOD" { method = value.trim().to_uppercase(); }
            continue;
        }
        let field = match name.as_str() {
            "SUMMARY" => "summary",
            "DTSTART" => "start",
            "DTEND" => "end",
            "LOCATION" => "location",
            "UID" => "uid",
            "ORGANIZER" => {
                let cn = key.split(';').find_map(|p| p.strip_prefix("CN=").or_else(|| p.strip_prefix("cn="))).map(|c| c.trim_matches('"').to_string());
                let mail = value.trim().trim_start_matches("mailto:").trim_start_matches("MAILTO:").to_string();
                event.entry("organizerEmail").or_insert(json!(mail.to_lowercase()));
                event.entry("organizer").or_insert(json!(cn.filter(|c| !c.is_empty()).unwrap_or(mail)));
                continue;
            }
            _ => continue,
        };
        event.entry(field).or_insert(json!(clean(value)));
    }
    if !event.contains_key("start") { return None; }
    event.insert("cancelled".into(), json!(method == "CANCEL"));
    event.insert("request".into(), json!(method == "REQUEST" && event.contains_key("uid") && event.contains_key("organizerEmail")));
    Some(Value::Object(event))
}

pub struct AttachmentData {
    pub filename: String,
    pub content_type: String,
    pub bytes: Vec<u8>,
}

pub fn attachment(raw: &[u8], index: usize) -> Option<AttachmentData> {
    let m = MessageParser::default().parse(raw)?;
    let a = m.attachments().nth(index)?;
    Some(AttachmentData {
        filename: a.attachment_name().unwrap_or("piece-jointe").to_string(),
        content_type: a.content_type().map(|c| format!("{}/{}", c.ctype(), c.subtype().unwrap_or("octet-stream"))).unwrap_or_else(|| "application/octet-stream".into()),
        bytes: a.contents().to_vec(),
    })
}

// ---- Rédaction ------------------------------------------------------------------------

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutAttachment {
    pub filename: String,
    #[serde(default)]
    pub content_type: Option<String>,
    pub content: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplyRef {
    pub folder: String,
    pub uid: u32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    #[serde(default)]
    pub to: Vec<Person>,
    #[serde(default)]
    pub cc: Vec<Person>,
    #[serde(default)]
    pub bcc: Vec<Person>,
    #[serde(default)]
    pub subject: String,
    #[serde(default)]
    pub html: String,
    #[serde(default)]
    pub attachments: Vec<OutAttachment>,
    #[serde(default)]
    pub draft_uid: Option<u32>,
    #[serde(default)]
    pub in_reply_to: Option<String>,
    #[serde(default)]
    pub references: Option<Vec<String>>,
    #[serde(default)]
    pub reply_to: Option<ReplyRef>,
    /// Me prévenir si personne n'a répondu au bout de ce nombre de jours.
    #[serde(default)]
    pub follow_up_days: Option<u32>,
}

impl Draft {
    pub fn normalize(mut self) -> Self {
        for list in [&mut self.to, &mut self.cc, &mut self.bcc] {
            list.retain(|p| !p.address.trim().is_empty());
        }
        self
    }
    pub fn recipients(&self) -> Vec<String> {
        self.to.iter().chain(&self.cc).chain(&self.bcc).map(|p| p.address.clone()).collect()
    }
}

fn strip_brackets(s: &str) -> String {
    s.trim().trim_start_matches('<').trim_end_matches('>').to_string()
}

fn addr_list(list: &[Person]) -> mail_builder::headers::address::Address<'static> {
    mail_builder::headers::address::Address::new_list(
        list.iter()
            .map(|p| mail_builder::headers::address::Address::new_address(
                (!p.name.is_empty()).then(|| p.name.clone()),
                p.address.clone(),
            ))
            .collect(),
    )
}

/// Construit le message brut. Renvoie aussi son Message-ID (pour retrouver un brouillon après l'envoi).
pub fn build_raw(from: &Person, d: &Draft, keep_bcc: bool) -> anyhow::Result<(Vec<u8>, String)> {
    use mail_builder::MessageBuilder;
    let domain = from.address.rsplit('@').next().filter(|d| !d.is_empty()).unwrap_or("localhost");
    let id = format!("{}@{domain}", uuid::Uuid::new_v4());
    // Images insérées dans le texte (data:) : jointes au message et désignées par leur identifiant (cid:).
    let mut inline: Vec<(String, String, Vec<u8>)> = vec![];
    let re = regex::Regex::new(r#"src="data:(image/[a-zA-Z0-9.+-]+);base64,([A-Za-z0-9+/=\s]+)""#).unwrap();
    let html = re
        .replace_all(&d.html, |c: &regex::Captures| {
            let clean: String = c[2].split_whitespace().collect();
            match base64::engine::general_purpose::STANDARD.decode(clean) {
                Ok(bytes) => {
                    let cid = format!("img{}.{id}", inline.len() + 1);
                    inline.push((c[1].to_string(), cid.clone(), bytes));
                    format!("src=\"cid:{cid}\"")
                }
                Err(_) => c[0].to_string(),
            }
        })
        .into_owned();
    let text = html_to_text(&html, 78);
    let mut b = MessageBuilder::new()
        .from(mail_builder::headers::address::Address::new_address(
            (!from.name.is_empty()).then(|| from.name.clone()),
            from.address.clone(),
        ))
        .subject(d.subject.clone())
        .message_id(id.clone())
        .date(chrono::Utc::now().timestamp());
    if !d.to.is_empty() { b = b.to(addr_list(&d.to)); }
    if !d.cc.is_empty() { b = b.cc(addr_list(&d.cc)); }
    if keep_bcc && !d.bcc.is_empty() { b = b.bcc(addr_list(&d.bcc)); }
    if let Some(r) = d.in_reply_to.as_deref().filter(|s| !s.is_empty()) { b = b.in_reply_to(strip_brackets(r)); }
    if let Some(refs) = d.references.as_ref().filter(|r| !r.is_empty()) {
        b = b.references(refs.iter().map(|r| strip_brackets(r)).collect::<Vec<_>>());
    }
    let mut files = vec![];
    for a in &d.attachments {
        let bytes = base64::engine::general_purpose::STANDARD.decode(a.content.as_bytes())?;
        let ct = a.content_type.clone().filter(|c| !c.is_empty()).unwrap_or_else(|| mime_guess::from_path(&a.filename).first_or_octet_stream().to_string());
        files.push((ct, a.filename.clone(), bytes));
    }
    if inline.is_empty() {
        if !html.is_empty() { b = b.html_body(html); }
        b = b.text_body(text);
        for (ct, name, bytes) in files { b = b.attachment(ct, name, bytes); }
    } else {
        // Structure complète : (texte | HTML) + images du texte, puis les pièces jointes.
        use mail_builder::mime::MimePart;
        let mut related = vec![MimePart::new("multipart/alternative", vec![MimePart::new("text/plain", text), MimePart::new("text/html", html)])];
        related.extend(inline.into_iter().map(|(ct, cid, bytes)| MimePart::new(ct, bytes).inline().cid(cid)));
        let mut parts = vec![MimePart::new("multipart/related", related)];
        parts.extend(files.into_iter().map(|(ct, name, bytes)| MimePart::new(ct, bytes).attachment(name)));
        b = b.body(if parts.len() == 1 { parts.remove(0) } else { MimePart::new("multipart/mixed", parts) });
    }
    Ok((b.write_to_vec()?, format!("<{id}>")))
}

/// Lignes dépliées d'un fichier iCalendar.
fn ics_lines(text: &str) -> Vec<String> {
    text.replace("\r\n ", "").replace("\r\n\t", "").replace("\n ", "").replace("\n\t", "").lines().map(|l| l.trim_end().to_string()).collect()
}

/// Réponse à une invitation (accepter, refuser, peut-être) : message iCalendar METHOD=REPLY pour l'organisateur.
/// Renvoie l'adresse de l'organisateur, le titre de l'événement et le message brut avec son Message-ID.
pub fn build_invite_reply(from: &Person, ics: &str, partstat: &str) -> anyhow::Result<(String, String, Vec<u8>, String)> {
    use mail_builder::headers::content_type::ContentType;
    use mail_builder::mime::MimePart;
    let (label, label_en) = match partstat {
        "ACCEPTED" => ("Accepté", "Accepted"),
        "DECLINED" => ("Refusé", "Declined"),
        "TENTATIVE" => ("Peut-être", "Tentative"),
        _ => anyhow::bail!("réponse inconnue"),
    };
    let (mut zones, mut event, mut organizer, mut summary, mut has_uid) = (vec![], vec![], None, String::new(), false);
    let (mut in_zone, mut in_event) = (false, false);
    for line in ics_lines(ics) {
        let upper = line.to_uppercase();
        if upper == "BEGIN:VTIMEZONE" { in_zone = true; }
        if in_zone { zones.push(line.clone()); if upper == "END:VTIMEZONE" { in_zone = false; } continue; }
        if upper == "BEGIN:VEVENT" { in_event = true; continue; }
        if upper == "END:VEVENT" { break; }
        if !in_event { continue; }
        let Some((key, value)) = line.split_once(':') else { continue };
        match key.split(';').next().unwrap_or("").to_uppercase().as_str() {
            "UID" => has_uid = true,
            "SUMMARY" => summary = value.replace("\\,", ",").replace("\\;", ";").replace("\\n", " ").trim().to_string(),
            "ORGANIZER" => organizer = line.rsplit_once(':').map(|(_, mail)| mail.trim().to_string()).filter(|m| m.contains('@')),
            "SEQUENCE" | "DTSTART" | "DTEND" | "RECURRENCE-ID" | "LOCATION" => {}
            _ => continue,
        }
        event.push(line);
    }
    let organizer = organizer.filter(|_| has_uid).ok_or_else(|| anyhow::anyhow!(crate::server::i18n::tr("Cette invitation n'attend pas de réponse", "This invitation does not expect a reply")))?;
    let mut out = vec!["BEGIN:VCALENDAR".to_string(), "PRODID:-//SidMail//FR".into(), "VERSION:2.0".into(), "METHOD:REPLY".into()];
    out.extend(zones);
    out.push("BEGIN:VEVENT".into());
    out.extend(event);
    let cn = if from.name.is_empty() { String::new() } else { format!(";CN=\"{}\"", from.name.replace('"', "")) };
    out.push(format!("ATTENDEE{cn};PARTSTAT={partstat}:mailto:{}", from.address));
    out.push(format!("DTSTAMP:{}", chrono::Utc::now().format("%Y%m%dT%H%M%SZ")));
    out.extend(["END:VEVENT".to_string(), "END:VCALENDAR".into()]);
    let calendar = out.join("\r\n") + "\r\n";

    let domain = from.address.rsplit('@').next().filter(|d| !d.is_empty()).unwrap_or("localhost");
    let id = format!("{}@{domain}", uuid::Uuid::new_v4());
    let title = format!("{} : {summary}", crate::server::i18n::tr(label, label_en));
    let who = if from.name.is_empty() { from.address.clone() } else { from.name.clone() };
    let raw = mail_builder::MessageBuilder::new()
        .from(mail_builder::headers::address::Address::new_address((!from.name.is_empty()).then(|| from.name.clone()), from.address.clone()))
        .to(mail_builder::headers::address::Address::new_address(None::<String>, organizer.clone()))
        .subject(title.clone())
        .message_id(id.clone())
        .date(chrono::Utc::now().timestamp())
        .body(MimePart::new("multipart/alternative", vec![
            MimePart::new("text/plain", format!("{who} : {}", title.to_lowercase())),
            MimePart::new(ContentType::new("text/calendar").attribute("method", "REPLY").attribute("charset", "utf-8"), calendar),
        ]))
        .write_to_vec()?;
    Ok((organizer.trim_start_matches("mailto:").trim_start_matches("MAILTO:").to_string(), summary, raw, format!("<{id}>")))
}

#[cfg(test)]
mod invite_tests {
    use mail_parser::MimeHeaders;
    #[test]
    fn reads_event() {
        let ics = "BEGIN:VCALENDAR\r\nMETHOD:REQUEST\r\nBEGIN:VEVENT\r\nSUMMARY:Point projet\\, budget\r\nDTSTART;TZID=Europe/Paris:20261203T140000\r\nDTEND;TZID=Europe/Paris:20261203T150000\r\nLOCATION:Salle B \r\n - 2e étage\r\nORGANIZER;CN=\"Marie D\":mailto:marie@exemple.fr\r\nEND:VEVENT\r\nEND:VCALENDAR";
        let v = super::parse_invite(ics).unwrap();
        assert_eq!(v["summary"], "Point projet, budget");
        assert_eq!(v["start"], "20261203T140000");
        assert_eq!(v["location"], "Salle B - 2e étage");
        assert_eq!(v["organizer"], "Marie D");
        assert_eq!(v["cancelled"], false);
        assert!(super::parse_invite("BEGIN:VCALENDAR\nEND:VCALENDAR").is_none());
        assert_eq!(v["request"], false, "sans UID, pas de réponse possible");
    }

    #[test]
    fn builds_reply() {
        let ics = "BEGIN:VCALENDAR\r\nMETHOD:REQUEST\r\nBEGIN:VTIMEZONE\r\nTZID:Europe/Paris\r\nEND:VTIMEZONE\r\nBEGIN:VEVENT\r\nUID:abc-123\r\nSEQUENCE:2\r\nSUMMARY:Point projet\r\nDTSTART;TZID=Europe/Paris:20261203T140000\r\nORGANIZER;CN=Marie:mailto:marie@exemple.fr\r\nATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:moi@exemple.fr\r\nDESCRIPTION:Long texte\r\nEND:VEVENT\r\nEND:VCALENDAR";
        let v = super::parse_invite(ics).unwrap();
        assert_eq!(v["request"], true);
        assert_eq!(v["organizerEmail"], "marie@exemple.fr");
        let me = super::Person { name: "Moi".into(), address: "moi@exemple.fr".into() };
        let (to, summary, raw, _) = super::build_invite_reply(&me, ics, "ACCEPTED").unwrap();
        assert_eq!((to.as_str(), summary.as_str()), ("marie@exemple.fr", "Point projet"));
        let m = mail_parser::MessageParser::default().parse(&raw).unwrap();
        let cal = m.attachments().chain(m.text_bodies()).find(|p| p.content_type().map(|c| c.subtype() == Some("calendar")).unwrap_or(false)).expect("partie calendrier");
        assert_eq!(cal.content_type().unwrap().attribute("method"), Some("REPLY"));
        let text = String::from_utf8_lossy(cal.contents()).to_string();
        for expected in ["METHOD:REPLY", "UID:abc-123", "SEQUENCE:2", "TZID:Europe/Paris", "ATTENDEE;CN=\"Moi\";PARTSTAT=ACCEPTED:mailto:moi@exemple.fr", "ORGANIZER;CN=Marie:mailto:marie@exemple.fr"] {
            assert!(text.contains(expected), "{expected} absent de :\n{text}");
        }
        assert!(!text.contains("DESCRIPTION") && !text.contains("NEEDS-ACTION"));
        assert!(super::build_invite_reply(&me, "BEGIN:VEVENT\nSUMMARY:x\nEND:VEVENT", "ACCEPTED").is_err());
    }

    #[test]
    fn inline_images_become_cid_parts() {
        let d = super::Draft { subject: "Photo".into(), html: "<p>Voici</p><img src=\"data:image/png;base64,aGVsbG8=\"><p>fin</p>".into(), ..Default::default() };
        let me = super::Person { name: String::new(), address: "moi@exemple.fr".into() };
        let (raw, _) = super::build_raw(&me, &d, false).unwrap();
        let v = super::message_json(&raw, "INBOX", 1, true, false, false).unwrap();
        let html = v["html"].as_str().unwrap();
        assert!(!html.contains("data:image"), "{html}");
        let (cid, data) = v["inline"].as_object().unwrap().iter().next().expect("image du texte");
        assert!(html.contains(&format!("cid:{cid}")), "{html}");
        assert_eq!(data, "data:image/png;base64,aGVsbG8=");
        assert!(v["attachments"].as_array().unwrap().is_empty());
    }
}
