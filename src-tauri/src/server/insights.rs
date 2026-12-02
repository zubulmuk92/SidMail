//! Ce qu'on peut tirer d'un message sans le lire en entier : une échéance annoncée ("avant le 15 décembre"),
//! un code de connexion, un numéro de colis, le montant d'une facture. Tout est calculé sur place, par motifs.
//! Dans le doute, rien n'est affiché : une carte fausse est pire qu'une carte absente.

use chrono::{Datelike, Duration, NaiveDate, Weekday};
use regex::Regex;
use serde_json::{json, Value};
use std::sync::LazyLock;

const MONTHS: [(&str, u32); 27] = [
    ("janvier", 1), ("février", 2), ("fevrier", 2), ("mars", 3), ("avril", 4), ("mai", 5), ("juin", 6), ("juillet", 7), ("août", 8), ("aout", 8),
    ("septembre", 9), ("octobre", 10), ("novembre", 11), ("décembre", 12), ("decembre", 12),
    ("january", 1), ("february", 2), ("march", 3), ("april", 4), ("may", 5), ("june", 6), ("july", 7), ("august", 8),
    ("september", 9), ("october", 10), ("november", 11), ("december", 12),
];
const DAYS: [(&str, Weekday); 14] = [
    ("lundi", Weekday::Mon), ("mardi", Weekday::Tue), ("mercredi", Weekday::Wed), ("jeudi", Weekday::Thu), ("vendredi", Weekday::Fri), ("samedi", Weekday::Sat), ("dimanche", Weekday::Sun),
    ("monday", Weekday::Mon), ("tuesday", Weekday::Tue), ("wednesday", Weekday::Wed), ("thursday", Weekday::Thu), ("friday", Weekday::Fri), ("saturday", Weekday::Sat), ("sunday", Weekday::Sun),
];

fn month(name: &str) -> Option<u32> {
    MONTHS.iter().find(|(n, _)| *n == name).map(|(_, m)| *m)
}

static DEADLINE: LazyLock<Regex> = LazyLock::new(|| {
    let months = "janvier|février|fevrier|mars|avril|mai|juin|juillet|août|aout|septembre|octobre|novembre|décembre|decembre|january|february|march|april|may|june|july|august|september|october|november|december";
    let days = "lundi|mardi|mercredi|jeudi|vendredi|samedi|dimanche|monday|tuesday|wednesday|thursday|friday|saturday|sunday";
    // Mots sans ambiguïté : la date peut suivre de près ("date limite de paiement : 10/01").
    let strong = r"(?:au plus tard|date limite|échéance|echeance|à régler|à payer|no later than|deadline|due date|expires?)\b[^\n.;0-9]{0,25}?";
    // Mots courants ("by", "avant") : la date doit suivre immédiatement, sinon "sent by Marie on Monday" passerait.
    let weak = r"(?:d'ici|jusqu'au|jusqu'à|avant|before|until|due|by)\s+";
    Regex::new(&format!(
        r"(?i)\b(?:{strong}|{weak})(?:\b(?:le|au|the|on)\s+)?(?:(?P<d1>\d{{1,2}})/(?P<m1>\d{{1,2}})(?:/(?P<y1>\d{{2,4}}))?\b|(?P<d4>\d{{1,2}})\.(?P<m4>\d{{1,2}})\.(?P<y4>\d{{4}})\b|(?:(?:{days})\s+)?(?P<d2>\d{{1,2}})(?:er)?\s+(?P<m2>{months})\b(?:\s+(?P<y2>\d{{4}})\b)?|(?P<m3>{months})\s+(?P<d3>\d{{1,2}})(?:st|nd|rd|th)?\b(?:,?\s+(?P<y3>\d{{4}})\b)?|(?P<wd>{days})\b|(?P<tom>demain|tomorrow)\b)"
    ))
    .unwrap()
});
/// Ce qui suit une "date" quand c'en est une fausse : un prix ("12/05 €"), une heure ("5/30 pm"), un pourcentage.
static NOT_A_DATE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^\s?(?:€|%|eur\b|euros?\b|h\b|am\b|pm\b|\$)").unwrap());

