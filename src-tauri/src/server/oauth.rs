//! Connexion par le navigateur (OAuth 2, avec PKCE) pour Microsoft et Google.
//!
//! L'application doit être déclarée chez le fournisseur, qui lui attribue un identifiant :
//! variables SIDMAIL_MS_CLIENT_ID, SIDMAIL_GOOGLE_CLIENT_ID (et SIDMAIL_GOOGLE_CLIENT_SECRET,
//! que Google demande même pour une app de bureau), lues au lancement ou fixées à la compilation.
//! Le jeton de renouvellement est rangé dans le coffre du système, à la place du mot de passe.

use anyhow::{anyhow, Context, Result};
use base64::Engine;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Microsoft,
    Google,
}

struct Endpoints {
    auth: &'static str,
    token: &'static str,
    scope: &'static str,
    /// Microsoft accepte "localhost" pour une app de bureau, Google "127.0.0.1".
    host: &'static str,
}

impl Provider {
    fn endpoints(self) -> Endpoints {
        match self {
            Provider::Microsoft => Endpoints {
                auth: "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
                token: "https://login.microsoftonline.com/common/oauth2/v2.0/token",
                scope: "https://outlook.office.com/IMAP.AccessAsUser.All https://outlook.office.com/SMTP.Send offline_access openid email profile",
                host: "localhost",
            },
            Provider::Google => Endpoints {
                auth: "https://accounts.google.com/o/oauth2/v2/auth",
                token: "https://oauth2.googleapis.com/token",
                scope: "https://mail.google.com/ openid email profile",
                host: "127.0.0.1",
            },
        }
    }

    fn client(self) -> Option<(String, Option<String>)> {
        let env = |k: &str, built: Option<&'static str>| std::env::var(k).ok().or(built.map(String::from)).filter(|v| !v.is_empty());
        match self {
            Provider::Microsoft => env("SIDMAIL_MS_CLIENT_ID", option_env!("SIDMAIL_MS_CLIENT_ID")).map(|id| (id, None)),
            Provider::Google => env("SIDMAIL_GOOGLE_CLIENT_ID", option_env!("SIDMAIL_GOOGLE_CLIENT_ID"))
                .map(|id| (id, env("SIDMAIL_GOOGLE_CLIENT_SECRET", option_env!("SIDMAIL_GOOGLE_CLIENT_SECRET")))),
        }
    }

    pub fn name(self) -> &'static str {
        match self { Provider::Microsoft => "Microsoft", Provider::Google => "Google" }
    }

    /// Fournisseur de messagerie préréglé correspondant (serveurs IMAP / SMTP).
    pub fn preset(self) -> &'static str {
        match self { Provider::Microsoft => "outlook", Provider::Google => "gmail" }
    }
}

pub fn configured(p: Provider) -> bool {
    p.client().is_some()
}

// ---- Démarrage de la connexion -------------------------------------------------------------

struct Pending {
    provider: Provider,
    verifier: String,
    redirect: String,
    created: Instant,
}

/// Connexions en cours, par "state" (valeur aléatoire liée à chaque tentative).
static PENDING: Mutex<Option<HashMap<String, Pending>>> = Mutex::new(None);

fn random(n: usize) -> String {
    use rand::Rng;
    rand::rng().sample_iter(&rand::distr::Alphanumeric).take(n).map(char::from).collect()
}

/// Adresse à ouvrir dans le navigateur, et identifiant de la tentative.
pub fn start(provider: Provider, port: u16, login_hint: Option<&str>) -> Result<(String, String)> {
    let (client_id, _) = provider.client().ok_or_else(|| {
        anyhow!("{} ({})", crate::server::i18n::tr("Connexion par le navigateur non configurée dans cette version de SidMail, identifiant d'application manquant", "Browser sign-in is not configured in this build of SidMail, application ID missing"), provider.name())
    })?;
    let e = provider.endpoints();
    let verifier = random(64);
    let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let state = random(32);
    let redirect = format!("http://{}:{port}/oauth/callback", e.host);
    let mut url = reqwest::Url::parse(e.auth)?;
    url.query_pairs_mut()
        .append_pair("client_id", &client_id)
        .append_pair("response_type", "code")
        .append_pair("redirect_uri", &redirect)
        .append_pair("scope", e.scope)
        .append_pair("state", &state)
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("prompt", "select_account");
    if provider == Provider::Google {
        url.query_pairs_mut().append_pair("access_type", "offline");
    }
    if let Some(hint) = login_hint.filter(|h| !h.is_empty()) {
        url.query_pairs_mut().append_pair("login_hint", hint);
    }
    let mut pending = PENDING.lock().unwrap();
    let map = pending.get_or_insert_with(HashMap::new);
    map.retain(|_, p| p.created.elapsed() < Duration::from_secs(15 * 60));
    map.insert(state.clone(), Pending { provider, verifier, redirect, created: Instant::now() });
    Ok((url.to_string(), state))
}

