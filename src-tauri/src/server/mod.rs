//! Serveur local de SidMail, réservé à la fenêtre de l'app
//! (127.0.0.1, port aléatoire, jeton secret par lancement transmis en cookie).
//! Plusieurs comptes : chaque requête désigne le sien (en-tête X-Account ou paramètre ?account=),
//! le premier compte sert par défaut.

pub mod config;
mod contacts;
mod followups;
mod assist;
mod insights;
pub mod imap;
mod mailer;
mod messages;
mod mime;
pub mod oauth;
mod outbox;
mod providers;
mod rules;
mod senders;
pub mod i18n;
mod settings;
mod snooze;
mod store;
#[cfg(test)]
mod tests;

use axum::extract::{FromRequestParts, Path, Query, Request, State};
use axum::http::request::Parts;
use axum::http::{header, HeaderMap, StatusCode};
use axum::middleware::{self, Next};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use imap::{Imap, Kind};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{broadcast, RwLock};

pub use mime::Person;

/// Un compte connecté et ce qui lui est propre.
pub struct App {
    pub id: String,
    pub imap: Imap,
    cache: messages::Caches,
    /// Faut-il copier les envois dans « Envoyés » ? Découvert au premier envoi si inconnu.
    sent_copy: std::sync::Mutex<Option<bool>>,
    tasks: std::sync::Mutex<Vec<tokio::task::JoinHandle<()>>>,
    // Données communes à tous les comptes.
    settings: Arc<store::JsonStore<settings::Settings>>,
    contacts: Arc<contacts::Contacts>,
    outbox: Arc<store::JsonStore<outbox::Data>>,
    snoozes: Arc<store::JsonStore<snooze::Data>>,
    followups: Arc<store::JsonStore<followups::Data>>,
    /// Expéditeurs déjà vus dans la boîte de réception de ce compte.
    senders: store::JsonStore<senders::Data>,
}

impl App {
    /// Nom affiché sur les envois : celui du compte, sinon celui des réglages.
    fn display_name(&self) -> String {
        let n = self.imap.account.name.trim();
        if n.is_empty() { self.settings.get().display_name } else { n.to_string() }
    }
}

/// Liens vers l'application de bureau (lancement au démarrage).
pub trait Host: Send + Sync {
    fn set_autostart(&self, enabled: bool);
    /// Télécharge et installe la mise à jour disponible, puis relance l'app.
    /// Version plus récente disponible, s'il y en a une.
    fn check_update(&self) -> std::pin::Pin<Box<dyn std::future::Future<Output = anyhow::Result<Option<String>>> + Send + '_>>;
    fn install_update(&self) -> std::pin::Pin<Box<dyn std::future::Future<Output = anyhow::Result<()>> + Send + '_>>;
}

#[derive(Clone)]
pub struct Shared {
    apps: Arc<RwLock<Vec<Arc<App>>>>,
    settings: Arc<store::JsonStore<settings::Settings>>,
    contacts: Arc<contacts::Contacts>,
    outbox: Arc<store::JsonStore<outbox::Data>>,
    snoozes: Arc<store::JsonStore<snooze::Data>>,
    followups: Arc<store::JsonStore<followups::Data>>,
    /// Version plus récente disponible (mise à jour automatique).
    pub update: Arc<std::sync::Mutex<Option<String>>>,
    token: Arc<String>,
    port: u16,
    host: Arc<dyn Host>,
    /// Événements de tous les comptes, relayés vers l'interface et les notifications natives.
    pub events: broadcast::Sender<Value>,
}

impl Shared {
    async fn find(&self, id: Option<&str>) -> Option<Arc<App>> {
        let apps = self.apps.read().await;
        match id.filter(|i| !i.is_empty()) {
            Some(id) => apps.iter().find(|a| a.id == id).cloned(),
            None => apps.first().cloned(),
        }
    }

    /// Messages non lus des boîtes de réception de tous les comptes (None sans compte).
    pub async fn inbox_unseen(&self) -> Option<u32> {
        let apps = self.apps.read().await.clone();
        if apps.is_empty() {
            return None;
        }
        let mut total = 0;
        for app in apps {
            total += app.imap.status("INBOX").await.map(|(unseen, _)| unseen).unwrap_or(0);
        }
        Some(total)
    }

    /// Parmi ces nouveaux messages, ceux à annoncer maintenant (heures calmes et expéditeurs prioritaires compris).
    pub async fn notifiable(&self, messages: Vec<Value>) -> Vec<Value> {
        use chrono::Timelike;
        let now = chrono::Local::now();
        self.settings.get().notifiable(messages, now.hour() * 60 + now.minute())
    }

    /// Notifications activées, et hors des heures calmes.
    pub async fn notifications_enabled(&self) -> bool {
        use chrono::Timelike;
        let now = chrono::Local::now();
        self.settings.get().notifies_at(now.hour() * 60 + now.minute())
    }
}

/// Compte visé par la requête.
struct Acc(Arc<App>);

impl FromRequestParts<Shared> for Acc {
    type Rejection = ApiError;
    async fn from_request_parts(parts: &mut Parts, s: &Shared) -> Result<Self, ApiError> {
        let from_header = parts.headers.get("x-account").and_then(|v| v.to_str().ok()).map(String::from);
        let from_query = parts.uri.query().and_then(|q| {
            q.split('&')
                .find_map(|kv| kv.strip_prefix("account="))
                .map(|v| percent_encoding::percent_decode_str(v).decode_utf8_lossy().into_owned())
        });
        s.find(from_header.or(from_query).as_deref())
            .await
            .map(Acc)
            .ok_or_else(|| ApiError(StatusCode::UNAUTHORIZED, crate::server::i18n::tr("Connexion requise", "Sign-in required").into()))
    }
}

// ---- Erreurs ---------------------------------------------------------------------------

struct ApiError(StatusCode, String);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "error": i18n::punct(self.1) }))).into_response()
    }
}

impl From<anyhow::Error> for ApiError {
    fn from(e: anyhow::Error) -> Self {
        eprintln!("[api] {e:#}");
        ApiError(StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}"))
    }
}

fn bad(msg: &str) -> ApiError {
    ApiError(StatusCode::BAD_REQUEST, msg.to_string())
}

type ApiResult<T = Json<Value>> = Result<T, ApiError>;

// ---- Démarrage -------------------------------------------------------------------------