/// Première date limite annoncée dans le texte, à partir de `today` (la date du message) et dans l'année qui suit.
pub fn deadline(text: &str, today: NaiveDate) -> Option<NaiveDate> {
    let num = |m: Option<regex::Match>| m.and_then(|v| v.as_str().parse::<u32>().ok());
    // Sans année : cette année, ou la suivante si la date est déjà passée.
    let build = |day: u32, month: u32, year: Option<u32>| -> Option<NaiveDate> {
        match year {
            Some(y) => NaiveDate::from_ymd_opt(if y < 100 { 2000 + y as i32 } else { y as i32 }, month, day),
            None => NaiveDate::from_ymd_opt(today.year(), month, day).filter(|d| *d >= today).or_else(|| NaiveDate::from_ymd_opt(today.year() + 1, month, day)),
        }
    };
    for c in DEADLINE.captures_iter(text) {
        if NOT_A_DATE.is_match(&text[c.get(0).unwrap().end()..]) {
            continue;
        }
        let found = if let (Some(d), Some(m)) = (num(c.name("d1")), num(c.name("m1"))) {
            // 15/12 se lit jour/mois ; 12/15 ne peut être que mois/jour.
            let (d, m) = if m > 12 && d <= 12 { (m, d) } else { (d, m) };
            build(d, m, num(c.name("y1")))
        } else if let (Some(d), Some(m)) = (num(c.name("d4")), num(c.name("m4"))) {
            build(d, m, num(c.name("y4")))
        } else if let (Some(d), Some(m)) = (num(c.name("d2")), c.name("m2").and_then(|m| month(&m.as_str().to_lowercase()))) {
            build(d, m, num(c.name("y2")))
        } else if let (Some(d), Some(m)) = (num(c.name("d3")), c.name("m3").and_then(|m| month(&m.as_str().to_lowercase()))) {
            build(d, m, num(c.name("y3")))
        } else if let Some(wd) = c.name("wd").and_then(|w| DAYS.iter().find(|(n, _)| *n == w.as_str().to_lowercase()).map(|(_, d)| *d)) {
            // Prochain jour de ce nom (aujourd'hui exclu).
            let ahead = (7 + wd.num_days_from_monday() as i64 - today.weekday().num_days_from_monday() as i64 - 1).rem_euclid(7) + 1;
            Some(today + Duration::days(ahead))
        } else if c.name("tom").is_some() {
            Some(today + Duration::days(1))
        } else {
            None
        };
        if let Some(d) = found.filter(|d| *d >= today && *d <= today + Duration::days(366)) {
            return Some(d);
        }
    }
    None
}

/// Échéance d'un message : calculée par rapport à sa date d'envoi ("vendredi" dans un vieux mail est un vendredi passé),
/// et gardée seulement si elle est encore à venir.
fn upcoming(text: &str, sent: Option<&str>, now: NaiveDate) -> Option<NaiveDate> {
    let base = sent.and_then(|d| chrono::DateTime::parse_from_rfc3339(d).ok()).map(|d| d.with_timezone(&chrono::Local).date_naive()).unwrap_or(now);
    deadline(text, base.min(now)).filter(|d| *d >= now)
}