// ---- Jetons -----------------------------------------------------------------------------

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: Option<u64>,
    id_token: Option<String>,
}

pub struct Granted {
    pub provider: Provider,
    pub email: String,
    pub name: String,
    pub refresh_token: String,
    pub access_token: String,
    pub expires_in: u64,
}

async fn token_request(provider: Provider, params: &[(&str, &str)]) -> Result<TokenResponse> {
    let (client_id, secret) = provider.client().ok_or_else(|| anyhow!("{} ({})", crate::server::i18n::tr("Connexion non configurée", "Sign-in not configured"), provider.name()))?;
    let mut form: Vec<(&str, &str)> = params.to_vec();
    form.push(("client_id", &client_id));
    if let Some(s) = &secret {
        form.push(("client_secret", s));
    }
    let body = form.iter().map(|(k, v)| format!("{k}={}", percent_encoding::utf8_percent_encode(v, percent_encoding::NON_ALPHANUMERIC))).collect::<Vec<_>>().join("&");
    let res = reqwest::Client::new()
        .post(provider.endpoints().token)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(body)
        .timeout(Duration::from_secs(20))
        .send()
        .await?;
    let status = res.status();
    let text = res.text().await?;
    if !status.is_success() {
        return Err(anyhow!("{} refuse la connexion : {}", provider.name(), text.chars().take(300).collect::<String>()));
    }
    serde_json::from_str(&text).context(crate::server::i18n::tr("Réponse inattendue du fournisseur", "Unexpected response from the provider"))
}

/// Lit l'adresse et le nom dans le jeton d'identité (déjà transmis par le fournisseur en HTTPS).
fn identity(id_token: Option<&str>) -> (String, String) {
    let claims: serde_json::Value = id_token
        .and_then(|t| t.split('.').nth(1))
        .and_then(|p| base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(p.trim_end_matches('=')).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let email = claims["email"].as_str().or(claims["preferred_username"].as_str()).unwrap_or("").to_lowercase();
    (email, claims["name"].as_str().unwrap_or("").to_string())
}

/// Retour du navigateur : échange du code contre les jetons.
pub async fn finish(state: &str, code: &str) -> Result<Granted> {
    let pending = PENDING.lock().unwrap().as_mut().and_then(|m| m.remove(state)).ok_or_else(|| anyhow!(crate::server::i18n::tr("Tentative de connexion inconnue ou expirée", "Unknown or expired sign-in attempt")))?;
    let t = token_request(pending.provider, &[
        ("grant_type", "authorization_code"),
        ("code", code),
        ("redirect_uri", &pending.redirect),
        ("code_verifier", &pending.verifier),
    ])
    .await?;
    let (email, name) = identity(t.id_token.as_deref());
    if email.is_empty() {
        return Err(anyhow!(crate::server::i18n::tr("Le fournisseur n'a pas communiqué l'adresse e-mail du compte", "The provider did not share the account email address")));
    }
    let refresh_token = t.refresh_token.ok_or_else(|| anyhow!(crate::server::i18n::tr("Le fournisseur n'a pas accordé d'accès durable (jeton de renouvellement absent)", "The provider did not grant lasting access (no refresh token)")))?;
    Ok(Granted { provider: pending.provider, email, name, refresh_token, access_token: t.access_token, expires_in: t.expires_in.unwrap_or(3600) })
}

/// Jetons d'accès en mémoire, renouvelés une minute avant expiration.
static ACCESS: Mutex<Option<HashMap<String, (String, Instant)>>> = Mutex::new(None);

pub fn remember(account_id: &str, access_token: &str, expires_in: u64) {
    let valid_until = Instant::now() + Duration::from_secs(expires_in.saturating_sub(60));
    ACCESS.lock().unwrap().get_or_insert_with(HashMap::new).insert(account_id.to_string(), (access_token.to_string(), valid_until));
}

/// Jeton d'accès valide pour le compte (renouvelé si besoin). Renvoie aussi un éventuel
/// nouveau jeton de renouvellement à enregistrer (Microsoft les fait tourner).
pub async fn access_token(account_id: &str, provider: Provider, refresh_token: &str) -> Result<(String, Option<String>)> {
    if let Some((token, until)) = ACCESS.lock().unwrap().as_ref().and_then(|m| m.get(account_id).cloned()) {
        if Instant::now() < until {
            return Ok((token, None));
        }
    }
    let t = token_request(provider, &[("grant_type", "refresh_token"), ("refresh_token", refresh_token)]).await?;
    remember(account_id, &t.access_token, t.expires_in.unwrap_or(3600));
    Ok((t.access_token, t.refresh_token.filter(|r| r != refresh_token)))
}

/// Réponse XOAUTH2 pour IMAP.
pub struct XOAuth2 {
    pub user: String,
    pub token: String,
}

impl async_imap::Authenticator for XOAuth2 {
    type Response = String;
    fn process(&mut self, _challenge: &[u8]) -> String {
        format!("user={}\x01auth=Bearer {}\x01\x01", self.user, self.token)
    }
}