async fn open_app(shared: &Shared, account: config::Account) -> Arc<App> {
    shared.contacts.register_me(&account.user);
    let app = Arc::new(App {
        id: account.id.clone(),
        sent_copy: std::sync::Mutex::new(account.sent_copy),
        imap: Imap::new(account.clone()),
        cache: messages::Caches::new(&account.id),
        tasks: std::sync::Mutex::new(vec![]),
        settings: shared.settings.clone(),
        contacts: shared.contacts.clone(),
        outbox: shared.outbox.clone(),
        snoozes: shared.snoozes.clone(),
        followups: shared.followups.clone(),
        senders: senders::store(&account.id),
    });
    // Les événements du compte sont relayés vers le canal commun, marqués de son identifiant.
    let mut rx = app.imap.events.subscribe();
    let (tx, id) = (shared.events.clone(), app.id.clone());
    let rules_app = app.clone();
    let relay = tokio::spawn(async move {
        while let Ok(mut e) = rx.recv().await {
            // Nouveaux messages : les règles automatiques passent d'abord, et ce qu'elles ont rangé n'est pas annoncé.
            if e["type"] == "new" && e["folder"] == "INBOX" {
                let list = e["messages"].as_array().cloned().unwrap_or_default();
                let uids: Vec<u32> = list.iter().filter_map(|m| m["uid"].as_u64()).map(|u| u as u32).collect();
                let quiet = rules::apply(&rules_app, &uids).await;
                if !quiet.is_empty() {
                    let kept: Vec<Value> = list.into_iter().filter(|m| !quiet.contains(&(m["uid"].as_u64().unwrap_or(0) as u32))).collect();
                    e = if kept.is_empty() {
                        json!({ "type": "changed", "folder": "INBOX" })
                    } else {
                        json!({ "type": "new", "folder": "INBOX", "count": kept.len(), "latest": kept.last(), "messages": kept })
                    };
                }
            }
            if e["type"] == "new" && e["folder"] == "INBOX" {
                let _ = senders::sync(&rules_app).await;
            }
            e["account"] = json!(id);
            let _ = tx.send(e);
        }
    });
    let seed_app = app.clone();
    let tasks = vec![
        relay,
        tokio::spawn(imap::watch(account.clone(), app.imap.events.clone())),
        tokio::spawn(outbox::run(app.clone())),
        tokio::spawn(snooze::run(app.clone())),
        tokio::spawn(followups::run(app.clone())),
        tokio::spawn(async move {
            // Tâches de fond du démarrage : dossiers spéciaux à jour, copie locale bornée, carnet d'adresses.
            let _ = seed_app.imap.refresh_special().await;
            seed_app.cache.prune_disk();
            if let Err(e) = senders::sync(&seed_app).await {
                eprintln!("[expéditeurs] {e:#}");
            }
            seed_app.contacts.seed(&seed_app.imap).await
        }),
    ];
    *app.tasks.lock().unwrap() = tasks;
    let mut apps = shared.apps.write().await;
    if let Some(old) = apps.iter().position(|a| a.id == app.id) {
        let old = apps.remove(old);
        for t in old.tasks.lock().unwrap().drain(..) {
            t.abort();
        }
    }
    apps.push(app.clone());
    app
}

/// Lance le serveur et renvoie l'adresse à ouvrir dans la fenêtre.
pub async fn start(host: Arc<dyn Host>) -> anyhow::Result<(String, Shared)> {
    use rand::Rng;
    let token: String = rand::rng().sample_iter(&rand::distr::Alphanumeric).take(48).map(char::from).collect();
    let (events, _) = broadcast::channel(128);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    let shared = Shared {
        port,
        apps: Arc::new(RwLock::new(vec![])),
        settings: Arc::new(store::JsonStore::open("settings.json")),
        contacts: Arc::new(contacts::Contacts::new()),
        outbox: Arc::new(outbox::store()),
        snoozes: Arc::new(snooze::store()),
        followups: Arc::new(followups::store()),
        update: Default::default(),
        token: Arc::new(token.clone()),
        host,
        events,
    };
    i18n::set(&shared.settings.get().language);
    let accounts = config::load_accounts();
    if !accounts.is_empty() {
        shared.host.set_autostart(shared.settings.get().launch_at_startup);
    }
    for account in accounts {
        open_app(&shared, account).await;
    }
    let router = routes(shared.clone());
    // "localhost" peut désigner l'IPv6 locale : retour de connexion Microsoft (OAuth) sur les deux.
    if let Ok(v6) = tokio::net::TcpListener::bind(("::1", port)).await {
        let r = router.clone();
        tokio::spawn(async move { axum::serve(v6, r).await.ok() });
    }
    tokio::spawn(async move { axum::serve(listener, router).await.ok() });
    let url = format!("http://127.0.0.1:{port}/auth?t={token}");
    if cfg!(debug_assertions) {
        eprintln!("[dev] SidMail sur {url}");
    }
    Ok((url, shared))
}

// ---- Routes ----------------------------------------------------------------------------

fn routes(shared: Shared) -> Router {
    let api = Router::new()
        .route("/bootstrap", get(bootstrap))
        .route("/login", post(login))
        .route("/discover", post(discover))
        .route("/accounts", get(list_accounts))
        .route("/oauth/start", post(oauth_start))
        .route("/oauth/status", get(oauth_status))
        .route("/accounts/{id}", delete(remove_account))
        .route("/settings", put(save_settings))
        .route("/folders", get(folders).post(create_folder).patch(rename_folder).delete(delete_folder))
        .route("/folders/empty", post(empty_folder))
        .route("/folders/read", post(read_folder))
        .route("/messages", get(list_messages))
        .route("/unified", get(unified))
        .route("/all", get(all_mail))
        .route("/messages/{uid}", get(read_message))
        .route("/messages/{uid}/attachments/{index}", get(get_attachment))
        .route("/messages/{uid}/raw", get(get_raw))
        .route("/actions", post(actions))
        .route("/send", post(send))
        .route("/outbox", get(list_outbox))
        .route("/outbox/{id}", delete(cancel_outbox))
        .route("/outbox/{id}/send", post(send_outbox_now))
        .route("/drafts", post(save_draft))
        .route("/drafts/{uid}", delete(delete_draft))
        .route("/thread", get(thread))
        .route("/search", get(search))
        .route("/snoozes", get(list_snoozes))
        .route("/snooze", post(do_snooze))
        .route("/unsnooze", post(do_unsnooze))
        .route("/contacts", get(contacts))
        .route("/invite/reply", post(invite_reply))
        .route("/followups", get(list_followups).delete(remove_followup))
        .route("/update/install", post(install_update))
        .route("/update/check", post(check_update))
        .route("/rules/run", post(run_rules))
        .route("/senders", get(list_senders))
        .route("/senders/trash", post(trash_sender))
        .route("/assist/key", put(assist_key))
        .route("/assist/test", post(assist_test))
        .route("/assist/summarize", post(assist_summarize))
        .route("/assist/reply", post(assist_reply))
        .route("/assist/search", post(assist_search))
        .route("/assist/translate", post(assist_translate))
        .route("/assist/rewrite", post(assist_rewrite))
        .route("/events", get(events));
    Router::new()
        .nest("/api", api)
        .route("/auth", get(auth))
        .route("/oauth/callback", get(oauth_callback))
        .fallback(static_file)
        .layer(axum::extract::DefaultBodyLimit::max(60 * 1024 * 1024))
        .layer(middleware::from_fn_with_state(shared.clone(), guard))
        .with_state(shared)
}