static CODE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:code|otp|mot de passe à usage unique|one-time password|passcode)\b[^\n]{0,80}?(?:^|[^\d/.,-])(\d{3}[ -]\d{3}|\d{4,8})[.,]?(?:[^\d/.,-]|$)").unwrap()
});
/// "482913 est votre code" : le code avant le mot.
static CODE_BEFORE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)(?:^|[^\d/.,-])(\d{3}[ -]\d{3}|\d{4,8})\s+(?:est|is)\s+(?:votre|your|le|the)\s+(?:\w+\s+){0,2}?code\b").unwrap());
/// "Votre code est : 5DV9QG" : lettres et chiffres, seulement juste après l'annonce.
static CODE_MIXED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i:\bcode\s+(?:est|is)\s*:?\s*|\bcode\s*:\s*)([A-Z0-9]{5,8})\b").unwrap());
static CODE_CONTEXT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)vérification|verification|connexion|sécurité|securite|security|sign[ -]?in|log[ -]?in|authentification|authentication|usage unique|one-time|otp|2fa|double facteur|two-factor").unwrap()
});
/// Des "codes" qui n'ont rien d'un code de connexion.
static CODE_OTHER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)code\s+(?:postal|promo|client|article|produit|barre|couleur|source|naf|ape|iban|bic|de réduction|de reduction|de parrainage)|(?:zip|postal|promo|discount|coupon|referral|area)\s+code").unwrap()
});
static PARCEL_CONTEXT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)colis|livraison|expédi|expedi|suivi|tracking|shipment|parcel|delivery|shipped").unwrap());
static POSTAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b([0-9][A-Z][0-9]{11}|[A-Z]{2}[0-9]{9}[A-Z]{2})\b").unwrap());
static UPS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(1Z[0-9A-Z]{16})\b").unwrap());
static INVOICE_CONTEXT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(facture|invoice|avis d'échéance|avis d'echeance|reçu de paiement|receipt|relevé)\b").unwrap());
static AMOUNT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(net à payer|total ttc|montant total|montant dû|montant à payer|à payer|amount due|total due|total|montant|amount)\b[^\n\d€$]{0,40}?((?:€|\$)\s?\d{1,3}(?:[ .\u{a0}\u{202f},]\d{3})*(?:[.,]\d{2})?|\d{1,3}(?:[ .\u{a0}\u{202f}]\d{3})*(?:[.,]\d{2})?\s?(?:€|eur\b|euros?\b|\$|usd\b))").unwrap()
});

/// Code de connexion : cherché ligne par ligne, et seulement si la ligne (ou l'objet) parle de connexion.
fn sign_in_code(subject: &str, text: &str) -> Option<String> {
    let subject_ok = CODE_CONTEXT.is_match(subject) && !CODE_OTHER.is_match(subject);
    // Une année ("2026") n'est pas un code.
    let year = |v: &String| v.len() == 4 && (v.starts_with("19") || v.starts_with("20"));
    let mixed = |v: &String| v.chars().any(|c| c.is_ascii_digit()) && v.chars().any(|c| c.is_ascii_uppercase());
    let lines: Vec<&str> = std::iter::once(subject).chain(text.lines().filter(|l| !l.trim().is_empty())).collect();
    for (i, line) in lines.iter().enumerate() {
        // Le contexte peut être sur la ligne elle-même ou juste à côté ("Votre code est : X" puis "pour valider votre connexion").
        let near = lines[i.saturating_sub(2)..(i + 3).min(lines.len())].iter().any(|l| CODE_CONTEXT.is_match(l));
        if CODE_OTHER.is_match(line) || !(subject_ok || near) {
            continue;
        }
        let found = CODE.captures_iter(line).chain(CODE_BEFORE.captures_iter(line)).map(|c| c[1].to_string()).find(|v| !year(v))
            .or_else(|| CODE_MIXED.captures_iter(line).map(|c| c[1].to_string()).find(mixed));
        if found.is_some() {
            return found;
        }
    }
    None
}

/// Cartes à afficher en tête du message : code de connexion, colis, facture.
pub fn cards(subject: &str, text: &str) -> Vec<Value> {
    let all = format!("{subject}\n{text}");
    let mut out = vec![];
    if let Some(value) = sign_in_code(subject, text) {
        out.push(json!({ "kind": "code", "value": value }));
    }
    if PARCEL_CONTEXT.is_match(&all) {
        if let Some(n) = UPS.captures(&all).map(|c| c[1].to_string()) {
            out.push(json!({ "kind": "parcel", "carrier": "UPS", "number": n, "url": format!("https://www.ups.com/track?tracknum={n}") }));
        } else if let Some(n) = POSTAL.captures(&all).map(|c| c[1].to_string()) {
            out.push(json!({ "kind": "parcel", "carrier": "La Poste", "number": n, "url": format!("https://www.laposte.fr/outils/suivre-vos-envois?code={n}") }));
        }
    }
    if INVOICE_CONTEXT.is_match(&all) {
        // Le montant annoncé comme "à payer" ou "total" l'emporte sur un simple "montant".
        let rank = |label: &str| if ["montant", "amount", "total"].contains(&label.to_lowercase().as_str()) { 1 } else { 0 };
        let best = AMOUNT.captures_iter(&all).map(|c| (rank(&c[1]), c[2].trim().to_string())).min_by_key(|(r, _)| *r);
        if let Some((_, amount)) = best {
            out.push(json!({ "kind": "invoice", "amount": amount }));
        }
    }
    out
}

/// Ajoute l'échéance et les cartes à un message complet (champs "deadline" et "cards").
pub fn annotate(msg: &mut Value) {
    let subject = msg["subject"].as_str().unwrap_or("").to_string();
    let text = msg["text"].as_str().unwrap_or("").to_string();
    // Le texte cité d'une réponse ne compte pas : ses dates et ses codes concernent un autre message.
    let own: String = text.lines().filter(|l| !l.trim_start().starts_with('>')).collect::<Vec<_>>().join("\n");
    let due = upcoming(&format!("{subject}\n{own}"), msg["date"].as_str(), chrono::Local::now().date_naive());
    msg["deadline"] = json!(due.map(|d| d.to_string()));
    msg["cards"] = json!(cards(&subject, &own));
}

/// Échéance visible dès la liste, d'après l'objet et l'aperçu.
pub fn annotate_summary(m: &mut Value) {
    let text = format!("{}\n{}", m["subject"].as_str().unwrap_or(""), m["snippet"].as_str().unwrap_or(""));
    if let Some(d) = upcoming(&text, m["date"].as_str(), chrono::Local::now().date_naive()) {
        m["deadline"] = json!(d.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    #[test]
    fn deadlines() {
        let today = day(2026, 12, 2); // un mercredi
        let d = |t: &str| deadline(t, today);
        assert_eq!(d("Merci de répondre avant le 15 décembre."), Some(day(2026, 12, 15)));
        assert_eq!(d("Date limite de paiement : 10/01/2027"), Some(day(2027, 1, 10)));
        assert_eq!(d("À régler au plus tard le 5 janvier"), Some(day(2027, 1, 5)), "sans année : la prochaine occurrence");
        assert_eq!(d("Please send it by Friday"), Some(day(2026, 12, 4)));
        assert_eq!(d("due on December 12, 2026"), Some(day(2026, 12, 12)));
        assert_eq!(d("Réponse attendue d'ici demain"), Some(day(2026, 12, 3)));
        assert_eq!(d("Offre valable jusqu'au 1er mars"), Some(day(2027, 3, 1)));
        assert_eq!(d("deadline: 12/15"), Some(day(2026, 12, 15)), "mois/jour quand jour/mois est impossible");
        assert_eq!(d("Zahlbar bis 10.01.2027, deadline 10.01.2027"), Some(day(2027, 1, 10)), "points seulement avec l'année");
        // Pas d'échéance : date passée, date sans mot-clé, mot-clé sans date.
        assert_eq!(d("à payer avant le 15/11/2026"), None);
        assert_eq!(d("Réunion le 15 décembre à 14h"), None);
        assert_eq!(d("Stand by for news. Sent by Marie on 3 pages."), None);
        assert_eq!(d("Livré avant midi"), None);
        assert_eq!(d("avant le 31/02"), None, "date impossible");
    }

    #[test]
    fn deadline_false_positives() {
        let today = day(2026, 12, 2);
        let d = |t: &str| deadline(t, today);
        assert_eq!(d("Valid before May 2027"), None, "l'année n'est pas un jour");
        assert_eq!(d("Disponible avant mai 2027"), None);
        assert_eq!(d("Montant à payer : 12.05 €"), None, "un prix n'est pas une date");
        assert_eq!(d("Call me by 5/30 pm"), None, "une heure n'est pas une date");
        assert_eq!(d("Posted by Anna on Monday"), None, "« by » suivi d'un nom");
        assert_eq!(d("Envoyé avant 2 mais reçu après"), None, "« mais » n'est pas « mai »");
        assert_eq!(d("Remise de 10/12 % avant le 10/12 %"), None);
    }

    #[test]
    fn deadline_is_relative_to_the_message_date() {
        let now = day(2026, 12, 2);
        // Un mail de l'an dernier : "avant le 15 décembre" était le 15 décembre 2025, c'est passé.
        assert_eq!(upcoming("à rendre avant le 15 décembre", Some("2025-12-01T09:00:00+01:00"), now), None);
        assert_eq!(upcoming("please answer by Friday", Some("2026-10-05T09:00:00+02:00"), now), None, "un vendredi d'octobre");
        // Un mail d'hier : vendredi est bien vendredi prochain.
        assert_eq!(upcoming("please answer by Friday", Some("2026-12-01T09:00:00+01:00"), now), Some(day(2026, 12, 4)));
        assert_eq!(upcoming("avant le 15 décembre", None, now), Some(day(2026, 12, 15)), "sans date de message : aujourd'hui");
    }

    #[test]
    fn smart_cards() {
        let kinds = |s: &str, t: &str| cards(s, t).iter().map(|c| c["kind"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        let code = cards("Votre code de vérification", "Bonjour,\nVotre code de connexion est : 482 913\nIl expire dans 10 minutes.");
        assert_eq!(code[0], json!({ "kind": "code", "value": "482 913" }));
        assert_eq!(cards("Security code", "Your verification code is 771204.")[0]["value"], "771204");
        assert_eq!(cards("Votre code de vérification de connexion", "\r\n645709 est votre code de vérification de votre compte.")[0]["value"], "645709");
        assert_eq!(cards("Votre code est : 5DV9QG", "Saisissez ce code pour valider votre connexion.")[0]["value"], "5DV9QG");
        assert!(kinds("Échantillon de code", "Voici le code : PYTHON pour la connexion à la base").is_empty(), "un mot n'est pas un code");
        assert!(kinds("Code promo", "Profitez du code NOEL2026 jusqu'au 24 : 2026 bonnes raisons").is_empty(), "une année n'est pas un code");
        assert!(kinds("Vos horaires", "Le code du portail est 4521").is_empty(), "sans contexte de connexion, on ne montre rien");
        assert!(kinds("Confirmation de commande", "Merci pour votre confirmation.\nAdresse : 12 rue Haute\nCode postal : 75011\nCode client 123456").is_empty(), "code postal, code client");
        assert!(kinds("Connexion à votre espace", "Votre code promo 884422 est valable ce mois-ci").is_empty(), "code promo, même dans un mail de connexion");

        let parcel = cards("Votre colis est en route", "Numéro de suivi : 6A12345678901");
        assert_eq!(parcel[0]["carrier"], "La Poste");
        assert_eq!(parcel[0]["url"], "https://www.laposte.fr/outils/suivre-vos-envois?code=6A12345678901");
        assert_eq!(cards("Your shipment", "Tracking 1Z999AA10123456784")[0]["carrier"], "UPS");
        assert!(kinds("Référence dossier", "Dossier 6A12345678901").is_empty());

        let invoice = cards("Votre facture de décembre", "Montant HT : 41,58 €\nTotal TTC : 49,90 €\nPrélèvement le 10.");
        assert_eq!(invoice[0], json!({ "kind": "invoice", "amount": "49,90 €" }));
        assert_eq!(cards("Invoice #204", "Amount due: $1,250.00")[0]["amount"], "$1,250.00");
        assert!(kinds("Bonjour", "Le total des participants est de 12.").is_empty());
    }

    #[test]
    fn quoted_text_is_ignored() {
        let mut msg = json!({ "subject": "Re: point", "text": "D'accord.\n> à rendre avant le 15 décembre\n> code de connexion 123456" });
        annotate(&mut msg);
        assert!(msg["deadline"].is_null());
        assert!(msg["cards"].as_array().unwrap().is_empty());
    }
}