/// Seule la fenêtre de l'app (qui a reçu le jeton) peut parler au serveur.
async fn guard(State(s): State<Shared>, req: Request, next: Next) -> Response {
    // Le retour de connexion arrive du navigateur du système (sans cookie) : protégé par son "state".
    if req.uri().path() == "/auth" || req.uri().path() == "/oauth/callback" {
        return next.run(req).await;
    }
    let expected = format!("sidmail_{}={}", s.port, s.token);
    let ok = req.headers().get_all(header::COOKIE).iter().filter_map(|v| v.to_str().ok()).any(|c| c.split(';').any(|p| p.trim() == expected));
    if ok { next.run(req).await } else { StatusCode::FORBIDDEN.into_response() }
}

async fn auth(State(s): State<Shared>, Query(q): Query<HashMap<String, String>>) -> Response {
    if q.get("t").map(String::as_str) != Some(s.token.as_str()) {
        return StatusCode::FORBIDDEN.into_response();
    }
    // Le nom du cookie contient le port : les cookies sont partagés entre ports d'une même machine,
    // et une autre instance (version de test) ne doit pas écraser celui-ci.
    let cookie = format!("sidmail_{}={}; HttpOnly; SameSite=Strict; Path=/", s.port, s.token);
    ([(header::SET_COOKIE, cookie)], Redirect::to("/")).into_response()
}

#[derive(rust_embed::Embed)]
#[folder = "../dist"]
struct Assets;

async fn static_file(req: Request) -> Response {
    let path = req.uri().path().trim_start_matches('/');
    let (file, name) = match Assets::get(path) {
        Some(f) if !path.is_empty() => (f, path.to_string()),
        _ => match Assets::get("index.html") { Some(f) => (f, "index.html".into()), None => return StatusCode::NOT_FOUND.into_response() },
    };
    let mime = mime_guess::from_path(&name).first_or_octet_stream();
    let cache = if name.starts_with("assets/") { "public, max-age=31536000, immutable" } else { "no-cache" };
    ([(header::CONTENT_TYPE, mime.to_string()), (header::CACHE_CONTROL, cache.to_string())], file.data).into_response()
}

// ---- Session et comptes -------------------------------------------------------------

async fn bootstrap(State(s): State<Shared>) -> ApiResult {
    let apps = s.apps.read().await.clone();
    if apps.is_empty() {
        return Ok(Json(json!({ "needsLogin": true, "native": true, "settings": s.settings.get() })));
    }
    let mut accounts = vec![];
    for app in &apps {
        let a = &app.imap.account;
        let special = app.imap.special().await.unwrap_or_default();
        accounts.push(json!({ "id": app.id, "user": a.user, "name": app.display_name(), "provider": a.provider, "special": special }));
    }
    Ok(Json(json!({
        "accounts": accounts,
        // Compatibilité : premier compte.
        "user": accounts[0]["user"], "special": accounts[0]["special"],
        "settings": s.settings.get(), "native": true,
        "update": s.update.lock().unwrap().clone(),
        "version": env!("CARGO_PKG_VERSION"),
        "assistKey": assist::has_key(),
    })))
}

#[derive(Deserialize)]
struct DiscoverBody {
    email: String,
}

async fn discover(Json(b): Json<DiscoverBody>) -> ApiResult {
    let email = b.email.trim();
    if !email.contains('@') {
        return Err(bad(crate::server::i18n::tr("Adresse e-mail invalide", "Invalid email address")));
    }
    Ok(Json(json!(providers::discover(email).await)))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LoginBody {
    #[serde(alias = "user")]
    email: String,
    #[serde(alias = "pass")]
    password: String,
    #[serde(default)]
    name: String,
    username: Option<String>,
    imap: Option<config::Server>,
    smtp: Option<config::Server>,
    #[serde(default)]
    accept_invalid_certs: bool,
    provider: Option<String>,
}

/// Ajoute un compte après avoir vérifié la connexion IMAP et SMTP.
async fn login(State(s): State<Shared>, Json(b): Json<LoginBody>) -> ApiResult {
    let email = b.email.trim().to_lowercase();
    if email.is_empty() || b.password.is_empty() {
        return Err(bad(crate::server::i18n::tr("Adresse et mot de passe requis", "Email and password required")));
    }
    let preset = providers::preset_account(&email);
    let (imap_server, smtp_server) = match (b.imap, b.smtp, &preset) {
        (Some(i), Some(o), _) => (i, o),
        (_, _, Some(p)) => (p.imap.clone(), p.smtp.clone()),
        _ => return Err(bad(crate::server::i18n::tr("Serveurs IMAP et SMTP à renseigner", "IMAP and SMTP servers are required"))),
    };
    let provider = b.provider.or_else(|| preset.as_ref().and_then(|p| p.provider.clone()));
    let existing = s.apps.read().await.iter().find(|a| a.imap.account.user == email).map(|a| a.id.clone());
    let account = config::Account {
        id: existing.unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
        user: email.clone(),
        username: b.username.map(|u| u.trim().to_string()).filter(|u| !u.is_empty()).unwrap_or_else(|| email.clone()),
        name: b.name.trim().to_string(),
        sent_copy: preset.as_ref().filter(|p| p.provider == provider && p.imap == imap_server).and_then(|p| p.sent_copy),
        imap: imap_server,
        smtp: smtp_server,
        accept_invalid_certs: b.accept_invalid_certs,
        provider: provider.clone(),
        oauth: None,
        pass: b.password,
    };
    // On vérifie tout avant d'enregistrer, avec un message adapté au fournisseur.
    let hint = providers::login_hint(provider.as_deref());
    let explain = |e: anyhow::Error| {
        let auth = matches!(e.downcast_ref::<imap::ConnectError>(), Some(imap::ConnectError::Auth(_)));
        match (&hint, auth) {
            (Some(h), true) => bad(&format!("{e}. {h}")),
            _ => bad(&format!("{e:#}")),
        }
    };
    let mut session = imap::connect(&account).await.map_err(explain)?;
    let _ = session.logout().await;
    mailer::test_smtp(&account).await.map_err(|e| bad(&format!("{e:#}")))?;
    config::save_account(&account)?;
    let first = s.apps.read().await.is_empty();
    let app = open_app(&s, account).await;
    if first {
        // Premier compte : le nom saisi devient le nom affiché par défaut.
        let name = app.imap.account.name.clone();
        if !name.is_empty() {
            s.settings.update(|st| {
                if st.display_name.is_empty() {
                    st.display_name = name;
                }
            });
        }
        s.host.set_autostart(s.settings.get().launch_at_startup);
    }
    Ok(Json(json!({ "ok": true, "id": app.id })))
}

async fn list_accounts(State(s): State<Shared>) -> ApiResult {
    let apps = s.apps.read().await.clone();
    let mut out = vec![];
    for app in apps {
        let unseen = app.imap.status("INBOX").await.map(|(u, _)| u).unwrap_or(0);
        out.push(json!({ "id": app.id, "user": app.imap.account.user, "name": app.display_name(), "provider": app.imap.account.provider, "unseen": unseen }));
    }
    Ok(Json(json!(out)))
}

// ---- Connexion par le navigateur (OAuth) ---------------------------------------------------

/// Résultat des connexions par navigateur, par "state" : identifiant du compte ou erreur.
static OAUTH_RESULTS: std::sync::Mutex<Option<HashMap<String, Result<String, String>>>> = std::sync::Mutex::new(None);

#[derive(Deserialize)]
struct OAuthStart { provider: oauth::Provider, email: Option<String> }

async fn oauth_start(State(s): State<Shared>, Json(b): Json<OAuthStart>) -> ApiResult {
    let (url, state) = oauth::start(b.provider, s.port, b.email.as_deref()).map_err(|e| bad(&e.to_string()))?;
    Ok(Json(json!({ "url": url, "state": state })))
}

async fn oauth_status(Query(q): Query<HashMap<String, String>>) -> ApiResult {
    let state = q.get("state").cloned().unwrap_or_default();
    let result = OAUTH_RESULTS.lock().unwrap().as_mut().and_then(|m| m.remove(&state));
    Ok(Json(match result {
        None => json!({ "done": false }),
        Some(Ok(id)) => json!({ "done": true, "id": id }),
        Some(Err(e)) => json!({ "done": true, "error": i18n::punct(e) }),
    }))
}

async fn oauth_callback(State(s): State<Shared>, Query(q): Query<HashMap<String, String>>) -> Response {
    let state = q.get("state").cloned().unwrap_or_default();
    let result: Result<String, String> = async {
        if let Some(err) = q.get("error") {
            return Err(q.get("error_description").cloned().unwrap_or_else(|| err.clone()));
        }
        let code = q.get("code").ok_or(crate::server::i18n::tr("Réponse du fournisseur incomplète", "Incomplete response from the provider"))?;
        let g = oauth::finish(&state, code).await.map_err(|e| e.to_string())?;
        let preset = providers::preset_account_for(&g.email, g.provider.preset()).ok_or(crate::server::i18n::tr("Fournisseur inconnu", "Unknown provider"))?;
        let existing = s.apps.read().await.iter().find(|a| a.imap.account.user == g.email).map(|a| a.id.clone());
        let account = config::Account {
            id: existing.unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
            name: g.name.clone(),
            oauth: Some(g.provider),
            pass: g.refresh_token.clone(),
            ..preset
        };
        oauth::remember(&account.id, &g.access_token, g.expires_in);
        let mut session = imap::connect(&account).await.map_err(|e| format!("{e:#}"))?;
        let _ = session.logout().await;
        config::save_account(&account).map_err(|e| e.to_string())?;
        let first = s.apps.read().await.is_empty();
        let app = open_app(&s, account).await;
        if first { s.host.set_autostart(s.settings.get().launch_at_startup); }
        Ok(app.id.clone())
    }
    .await;
    let page = match &result {
        Ok(_) => (crate::server::i18n::tr("Compte ajouté", "Account added"), crate::server::i18n::tr("Tu peux fermer cet onglet et revenir dans SidMail.", "You can close this tab and go back to SidMail.")),
        Err(_) => (crate::server::i18n::tr("Connexion impossible", "Unable to sign in"), crate::server::i18n::tr("Reviens dans SidMail pour voir le détail.", "Go back to SidMail for details.")),
    };
    OAUTH_RESULTS.lock().unwrap().get_or_insert_with(HashMap::new).insert(state, result);
    let html = format!(
        "<!doctype html><meta charset=utf-8><title>SidMail</title><body style=\"font:16px system-ui;display:grid;place-content:center;height:90vh;text-align:center\"><h1 style=\"font-size:22px\">{}</h1><p>{}</p></body>",
        page.0, page.1
    );
    ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], html).into_response()
}

async fn remove_account(State(s): State<Shared>, Path(id): Path<String>) -> ApiResult {
    let removed = {
        let mut apps = s.apps.write().await;
        let i = apps.iter().position(|a| a.id == id).ok_or_else(|| bad(crate::server::i18n::tr("Compte inconnu", "Unknown account")))?;
        apps.remove(i)
    };
    for t in removed.tasks.lock().unwrap().drain(..) {
        t.abort();
    }
    config::remove_account(&id)?;
    Ok(Json(json!({ "ok": true })))
}

async fn save_settings(State(s): State<Shared>, Json(patch): Json<Value>) -> ApiResult {
    let next = s.settings.update(|cur| {
        *cur = settings::merge(cur, &patch);
        cur.clone()
    });
    if patch.get("language").is_some() {
        i18n::set(&next.language);
    }
    if patch.get("launchAtStartup").is_some() {
        s.host.set_autostart(next.launch_at_startup);
    }
    Ok(Json(serde_json::to_value(next).unwrap_or_default()))
}

// ---- Dossiers --------------------------------------------------------------------------

async fn folders(Acc(app): Acc) -> ApiResult {
    Ok(Json(json!(app.imap.folders().await?)))
}

#[derive(Deserialize)]
struct FolderBody { path: String, #[serde(rename = "newPath")] new_path: Option<String> }

async fn create_folder(Acc(app): Acc, Json(b): Json<FolderBody>) -> ApiResult {
    let path = b.path.trim();
    if path.is_empty() { return Err(bad(crate::server::i18n::tr("Nom de dossier vide", "Empty folder name"))); }
    app.imap.create(path).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn rename_folder(Acc(app): Acc, Json(b): Json<FolderBody>) -> ApiResult {
    let to = b.new_path.as_deref().map(str::trim).filter(|p| !p.is_empty()).ok_or_else(|| bad(crate::server::i18n::tr("Nouveau nom vide", "Empty new name")))?;
    app.imap.rename(&b.path, to).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn delete_folder(Acc(app): Acc, Query(q): Query<HashMap<String, String>>) -> ApiResult {
    let path = q.get("path").cloned().unwrap_or_default();
    let sp = app.imap.special().await?;
    let system = [&sp.sent, &sp.drafts, &sp.trash, &sp.junk, &sp.archive, &sp.snoozed].iter().any(|p| p.as_deref() == Some(path.as_str()));
    if path.eq_ignore_ascii_case("INBOX") || system {
        return Err(bad(crate::server::i18n::tr("Ce dossier système ne peut pas être supprimé", "This system folder cannot be deleted")));
    }
    app.imap.delete_folder(&path).await?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct FolderOnly { folder: String }

/// Marque comme lus tous les messages non lus d'un dossier.
async fn read_folder(Acc(app): Acc, Json(b): Json<FolderOnly>) -> ApiResult {
    let unseen = app.imap.uid_search(&b.folder, "UNSEEN").await?;
    // Par lots : la liste des identifiants doit tenir dans une commande.
    for chunk in unseen.chunks(400) {
        app.imap.store_flags(&b.folder, chunk, true, "\\Seen").await?;
    }
    Ok(Json(json!({ "ok": true, "count": unseen.len() })))
}

async fn empty_folder(Acc(app): Acc, Json(b): Json<FolderOnly>) -> ApiResult {
    let sp = app.imap.special().await?;
    if ![sp.trash.as_deref(), sp.junk.as_deref()].contains(&Some(b.folder.as_str())) {
        return Err(bad(crate::server::i18n::tr("Seuls la corbeille et le spam peuvent être vidés", "Only trash and spam can be emptied")));
    }
    let uids = app.imap.uid_search(&b.folder, "ALL").await?;
    if !uids.is_empty() { app.imap.delete(&b.folder, &uids).await?; }
    Ok(Json(json!({ "ok": true })))
}

// ---- Messages --------------------------------------------------------------------------

fn folder_of(q: &HashMap<String, String>) -> String {
    q.get("folder").cloned().unwrap_or_else(|| "INBOX".into())
}

async fn list_messages(Acc(app): Acc, Query(q): Query<HashMap<String, String>>) -> ApiResult {
    let page = q.get("page").and_then(|p| p.parse().ok()).unwrap_or(0);
    let folder = folder_of(&q);
    let mut res = app.cache.list(&app.imap, &folder, page, q.get("q").map(String::as_str).unwrap_or(""), q.get("filter").map(String::as_str).unwrap_or("")).await?;
    if let Some(list) = res["messages"].as_array_mut() {
        let froms: Vec<Person> = list.iter().filter_map(|m| serde_json::from_value(m["from"].clone()).ok()).collect();
        app.contacts.add(froms.iter(), 0.1);
        if folder == "INBOX" {
            senders::mark(&app, list);
        }
        list.iter_mut().for_each(insights::annotate_summary);
    }
    Ok(Json(res))
}

/// Boîte unifiée : boîtes de réception de tous les comptes, fusionnées par date.
async fn unified(State(s): State<Shared>, Query(q): Query<HashMap<String, String>>) -> ApiResult {
    let apps = s.apps.read().await.clone();
    Ok(Json(merged(apps.into_iter().map(|a| (a, "INBOX".to_string())).collect(), &q).await))
}

/// Tous les mails d'un compte : ses dossiers fusionnés par date, sans corbeille, spam, brouillons,
/// envoyés (ni leurs doublons, comme "Trash" à côté de "Deleted Items"), rappels ni dossiers masqués.
async fn all_mail(Acc(app): Acc, Query(q): Query<HashMap<String, String>>) -> ApiResult {
    use imap::Kind;
    let sp = app.imap.special().await?;
    let skip = [sp.trash, sp.junk, sp.drafts, sp.sent, sp.all, sp.snoozed];
    let hidden = app.settings.get().hidden_folders;
    let set_aside = |p: &String| {
        let leaf = p.rsplit('/').next().unwrap_or(p);
        skip.contains(&Some(p.clone())) || hidden.contains(p) || [Kind::Sent, Kind::Drafts, Kind::Trash, Kind::Junk].iter().any(|k| k.matches_name(leaf))
    };
    let folders = app.imap.folder_paths().await?.into_iter().filter(|p| !set_aside(p));
    Ok(Json(merged(folders.map(|f| (app.clone(), f)).collect(), &q).await))
}

/// Index de la dernière vue fusionnée parcourue (clé, puis (source, uid) du plus récent au plus ancien) :
/// construit à la première page, il sert aux suivantes sans réinterroger chaque dossier.
static INDEX: std::sync::Mutex<Option<(String, Vec<(usize, u32)>)>> = std::sync::Mutex::new(None);

/// Fusion par date de réception de plusieurs dossiers (éventuellement de comptes différents), une page à la fois.
/// "offsets" ({"pos": n}) indique où reprendre ; la réponse renvoie la position suivante.
async fn merged(sources: Vec<(Arc<App>, String)>, q: &HashMap<String, String>) -> Value {
    let offsets: HashMap<String, usize> = q.get("offsets").and_then(|o| serde_json::from_str(o).ok()).unwrap_or_default();
    let pos = offsets.get("pos").copied().unwrap_or(0);
    let query = q.get("q").cloned().unwrap_or_default();
    let filter = q.get("filter").cloned().unwrap_or_default();
    let names: Vec<String> = sources.iter().map(|(app, f)| format!("{}|{f}", app.id)).collect();
    let key = format!("{query}\n{filter}\n{}", names.join("\n"));

    let cached = if pos > 0 { INDEX.lock().unwrap().clone().filter(|(k, _)| *k == key).map(|(_, v)| v) } else { None };
    let index = match cached {
        Some(index) => index,
        None => {
            // Dates de réception de tous les messages, deux dossiers à la fois.
            let per_source = futures::future::join_all(sources.iter().enumerate().map(|(i, (app, folder))| {
                let criteria = messages::criteria(&app.imap, &query, &filter);
                async move { app.imap.dated(folder, &criteria, i % 2 == 1).await }
            }))
            .await;
            let mut all: Vec<(usize, u32, i64)> = vec![];
            for (i, r) in per_source.into_iter().enumerate() {
                match r {
                    Ok(dates) => all.extend(dates.into_iter().map(|(uid, d)| (i, uid, d))),
                    Err(e) => eprintln!("[fusion] {}: {e:#}", sources[i].1),
                }
            }
            all.sort_by(|a, b| b.2.cmp(&a.2));
            let index: Vec<(usize, u32)> = all.into_iter().map(|(i, uid, _)| (i, uid)).collect();
            *INDEX.lock().unwrap() = Some((key, index.clone()));
            index
        }
    };
    let picks = &index[pos.min(index.len())..(pos + messages::PAGE_SIZE).min(index.len())];

    // Aperçus des messages retenus, deux dossiers à la fois.
    let wanted: Vec<(usize, Vec<u32>)> = (0..sources.len())
        .map(|i| (i, picks.iter().filter(|p| p.0 == i).map(|p| p.1).collect::<Vec<u32>>()))
        .filter(|(_, uids)| !uids.is_empty())
        .collect();
    let read = futures::future::join_all(wanted.iter().enumerate().map(|(n, (i, uids))| {
        let (app, folder) = &sources[*i];
        async move { (*i, app.cache.summaries_on(&app.imap, folder, uids, n % 2 == 1).await) }
    }))
    .await;
    let mut summaries: HashMap<(usize, u32), messages::Summary> = HashMap::new();
    for (i, r) in read {
        match r {
            Ok(list) => summaries.extend(list.into_iter().map(|m| ((i, m.uid), m))),
            Err(e) => eprintln!("[fusion] {}: {e:#}", sources[i].1),
        }
    }
    let mut out = vec![];
    for &(i, uid) in picks {
        let Some(m) = summaries.remove(&(i, uid)) else { continue };
        let app = &sources[i].0;
        let mut v = serde_json::to_value(&m).unwrap_or_default();
        if m.folder == "INBOX" {
            senders::mark(app, std::slice::from_mut(&mut v));
        }
        insights::annotate_summary(&mut v);
        v["account"] = json!(app.id);
        out.push(v);
    }
    let next = pos + picks.len();
    json!({ "total": index.len(), "hasMore": next < index.len(), "messages": out, "offsets": { "pos": next } })
}

async fn read_message(Acc(app): Acc, Path(uid): Path<u32>, Query(q): Query<HashMap<String, String>>) -> ApiResult {
    let folder = folder_of(&q);
    let mut msg = app.cache.read(&app.imap, &folder, uid).await?;
    // peek : préchargement, la lecture ne marque pas le message comme lu.
    if !q.contains_key("peek") && msg["seen"] == json!(false) && msg["draft"] == json!(false) {
        app.imap.store_flags(&folder, &[uid], true, "\\Seen").await?;
        msg["seen"] = json!(true);
    }
    insights::annotate(&mut msg);
    Ok(Json(msg))
}

/// Message d'origine : affiché en texte (voir l'original) ou téléchargé en .eml.
async fn get_raw(Acc(app): Acc, Path(uid): Path<u32>, Query(q): Query<HashMap<String, String>>) -> Result<Response, ApiError> {
    let (raw, _) = app.cache.raw(&app.imap, &folder_of(&q), uid).await?;
    let mut headers = HeaderMap::new();
    if q.contains_key("download") {
        headers.insert(header::CONTENT_TYPE, header::HeaderValue::from_static("message/rfc822"));
        headers.insert(header::CONTENT_DISPOSITION, header::HeaderValue::from_static("attachment; filename=\"message.eml\""));
    } else {
        // Texte brut : rien n'est interprété par le navigateur.
        headers.insert(header::CONTENT_TYPE, header::HeaderValue::from_static("text/plain; charset=utf-8"));
        headers.insert("X-Content-Type-Options", header::HeaderValue::from_static("nosniff"));
    }
    Ok((headers, raw).into_response())
}

async fn get_attachment(Acc(app): Acc, Path((uid, index)): Path<(u32, usize)>, Query(q): Query<HashMap<String, String>>) -> Result<Response, ApiError> {
    let a = app.cache.attachment(&app.imap, &folder_of(&q), uid, index).await?.ok_or_else(|| ApiError(StatusCode::NOT_FOUND, crate::server::i18n::tr("Pièce jointe introuvable", "Attachment not found").into()))?;
    // Affichage dans l'app réservé aux formats inoffensifs : une pièce jointe HTML ou SVG ouverte telle quelle
    // s'exécuterait avec les droits de l'application.
    let ct = a.content_type.to_lowercase();
    let safe = matches!(ct.as_str(), "image/png" | "image/jpeg" | "image/gif" | "image/webp" | "image/bmp" | "application/pdf" | "text/plain");
    let disposition = if q.contains_key("inline") && safe { "inline" } else { "attachment" };
    let encoded = percent_encoding::utf8_percent_encode(&a.filename, percent_encoding::NON_ALPHANUMERIC).to_string();
    let mut headers = HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, a.content_type.parse().unwrap_or(header::HeaderValue::from_static("application/octet-stream")));
    headers.insert(header::CONTENT_DISPOSITION, format!("{disposition}; filename*=UTF-8''{encoded}").parse().unwrap());
    headers.insert("X-Content-Type-Options", header::HeaderValue::from_static("nosniff"));
    if ct != "application/pdf" {
        headers.insert("Content-Security-Policy", header::HeaderValue::from_static("sandbox"));
    }
    Ok((headers, a.bytes).into_response())
}

#[derive(Deserialize)]
struct ActionBody { folder: String, #[serde(default)] uids: Vec<u32>, action: String, to: Option<String> }

/// Actions groupées : lu / non lu / suivi / déplacer / archiver / spam / supprimer.
async fn actions(Acc(app): Acc, body: axum::body::Bytes) -> ApiResult {
    // Accepte aussi les envois de dernière seconde (sendBeacon) quel que soit leur type déclaré.
    let b: ActionBody = serde_json::from_slice(&body).map_err(|_| bad(crate::server::i18n::tr("Requête invalide", "Invalid request")))?;
    if b.uids.is_empty() { return Err(bad(crate::server::i18n::tr("Aucun message sélectionné", "No message selected"))); }
    let (f, u) = (b.folder.as_str(), b.uids.as_slice());
    let mut target: Option<String> = None;
    match b.action.as_str() {
        "read" => app.imap.store_flags(f, u, true, "\\Seen").await?,
        "unread" => app.imap.store_flags(f, u, false, "\\Seen").await?,
        "flag" => app.imap.store_flags(f, u, true, "\\Flagged").await?,
        "unflag" => app.imap.store_flags(f, u, false, "\\Flagged").await?,
        action => {
            target = match action {
                "move" => Some(b.to.clone().ok_or_else(|| bad(crate::server::i18n::tr("Dossier de destination manquant", "Missing destination folder")))?),
                "archive" => Some(app.imap.ensure(Kind::Archive).await?),
                "spam" => Some(app.imap.ensure(Kind::Junk).await?),
                "notspam" => Some("INBOX".into()),
                "delete" => { let trash = app.imap.ensure(Kind::Trash).await?; (trash != f).then_some(trash) }
                other => return Err(bad(&format!("{} : {other}", crate::server::i18n::tr("Action inconnue", "Unknown action")))),
            };
            match &target {
                Some(t) => app.imap.move_to(f, u, t).await?,
                None => app.imap.delete(f, u).await?, // déjà dans la corbeille : suppression définitive
            }
        }
    }
    app.cache.forget(f, u);
    Ok(Json(json!({ "ok": true, "target": target })))
}

// ---- Envoi, file d'envoi, brouillons ------------------------------------------------------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SendBody { #[serde(flatten)] draft: mime::Draft, send_at: Option<i64> }

/// sendAt absent : envoi immédiat. Sinon le message attend dans la file (annulable d'ici là).
async fn send(Acc(app): Acc, Json(b): Json<SendBody>) -> ApiResult {
    let draft = b.draft.normalize();
    if draft.recipients().is_empty() { return Err(bad(crate::server::i18n::tr("Ajoute au moins un destinataire", "Add at least one recipient"))); }
    if let Some(at) = b.send_at.filter(|t| *t > chrono::Utc::now().timestamp_millis()) {
        return Ok(Json(json!({ "ok": true, "queued": outbox::enqueue(&app, draft, at) })));
    }
    mailer::send_now(&app, &draft).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn list_outbox(Acc(app): Acc) -> ApiResult {
    Ok(Json(json!(outbox::list(&app))))
}

async fn cancel_outbox(Acc(app): Acc, Path(id): Path<String>) -> ApiResult {
    match outbox::cancel(&app, &id) {
        Some(draft) => Ok(Json(json!({ "ok": true, "draft": draft }))),
        None => Err(ApiError(StatusCode::CONFLICT, crate::server::i18n::tr("Trop tard : ce message est déjà parti", "Too late: this message has already been sent").into())),
    }
}

async fn send_outbox_now(Acc(app): Acc, Path(id): Path<String>) -> ApiResult {
    Ok(Json(json!({ "ok": outbox::send_soon(&app, &id) })))
}

async fn save_draft(Acc(app): Acc, Json(d): Json<mime::Draft>) -> ApiResult {
    let (uid, folder) = mailer::save_draft(&app, &d.normalize()).await?;
    Ok(Json(json!({ "ok": true, "uid": uid, "folder": folder })))
}

async fn delete_draft(Acc(app): Acc, Path(uid): Path<u32>) -> ApiResult {
    mailer::drop_draft(&app, Some(uid)).await;
    Ok(Json(json!({ "ok": true })))
}

// ---- Conversations, recherche, rappels, contacts ---------------------------------------

async fn thread(Acc(app): Acc, Query(q): Query<HashMap<String, String>>) -> ApiResult {
    let sp = app.imap.special().await?;
    let folders: Vec<String> = [Some(folder_of(&q)), sp.sent, Some("INBOX".into()), sp.archive].into_iter().flatten().collect();
    Ok(Json(json!(app.cache.thread(&app.imap, q.get("key").map(String::as_str).unwrap_or(""), &folders).await?)))
}

async fn search(Acc(app): Acc, Query(q): Query<HashMap<String, String>>) -> ApiResult {
    let query = q.get("q").map(|s| s.trim().to_string()).unwrap_or_default();
    if query.chars().count() < 2 { return Ok(Json(json!([]))); }
    let sp = app.imap.special().await?;
    let skip = [sp.trash, sp.junk, sp.drafts, sp.all];
    let mut folders: Vec<String> = app.imap.folder_paths().await?.into_iter().filter(|p| !skip.contains(&Some(p.clone()))).collect();
    // Boîte de réception et Envoyés d'abord : ce sont les résultats les plus utiles.
    let rank = |p: &String| if p == "INBOX" { 0 } else if Some(p) == sp.sent.as_ref() { 1 } else { 2 };
    folders.sort_by_key(rank);
    Ok(Json(json!(app.cache.search_all(&app.imap, &query, &folders).await)))
}

async fn list_snoozes(Acc(app): Acc) -> ApiResult {
    Ok(Json(json!(app.snoozes.get().items)))
}

#[derive(Deserialize)]
struct SnoozeBody { #[serde(default)] folder: String, #[serde(default)] uids: Vec<u32>, #[serde(default)] until: i64 }

async fn do_snooze(Acc(app): Acc, body: axum::body::Bytes) -> ApiResult {
    let b: SnoozeBody = serde_json::from_slice(&body).map_err(|_| bad(crate::server::i18n::tr("Requête invalide", "Invalid request")))?;
    if b.uids.is_empty() || b.until <= chrono::Utc::now().timestamp_millis() {
        return Err(bad(crate::server::i18n::tr("Date de rappel invalide", "Invalid snooze date")));
    }
    snooze::snooze(&app, &b.folder, &b.uids, b.until).await?;
    app.cache.forget(&b.folder, &b.uids);
    Ok(Json(json!({ "ok": true })))
}

async fn do_unsnooze(Acc(app): Acc, body: axum::body::Bytes) -> ApiResult {
    let b: SnoozeBody = serde_json::from_slice(&body).map_err(|_| bad(crate::server::i18n::tr("Requête invalide", "Invalid request")))?;
    snooze::unsnooze(&app, &b.uids).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn contacts(Acc(app): Acc, Query(q): Query<HashMap<String, String>>) -> ApiResult {
    Ok(Json(json!(app.contacts.search(q.get("q").map(String::as_str).unwrap_or("")))))
}

#[derive(Deserialize)]
struct InviteReply { folder: String, uid: u32, index: usize, response: String }

async fn invite_reply(Acc(app): Acc, Json(b): Json<InviteReply>) -> ApiResult {
    let att = app.cache.attachment(&app.imap, &b.folder, b.uid, b.index).await?.ok_or_else(|| bad(crate::server::i18n::tr("Invitation introuvable", "Invitation not found")))?;
    let partstat = match b.response.as_str() { "accepted" => "ACCEPTED", "declined" => "DECLINED", _ => "TENTATIVE" };
    mailer::reply_invite(&app, &String::from_utf8_lossy(&att.bytes), partstat).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn list_followups(State(s): State<Shared>) -> ApiResult {
    let mut items = s.followups.get().items;
    items.sort_by_key(|i| i.due);
    Ok(Json(json!(items)))
}

async fn remove_followup(State(s): State<Shared>, Query(q): Query<HashMap<String, String>>) -> ApiResult {
    let id = q.get("id").cloned().unwrap_or_default();
    s.followups.update(|d| d.items.retain(|i| i.id != id));
    let _ = s.events.send(json!({ "type": "followups" }));
    Ok(Json(json!({ "ok": true })))
}

async fn check_update(State(s): State<Shared>) -> ApiResult {
    let found = s.host.check_update().await?;
    if let Some(version) = &found {
        *s.update.lock().unwrap() = Some(version.clone());
        let _ = s.events.send(json!({ "type": "update", "version": version }));
    }
    Ok(Json(json!({ "version": found })))
}

#[derive(Deserialize)]
struct RunRules { #[serde(default)] dry: bool }

/// Applique les règles aux messages déjà dans la boîte de réception (dry : compte seulement).
async fn run_rules(Acc(app): Acc, Json(b): Json<RunRules>) -> ApiResult {
    let count = rules::run_on_inbox(&app, b.dry).await?;
    if !b.dry && count > 0 {
        app.imap.emit(json!({ "type": "changed", "folder": "INBOX" }));
    }
    Ok(Json(json!({ "count": count })))
}

// ---- Grand ménage ----------------------------------------------------------------------

async fn list_senders(Acc(app): Acc) -> ApiResult {
    Ok(Json(json!(senders::overview(&app).await?)))
}

#[derive(Deserialize)]
struct SenderBody { address: String }

async fn trash_sender(Acc(app): Acc, Json(b): Json<SenderBody>) -> ApiResult {
    if !senders::is_address(b.address.trim()) {
        return Err(bad(crate::server::i18n::tr("Adresse invalide", "Invalid address")));
    }
    let count = senders::trash_all(&app, &b.address).await?;
    if count > 0 {
        app.imap.emit(json!({ "type": "changed", "folder": "INBOX" }));
    }
    Ok(Json(json!({ "count": count })))
}

// ---- Assistant -------------------------------------------------------------------------

#[derive(Deserialize)]
struct KeyBody { key: String }

async fn assist_key(Json(b): Json<KeyBody>) -> ApiResult {
    assist::set_key(&b.key)?;
    Ok(Json(json!({ "ok": true, "assistKey": assist::has_key() })))
}

async fn assist_test(State(s): State<Shared>) -> ApiResult {
    let answer = assist::chat(&s.settings.get().assist, "Réponds par le seul mot : ok", "ok ?").await?;
    Ok(Json(json!({ "ok": true, "answer": answer.chars().take(80).collect::<String>() })))
}

#[derive(Deserialize)]
struct MessageRef { folder: String, uid: u32 }

#[derive(Deserialize)]
struct AssistBody { #[serde(default)] messages: Vec<MessageRef>, #[serde(default)] hint: String, #[serde(default)] q: String }

/// Messages complets d'une conversation, dans l'ordre donné (30 au plus).
async fn assist_messages(app: &App, refs: &[MessageRef]) -> Result<Vec<Value>, ApiError> {
    let mut out = vec![];
    for r in refs.iter().take(30) {
        out.push(app.cache.read(&app.imap, &r.folder, r.uid).await?);
    }
    if out.is_empty() {
        return Err(bad(crate::server::i18n::tr("Aucun message à traiter", "No message to process")));
    }
    Ok(out)
}

async fn assist_summarize(Acc(app): Acc, Json(b): Json<AssistBody>) -> ApiResult {
    let messages = assist_messages(&app, &b.messages).await?;
    Ok(Json(json!({ "text": assist::summarize(&app.settings.get().assist, &messages).await? })))
}

async fn assist_reply(Acc(app): Acc, Json(b): Json<AssistBody>) -> ApiResult {
    let messages = assist_messages(&app, &b.messages).await?;
    let me = app.display_name();
    let me = if me.is_empty() { app.imap.account.user.clone() } else { me };
    Ok(Json(json!({ "text": assist::reply(&app.settings.get().assist, &messages, &me, &b.hint).await? })))
}

async fn assist_translate(Acc(app): Acc, Json(b): Json<AssistBody>) -> ApiResult {
    let messages = assist_messages(&app, &b.messages).await?;
    Ok(Json(json!({ "text": assist::translate(&app.settings.get().assist, &messages[0]).await? })))
}

/// q : le texte à retravailler ; hint : le style voulu.
async fn assist_rewrite(State(s): State<Shared>, Json(b): Json<AssistBody>) -> ApiResult {
    if b.q.trim().is_empty() {
        return Err(bad(crate::server::i18n::tr("Aucun texte à reformuler", "No text to rewrite")));
    }
    Ok(Json(json!({ "text": assist::rewrite(&s.settings.get().assist, &b.q, &b.hint).await? })))
}

async fn assist_search(State(s): State<Shared>, Json(b): Json<AssistBody>) -> ApiResult {
    if b.q.trim().is_empty() {
        return Err(bad(crate::server::i18n::tr("Décris ce que tu cherches", "Describe what you are looking for")));
    }
    Ok(Json(json!({ "query": assist::search_query(&s.settings.get().assist, &b.q).await? })))
}

async fn install_update(State(s): State<Shared>) -> ApiResult {
    s.host.install_update().await?;
    Ok(Json(json!({ "ok": true })))
}

async fn events(State(s): State<Shared>) -> Sse<impl futures::Stream<Item = Result<Event, std::convert::Infallible>>> {
    let rx = s.events.subscribe();
    let stream = futures::stream::unfold(rx, |mut rx| async move {
        loop {
            match rx.recv().await {
                Ok(v) => return Some((Ok(Event::default().data(v.to_string())), rx)),
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => return None,
            }
        }
    });
    Sse::new(stream).keep_alive(KeepAlive::default())
}
