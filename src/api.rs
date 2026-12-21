use rusqlite::OptionalExtension;
use crate::{
    App, agents,
    auth::{self, ApiResult, bad},
    engine,
    model::*,
};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::{HeaderMap, StatusCode, header},
    middleware::{self, Next},
    response::{
        Html, IntoResponse, Sse,
        sse::{Event as SseEvent, KeepAlive},
    },
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, convert::Infallible};

pub fn router(app: App) -> Router {
    Router::new()
        .route("/github-api.js", axum::routing::get(|| async { ([(header::CONTENT_TYPE,"text/javascript")], include_str!("../web/github-api.js")) }))
        .route("/schedules.js", axum::routing::get(|| async { ([(header::CONTENT_TYPE,"text/javascript")], include_str!("../web/schedules.js")) }))
        .route("/api/schedules", axum::routing::get(crate::schedules::list).post(crate::schedules::create))
        .route("/api/schedules/preview", axum::routing::post(crate::schedules::preview))
        .route("/api/schedules/{id}", axum::routing::put(crate::schedules::update).delete(crate::schedules::delete))
        .route("/api/schedules/{id}/history", axum::routing::get(crate::schedules::history))
        .route(
            "/api/a2a/connections",
            axum::routing::get(crate::a2a::connections).post(crate::a2a::save_connection),
        )
        .route(
            "/api/a2a/connections/{id}/probe",
            axum::routing::post(crate::a2a::probe),
        )
        .route(
            "/api/a2a/workflows/{id}",
            axum::routing::get(crate::a2a::publication).post(crate::a2a::publish),
        )
        .route(
            "/a2a/{uid}/{id}/.well-known/agent-card.json",
            axum::routing::get(crate::a2a::card),
        )
        .route("/a2a/{uid}/{id}", axum::routing::post(crate::a2a::rpc))
        .route("/api/workflow-topics", axum::routing::get(crate::topics::read).post(crate::topics::edit))
        .route("/", axum::routing::get(index))
        .route("/app.css", axum::routing::get(css))
        .route("/app.js", axum::routing::get(js))
        .route(
            "/templates.js",
            axum::routing::get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript")],
                    include_str!("../web/templates.js"),
                )
            }),
        )
        .route(
            "/api/template-catalog",
            axum::routing::get(crate::templates::read),
        )
        .route(
            "/api/admin/templates",
            axum::routing::get(crate::templates::read_admin).put(crate::templates::save)
                .layer(axum::extract::DefaultBodyLimit::max(16 * 1024 * 1024)),
        )
        .route(
            "/api/admin/templates/validate",
            axum::routing::post(crate::templates::validate_import)
                .layer(axum::extract::DefaultBodyLimit::max(16 * 1024 * 1024)),
        )
        .route(
            "/api/admin/templates/history",
            axum::routing::get(crate::templates::history),
        )
        .route(
            "/api/admin/templates/history/{revision}",
            axum::routing::get(crate::templates::historical),
        )
        .route(
            "/api/admin/templates/assist",
            axum::routing::post(crate::templates::assist),
        )
        .route("/controls.js", axum::routing::get(|| async {
            ([(header::CONTENT_TYPE, "text/javascript")], include_str!("../web/controls.js"))
        }))
        .route(
            "/a2a.js",
            axum::routing::get(|| async {
                (
                    [(axum::http::header::CONTENT_TYPE, "text/javascript")],
                    include_str!("../web/a2a.js"),
                )
            }),
        )
        .route(
            "/api/manager/chat/reset",
            axum::routing::post(crate::manager::reset),
        )
        .route(
            "/api/manager/chat/rewind",
            axum::routing::post(crate::manager::rewind),
        )
        .route(
            "/api/manager/chat/stop",
            axum::routing::post(crate::manager::stop),
        )
        .route(
            "/api/manager/chat/activity",
            axum::routing::get(crate::manager::activity),
        )
        .route(
            "/api/manager/chat/proposal/resolve",
            axum::routing::post(crate::manager::resolve_proposal),
        )
        .route(
            "/api/manager/chat/mcp/register",
            axum::routing::post(crate::manager::register_mcp),
        )
        .route(
            "/manager.js",
            axum::routing::get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript")],
                    include_str!("../web/manager.js"),
                )
            }),
        )
        .route(
            "/api/manager/chat",
            axum::routing::get(crate::manager::history).post(crate::manager::chat),
        )
        .route("/finops.js", axum::routing::get(finops_js))
        .route("/i18n.js", axum::routing::get(i18n))
        .route("/icons.svg", axum::routing::get(icons))
        // Browsers ask for /favicon.ico on every page: the app icon (.github/assets/rightcommit-icon.png at 64 px).
        .route("/favicon.ico", axum::routing::get(|| async { ([(header::CONTENT_TYPE, "image/png")], include_bytes!("../web/favicon.png").as_slice()) }))
        .route(
            "/healthz",
            axum::routing::get(|| async {
                Json(json!({"status":"ok","version":env!("CARGO_PKG_VERSION")}))
            }),
        )
        .route("/api/auth/status", axum::routing::get(auth_status))
        .route("/api/auth/register", axum::routing::post(register))
        .route("/api/auth/login", axum::routing::post(login))
        .route("/api/auth/logout", axum::routing::post(logout))
        .route("/api/auth/me", axum::routing::get(me))
        .route("/api/auth/password", axum::routing::post(change_password))
        .route("/api/users", axum::routing::get(crate::users::list).post(add_user))
        .route("/api/users/{id}/status", axum::routing::post(crate::users::set_status))
        .route("/api/users/{id}", axum::routing::delete(crate::users::remove))
        .route(
            "/api/runs/{id}/compact",
            axum::routing::post(crate::compaction::start),
        )
        .route(
            "/api/settings",
            axum::routing::get(settings).put(save_settings).patch(patch_settings),
        )
        .route(
            "/api/rag",
            axum::routing::get(crate::rag::list).post(crate::rag::start),
        )
        .route(
            "/api/rag/{id}",
            axum::routing::get(crate::rag::detail).delete(crate::rag::delete),
        )
        .route(
            "/api/rag/{id}/cancel",
            axum::routing::post(crate::rag::cancel),
        )
        .route(
            "/api/rag/{id}/search",
            axum::routing::post(crate::rag::search),
        )
        .route(
            "/rag.js",
            axum::routing::get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript")],
                    include_str!("../web/rag.js"),
                )
            }),
        )
        .route(
            "/api/markdown/preview",
            axum::routing::post(markdown_preview),
        )
        .route("/api/storage", axum::routing::get(crate::storage::list))
        .route("/api/storage/entry-sizes", axum::routing::get(crate::storage::entry_sizes))
        .route(
            "/api/storage/source-size",
            axum::routing::get(crate::storage::source_size),
        )
        .route(
            "/api/models/openrouter",
            axum::routing::get(openrouter_models),
        )
        .route(
            "/api/storage/download",
            axum::routing::get(crate::storage::download),
        )
        .route(
            "/api/storage/upload",
            axum::routing::post(crate::storage::upload)
                .layer(DefaultBodyLimit::max(50 * 1024 * 1024)),
        )
        .route(
            "/api/mcp/{id}/probe",
            axum::routing::post(crate::mcp_client::probe),
        )
        .route(
            "/api/mcp/{id}/oauth/start",
            axum::routing::post(crate::mcp_auth::start),
        )
        .route(
            "/api/mcp/{id}/oauth/disconnect",
            axum::routing::post(crate::mcp_auth::disconnect),
        )
        .route(
            "/api/mcp/oauth/callback",
            axum::routing::post(crate::mcp_auth::callback),
        )
        .route(
            "/api/mcp/agent",
            axum::routing::post(crate::mcp_client::agent),
        )
        .route(
            "/mcp/callback",
            axum::routing::get(|| async { Html(include_str!("../web/mcp-callback.html")) }),
        )
        .route(
            "/mcp.js",
            axum::routing::get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript")],
                    include_str!("../web/mcp.js"),
                )
            }),
        )
        .route(
            "/mcp-oauth.js",
            axum::routing::get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript")],
                    include_str!("../web/mcp-oauth.js"),
                )
            }),
        )
        .route("/api/finops", axum::routing::get(crate::finops::get))
        .route("/api/update", axum::routing::get(crate::update_check::get))
        .route(
            "/api/connections/atlassian/status",
            axum::routing::get(twg_status).post(twg_check),
        )
        .route("/api/connections/atlassian/login", axum::routing::post(twg_login).get(twg_login_status))
        .route("/api/agents/pi/status", axum::routing::post(crate::pi_check::check))
        .route("/api/agents/claude/status", axum::routing::post(crate::cli_check::claude))
        .route("/api/agents/codex/status", axum::routing::post(crate::cli_check::codex))
        .route("/api/connections/servicenow/status", axum::routing::get(crate::servicenow::status).post(crate::servicenow::check_draft))
        .route("/api/capabilities", axum::routing::get(capabilities))
        .route("/api/environment", axum::routing::get(environment))
        .route(
            "/api/workflows",
            axum::routing::get(workflows).post(save_workflow),
        )
        .route(
            "/api/workflows/{id}/deletion",
            axum::routing::get(crate::deletion::preview),
        )
        .route(
            "/api/workflows/{id}",
            axum::routing::delete(crate::deletion::delete).patch(rename_workflow),
        )
        .route(
            "/api/workflow-templates",
            axum::routing::get(crate::templates::legacy),
        )
        .route("/api/workflows/validate", axum::routing::post(validate))
        .route("/api/runs", axum::routing::get(runs).post(create_run))
        .route("/api/runs/active-count", axum::routing::get(active_workflow_count))
        .route("/api/runs/{id}", axum::routing::get(run))
        .route("/api/runs/{id}/start", axum::routing::post(start))
        .route("/api/runs/{id}/continue", axum::routing::post(continue_run))
        .route(
            "/api/runs/{id}/revision/preview",
            axum::routing::post(revision_preview),
        )
        .route(
            "/api/runs/{id}/revision",
            axum::routing::post(revision_create),
        )
        .route("/api/runs/{id}/pause", axum::routing::post(pause))
        .route("/api/runs/{id}/stop", axum::routing::post(stop))
        .route("/api/runs/{id}/note", axum::routing::post(note))
        .route("/api/runs/{id}/decide", axum::routing::post(decide))
        .route("/api/runs/{id}/events", axum::routing::get(events))
        .route("/api/runs/{id}/stream", axum::routing::get(stream))
        .route("/api/artifacts/{id}", axum::routing::get(artifact))
        .route("/api/artifacts/{id}/download", axum::routing::get(artifact_download))
        .route("/api/artifacts/{id}/view", axum::routing::get(artifact_view))
        .route("/api/storage/view", axum::routing::get(crate::storage::view))
        .layer(DefaultBodyLimit::max(2 * 1024 * 1024))
        .layer(middleware::from_fn(security))
        .with_state(app)
}
async fn security(req: Request, next: Next) -> axum::response::Response {
    if !req.uri().path().starts_with("/a2a/")
        && ![axum::http::Method::GET, axum::http::Method::HEAD].contains(req.method())
        && req
            .headers()
            .get("x-nodo-request")
            .and_then(|h| h.to_str().ok())
            != Some("1")
    {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({"error":"Header CSRF mancante"})),
        )
            .into_response();
    }
    if let (Some(origin), Some(host)) = (
        req.headers().get("origin").and_then(|h| h.to_str().ok()),
        req.headers().get("host").and_then(|h| h.to_str().ok()),
    ) && reqwest::Url::parse(origin)
        .ok()
        .and_then(|u| {
            u.host_str().map(|h| {
                format!(
                    "{}{}",
                    h,
                    u.port().map(|p| format!(":{p}")).unwrap_or_default()
                )
            })
        })
        .as_deref()
        != Some(host)
    {
        return (StatusCode::FORBIDDEN, "Origin non consentita").into_response();
    }
    let mut r = next.run(req).await;
    for (k, v) in [
        ("x-content-type-options", "nosniff"),
        ("x-frame-options", "DENY"),
        ("referrer-policy", "no-referrer"),
        ("cache-control", "no-store"),
        (
            "content-security-policy",
            "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'",
        ),
    ] {
        // An inline file view sets its own, stricter policy; see `inline_view`.
        if ["content-security-policy", "x-frame-options"].contains(&k) && r.headers().contains_key(k) {
            continue;
        }
        r.headers_mut().insert(
            axum::http::HeaderName::from_static(k),
            axum::http::HeaderValue::from_static(v),
        );
    }
    r
}
async fn index() -> Html<&'static str> {
    Html(include_str!("../web/index.html"))
}
async fn css() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/css")],
        include_str!("../web/app.css"),
    )
}
async fn js() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/javascript")],
        include_str!("../web/app.js"),
    )
}
async fn finops_js() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/javascript")],
        include_str!("../web/finops.js"),
    )
}
async fn i18n() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/javascript")],
        include_str!("../web/i18n.js"),
    )
}
async fn icons() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "image/svg+xml")],
        include_str!("../web/icons.svg"),
    )
}
#[derive(Deserialize)]
struct Credentials {
    email: String,
    password: String,
}
async fn auth_status(State(a): State<App>) -> ApiResult<Json<Value>> {
    let count: i64 = a
        .store
        .db
        .lock()
        .unwrap()
        .query_row("SELECT count(*) FROM users", [], |r| r.get(0))
        .map_err(anyhow::Error::from)?;
    Ok(Json(
        json!({"setup_required":count==0,"registration_open":std::env::var("NODO_ALLOW_REGISTRATION").is_ok_and(|v|v=="1"),"version":env!("CARGO_PKG_VERSION")}),
    ))
}
async fn register(
    State(a): State<App>,
    Json(c): Json<Credentials>,
) -> ApiResult<impl IntoResponse> {
    let count: i64 = a
        .store
        .db
        .lock()
        .unwrap()
        .query_row("SELECT count(*) FROM users", [], |r| r.get(0))
        .map_err(anyhow::Error::from)?;
    if count > 0 && std::env::var("NODO_ALLOW_REGISTRATION").unwrap_or_default() != "1" {
        return Err(bad(
            "Registrazione chiusa. Chiedi all'amministratore di creare un account",
        ));
    }
    auth::create_user(&a, c.email.clone(), c.password.clone()).await?;
    let (u, t) = auth::login(&a, c.email, c.password).await?;
    Ok((
        [(header::SET_COOKIE, auth::cookie(&a, &t))],
        Json(json!({"id":u.id,"email":u.email})),
    ))
}
async fn login(State(a): State<App>, Json(c): Json<Credentials>) -> ApiResult<impl IntoResponse> {
    let (u, t) = auth::login(&a, c.email, c.password).await?;
    Ok((
        [(header::SET_COOKIE, auth::cookie(&a, &t))],
        Json(json!({"id":u.id,"email":u.email})),
    ))
}
async fn logout(State(a): State<App>, u: User, h: HeaderMap) -> ApiResult<impl IntoResponse> {
    let _ = u;
    let token = h
        .get("cookie")
        .and_then(|h| h.to_str().ok())
        .and_then(|s| {
            s.split(';')
                .find_map(|p| p.trim().strip_prefix("nodo_session="))
        })
        .unwrap_or("");
    a.store
        .db
        .lock()
        .unwrap()
        .execute(
            "DELETE FROM tokens WHERE hash=?",
            [crate::store::hash(token)],
        )
        .map_err(anyhow::Error::from)?;
    Ok((
        [(
            header::SET_COOKIE,
            "nodo_session=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0",
        )],
        Json(json!({"ok":true})),
    ))
}
async fn me(State(a): State<App>, u: User) -> Json<Value> {
    Json(
        json!({"id":u.id,"email":u.email,"admin":u.id==1,"host_import":false,"isolated":a.isolate}),
    )
}
#[derive(Deserialize)]
struct PasswordChange {
    current: String,
    new: String,
}
async fn change_password(
    State(a): State<App>,
    u: User,
    Json(b): Json<PasswordChange>,
) -> ApiResult<impl IntoResponse> {
    auth::change_password(&a, &u, b.current, b.new).await?;
    Ok((
        [(
            header::SET_COOKIE,
            "nodo_session=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0",
        )],
        Json(json!({"ok":true})),
    ))
}
async fn add_user(
    State(a): State<App>,
    u: User,
    Json(c): Json<Credentials>,
) -> ApiResult<Json<Value>> {
    if u.id != 1 {
        return Err(bad("Solo l'amministratore può creare utenti"));
    }
    let user = auth::create_user(&a, c.email, c.password).await?;
    Ok(Json(json!({"id":user.id,"email":user.email})))
}
fn api_key_preview(key: &str) -> Option<String> {
    if key.is_empty() { return None; }
    let chars: Vec<_> = key.chars().collect();
    if chars.len() <= 8 { return Some("...".into()); }
    Some(format!("{}...{}", chars[..5].iter().collect::<String>(), chars[chars.len()-3..].iter().collect::<String>()))
}
pub(crate) fn public_settings(a: &App, u: &User, s: &Settings) -> Value {
    let mut effective = s.clone();
    crate::compaction::normalize(&mut effective);
    let s = &effective;
    let mut v = serde_json::to_value(s).unwrap();
    v["_revision"] = json!(settings_revision(s));
    v["pi_providers"]=crate::pi_providers::public_catalog();
    v["pi_local_endpoint_available"]=json!(std::env::var("PI_LOCAL_BASE_URL").is_ok_and(|value|!value.trim().is_empty()));
    let home = a.data.join("users").join(u.id.to_string());
    for (rt, cfg) in &s.agents {
        v["agents"][rt]["api_key"] = json!("");
        if let Some(agent) = v["agents"][rt].as_object_mut() {agent.remove("provider_keys");agent.remove("local_keys");}
        v["agents"][rt]["api_key_preview"] = json!(api_key_preview(&cfg.api_key));
        if rt == "pi" {
            // Preview per provider, so the form shows the saved/empty state as soon as the provider changes.
            v["agents"][rt]["api_key_previews"] = json!(crate::pi_providers::catalog().iter()
                .filter_map(|p| api_key_preview(&cfg.saved_key(&p.id, &cfg.base_url)).map(|preview| (p.id.clone(), preview)))
                .collect::<BTreeMap<_, _>>());
            // The same for each local server. The server's own PI_LOCAL_BASE_URL is never published: its key is
            // listed under "", the empty URL field, unless the user saved that URL.
            let default = AgentConfig::key_endpoint("local", "");
            let typed = cfg.provider == "local" && !cfg.base_url.trim().is_empty();
            let mut previews = BTreeMap::new();
            for (server, key) in cfg.local_servers() {
                if server == default {previews.insert(String::new(), api_key_preview(key));}
                if server != default || (typed && server == AgentConfig::key_endpoint("local", &cfg.base_url)) {previews.insert(server, api_key_preview(key));}
            }
            v["agents"][rt]["api_key_server_previews"] = json!(previews);
        }
        let inherited = agents::effective_agent_config(a, u.id, rt, cfg).unwrap_or_else(|_|cfg.clone());
        v["agents"][rt]["uses_admin_api_key"] = json!(u.id != 1 && !inherited.api_key.is_empty() && (cfg.api_key.is_empty() || (rt == "pi" && cfg.multi_provider)));
        // A local Pi model has no default: the settings screen also asks for it.
        v["agents"][rt]["configured"] = json!(crate::agent_auth::has_credentials(a, u.id, rt, s, &home)
            && (rt != "pi" || cfg.multi_provider || cfg.provider != "local" || !cfg.model.trim().is_empty()));
    }
    for (p, cfg) in &s.connections {
        v["connections"][p]["token"] = json!("");
        v["connections"][p]["password"] = json!("");
        v["connections"][p]["client_secret"] = json!("");
        v["connections"][p]["configured"] = json!(if p == "servicenow" { crate::servicenow::configured(cfg) } else { !cfg.token.is_empty() });
    }
    v["mcp_servers"] = json!(
        s.mcp_servers
            .iter()
            .map(|(id, c)| (id.clone(), crate::mcp_client::public_config(c)))
            .collect::<BTreeMap<_, _>>()
    );
    v
}
async fn settings(State(a): State<App>, u: User) -> ApiResult<Json<Value>> {
    Ok(Json(public_settings(&a, &u, &a.store.settings(u.id)?)))
}
async fn openrouter_models(_u: User) -> ApiResult<Json<Value>> {
    // The public catalog needs no API key. Proxy it through our authenticated API.
    let response = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|_| bad("Impossibile caricare i modelli OpenRouter"))?
        .get("https://openrouter.ai/api/v1/models")
        .send()
        .await
        .map_err(|_| {
            bad("OpenRouter non raggiungibile. Riprova più tardi")
        })?
        .error_for_status()
        .map_err(|_| bad("Catalogo OpenRouter non disponibile. Riprova più tardi"))?;
    let catalog: Value = response
        .json()
        .await
        .map_err(|_| bad("Catalogo OpenRouter non valido"))?;
    let entries = catalog["data"]
        .as_array()
        .ok_or_else(|| bad("Catalogo OpenRouter non valido"))?;
    let mut models: Vec<_> = entries
        .iter()
        .filter_map(|m| {
            let id = m["id"].as_str().filter(|id| !id.is_empty())?;
            Some(json!({"id":id,"name":m["name"].as_str().unwrap_or(id)}))
        })
        .collect();
    models.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    models.dedup_by(|a, b| a["id"] == b["id"]);
    if models.is_empty() {
        return Err(bad("Il catalogo OpenRouter è vuoto. Riprova più tardi"));
    }
    Ok(Json(json!({"models":models})))
}
fn reject_cross_service_credentials(s: &Settings) -> anyhow::Result<()> {
    if let Some(sn) = s.connections.get("servicenow") {
        for secret in [&sn.password, &sn.client_secret, &sn.token].into_iter().filter(|v| !v.is_empty()) {
            anyhow::ensure!(!s.agents.values().any(|agent| agent.secrets().any(|key| key == secret)),
                "Una credenziale ServiceNow è finita nei campi di un agente. Salvataggio bloccato: controlla l’autocompilazione del browser o del gestore password.");
        }
    }
    Ok(())
}
fn backup_settings(a: &App, uid: i64, settings: &Settings) -> anyhow::Result<()> {
    use std::io::Write;
    let dir=a.data.join("system/settings-history").join(uid.to_string());
    std::fs::create_dir_all(&dir)?;crate::store::private(&dir,true)?;
    let path=dir.join(format!("{}-{}.enc",now(),id()));
    let mut file=std::fs::OpenOptions::new().create_new(true).write(true).open(&path)?;
    crate::store::private(&path,false)?;
    file.write_all(&a.store.encrypt(&serde_json::to_vec(settings)?)?)?;file.sync_all()?;
    Ok(())
}
const SETTINGS_CONFLICT: &str = "Le impostazioni sono cambiate. Riapri le impostazioni prima di salvare. Le modifiche inserite non sono state salvate.";
fn settings_revision(settings: &Settings) -> String {
    let mut s=settings.clone();crate::compaction::normalize(&mut s);
    crate::store::hash(serde_json::to_vec(&s).unwrap())
}
fn validate_settings(a: &App, uid: i64, s: &mut Settings, old: &Settings) -> anyhow::Result<()> {
    if !["codex", "claude", "pi"].contains(&s.default_runtime.as_str()) {
        return Err(anyhow::anyhow!("Runtime non valido"));
    }
    if !["preview", "full"].contains(&s.activity_log_verbosity.as_str()) {
        return Err(anyhow::anyhow!("Verbosità registro attività non valida"));
    }
    if !(1..=100).contains(&s.activity_log_page_size) {
        return Err(anyhow::anyhow!("Esecuzioni per pagina: inserisci un valore da 1 a 100"));
    }
    s.source_copy_limit_bytes()?;
    s.file_preview_limit_bytes()?;
    crate::compaction::normalize(s);
    crate::compaction::validate(s)?;
    for (rt, cfg) in &mut s.agents {
        if !["codex", "claude", "pi"].contains(&rt.as_str())
            || cfg.model.len() > 200
            || cfg.api_key.len() > 4096
            || cfg.base_url.len() > 2048
        {
            return Err(anyhow::anyhow!("Configurazione agente non valida"));
        }
        if rt=="pi" {
            anyhow::ensure!(crate::pi_providers::known(&cfg.provider),"Provider Pi non valido.");
            anyhow::ensure!(cfg.result_retries<=5,"Nuove richieste dell’esito: scegli un valore da 0 a 5.");
        }
        if !cfg.multi_provider || !cfg.base_url.trim().is_empty(){crate::pi_local::validate(cfg)?;}
        // Pi keeps one personal key per provider, and per server for `local`. Only the server moves keys between
        // `api_key` (selected provider), `provider_keys` and `local_keys`; submitted values of the last two are ignored.
        let previous = old.agents.get(rt).cloned().unwrap_or_default();
        let mut stored = if rt == "pi" {previous.provider_keys.clone()} else {BTreeMap::new()};
        if rt == "pi" && previous.provider != "local" && !previous.api_key.is_empty() {
            stored.insert(previous.provider.clone(), crate::model::ProviderKey {api_key: previous.api_key.clone(), base_url: AgentConfig::key_endpoint(&previous.provider, &previous.base_url)});
        }
        if cfg.api_key.is_empty() {
            cfg.api_key = if rt == "pi" {previous.saved_key(&cfg.provider, &cfg.base_url)} else {previous.api_key.clone()};
        } else if cfg.api_key == "__CLEAR__" {
            cfg.api_key.clear();
        }
        stored.remove(&cfg.provider);
        stored.remove("local");
        cfg.provider_keys = stored;
        let selected = (cfg.provider == "local").then(|| AgentConfig::key_endpoint("local", &cfg.base_url));
        cfg.local_keys = if rt == "pi" {previous.local_servers()} else {Vec::new()}.into_iter()
            .filter(|(server, _)| Some(server) != selected.as_ref()).take(AgentConfig::MAX_LOCAL_KEYS)
            .map(|(server, key)| crate::model::ProviderKey {api_key: key.clone(), base_url: server}).collect();
        if rt == "claude" || (rt == "pi" && cfg.provider == "anthropic") {
            anyhow::ensure!(!cfg.api_key.starts_with("sk-ant-oat"), "Inserisci una API key Anthropic, non un token dell’abbonamento Claude.");
        }
    }
    for (p, c) in &mut s.connections {
        if !["github", "azure", "servicenow", "atlassian"].contains(&p.as_str()) {
            return Err(anyhow::anyhow!("Connettore sconosciuto"));
        }
        if p == "servicenow" {
            let previous = old.connections.get(p).cloned().unwrap_or_default();
            crate::servicenow::merge(c, &previous);
            crate::servicenow::validate_config(c)?;
        }
        if c.token.is_empty() {
            c.token = old
                .connections
                .get(p)
                .filter(|old| p != "atlassian" || old.username == c.username)
                .map(|c| c.token.clone())
                .unwrap_or_default()
        } else if c.token == "__CLEAR__" {
            c.token.clear();
        }
        if p == "atlassian" { crate::twg::validate_config(c)?; }
    }
    reject_cross_service_credentials(s)?;
    if s.mcp_servers.len() > 30 {
        return Err(anyhow::anyhow!("Massimo 30 server MCP personali"));
    }
    for (id, c) in &mut s.mcp_servers {
        if id.is_empty()
            || id.len() > 80
            || !id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return Err(anyhow::anyhow!("ID server MCP non valido"));
        }
        crate::mcp_client::merge(c, old.mcp_servers.get(id).unwrap_or(&McpConfig::default()));
        crate::mcp_client::validate(c)?;
    }
    // Server variables are checked against the command that will start each server; launch
    // checks them again with the values (src/mcp_client.rs).
    for c in s.mcp_servers.values().filter(|c| !c.env_from_server.is_empty()) {
        crate::mcp_client::check_server_variables_owner(uid, c)?;
        let command = agents::command(a, uid, &c.command, &agents::user_home(a, uid)?, s)?;
        crate::mcp_client::check_server_variables(uid, c, &command)?;
    }
    Ok(())
}
fn merge_config_patch(target: &mut Value, patch: &Value, schema: &Value) -> anyhow::Result<()> {
    let changes=patch.as_object().ok_or_else(||anyhow::anyhow!("Modifiche impostazioni non valide"))?;
    for (key,value) in changes {
        let template=schema.get(key).ok_or_else(||anyhow::anyhow!("Campo impostazioni non valido: {key}"))?;
        if key == "auth" { merge_config_patch(&mut target[key],value,template)?; }
        else { target[key]=value.clone(); }
    }
    Ok(())
}
fn merge_settings_patch(current: &Settings, changes: &Value) -> anyhow::Result<Settings> {
    let mut result=serde_json::to_value(current)?;
    let defaults=serde_json::to_value(Settings::default())?;
    for (group,value) in changes.as_object().ok_or_else(||anyhow::anyhow!("Modifiche impostazioni non valide"))? {
        anyhow::ensure!(defaults.get(group).is_some(),"Gruppo impostazioni non valido: {group}");
        if ["agents","connections","compaction","mcp_servers"].contains(&group.as_str()) {
            let map=value.as_object().ok_or_else(||anyhow::anyhow!("Gruppo impostazioni non valido"))?;
            for (id,patch) in map {
                if patch.is_null() {
                    anyhow::ensure!(group=="mcp_servers","Rimozione impostazioni non consentita");
                    result[group].as_object_mut().unwrap().remove(id);continue;
                }
                let schema=match group.as_str() {
                    "agents"=>{anyhow::ensure!(["codex","claude","pi"].contains(&id.as_str()),"Runtime non valido");serde_json::to_value(AgentConfig::default())?},
                    "connections"=>{anyhow::ensure!(["github","azure","servicenow","atlassian"].contains(&id.as_str()),"Connettore sconosciuto");serde_json::to_value(ConnectionConfig::default())?},
                    "compaction"=>{anyhow::ensure!(["codex","claude","pi"].contains(&id.as_str()),"Runtime non valido");serde_json::to_value(CompactionConfig::for_runtime(id))?},
                    _=>serde_json::to_value(McpConfig::default())?,
                };
                if result[group].get(id).is_none(){result[group][id]=schema.clone();}
                merge_config_patch(&mut result[group][id],patch,&schema)?;
            }
        } else { result[group]=value.clone(); }
    }
    Ok(serde_json::from_value(result)?)
}
async fn patch_settings(State(a): State<App>,u: User,Json(payload): Json<Value>) -> ApiResult<Json<Value>> {
    write_settings(a,u,payload,true).await
}
async fn save_settings(State(a): State<App>,u: User,Json(payload): Json<Value>) -> ApiResult<Json<Value>> {
    write_settings(a,u,payload,false).await
}
pub(crate) async fn write_settings(a: App,u: User,payload: Value,partial: bool) -> ApiResult<Json<Value>> {
    let revision=payload[if partial {"revision"}else{"_revision"}].as_str().ok_or_else(||auth::ApiError(StatusCode::CONFLICT,SETTINGS_CONFLICT.into()))?;
    let mut mcp_changed=false;
    let mut previous=None;
    let result=a.store.update_settings(u.id,|latest| {
        anyhow::ensure!(revision==settings_revision(latest),"{SETTINGS_CONFLICT}");
        let mut next=if partial {merge_settings_patch(latest,&payload["changes"])?}else{serde_json::from_value::<Settings>(payload.clone())?};
        // A key that was not submitted means "the key saved for the selected provider", never the previous provider's key.
        if partial && payload["changes"]["agents"]["pi"].get("api_key").is_none()
            && let Some(config)=next.agents.get_mut("pi") {
            config.api_key.clear();
        }
        if partial && payload["changes"]["connections"]["servicenow"]["client_secret"].as_str().is_none_or(|s|s.is_empty())
            && let (Some(config),Some(previous))=(next.connections.get_mut("servicenow"),latest.connections.get("servicenow"))
            && (config.client_id!=previous.client_id || config.base_url.trim_end_matches('/')!=previous.base_url.trim_end_matches('/')) {
            config.client_secret.clear();
        }
        validate_settings(&a,u.id,&mut next,latest)?;
        mcp_changed=serde_json::to_value(&next.mcp_servers)?!=serde_json::to_value(&latest.mcp_servers)?;
        if serde_json::to_value(&next)?!=serde_json::to_value(&*latest)? {backup_settings(&a,u.id,latest)?;}
        previous=Some(latest.clone());
        *latest=next;Ok(())
    });
    let mut settings=result.map_err(|error|if error.to_string()==SETTINGS_CONFLICT {auth::ApiError(StatusCode::CONFLICT,SETTINGS_CONFLICT.into())}else{error.into()})?;
    // The first key saved for an agent makes it the Default when the Default has no credentials.
    let mut default_changed=None;
    if let Some(previous)=previous && let Some(runtime)=crate::agent_auth::default_after_new_key(&a,u.id,&previous,&settings).await? {
        settings=a.store.update_settings(u.id,|latest| {if latest.default_runtime==previous.default_runtime {latest.default_runtime=runtime.clone();}Ok(())})?;
        if settings.default_runtime==runtime {default_changed=Some(json!({"from":previous.default_runtime,"to":runtime}));}
    }
    if mcp_changed {a.mcp.clear_user(u.id).await;}
    a.slots.changed.notify_waiters();
    let mut public=public_settings(&a,&u,&settings);
    if let Some(changed)=default_changed {public["default_runtime_changed"]=changed;}
    Ok(Json(public))
}

async fn twg_status(State(a): State<App>, u: User) -> ApiResult<Json<Value>> {
    Ok(Json(crate::twg::status(&a, u.id).await))
}
async fn twg_check(State(a): State<App>, u: User, Json(config):Json<ConnectionConfig>)->ApiResult<Json<Value>>{Ok(Json(crate::twg::check(&a,u.id,config).await?))}
async fn twg_login(State(a):State<App>,u:User)->ApiResult<Json<Value>>{Ok(Json(json!(crate::twg::begin_login(&a,u.id).await?)))}
async fn twg_login_status(State(a):State<App>,u:User)->ApiResult<Json<Value>>{Ok(Json(json!(crate::twg::login_status(&a,u.id).await)))}
async fn environment(State(a): State<App>, u: User) -> ApiResult<Json<Value>> {
    // Return only names with a nonblank value. Never expose values in responses or logs.
    let mut names: Vec<String> = std::env::vars_os()
        .filter(|(_, value)| !value.to_string_lossy().trim().is_empty())
        .map(|(name, _)| name.to_string_lossy().into_owned())
        .collect();
    names.sort();
    names.dedup();
    let authentication = crate::agent_auth::describe(&a, u.id, &a.store.settings(u.id)?).await?;
    Ok(Json(
        json!({"names": names, "authentication": authentication}),
    ))
}
async fn capabilities(State(a): State<App>, u: User) -> ApiResult<Json<Value>> {
    let home = agents::user_home(&a, u.id)?;
    let mut result = BTreeMap::new();
    for rt in ["codex", "claude", "pi", "git", "cargo", "twg"] {
        let value = match agents::tool(&a, u.id, &home, rt, &["--version"], 15).await {
            Ok(v) => json!({"available":true,"version":v.trim()}),
            Err(e) => json!({"available":false,"error":e.to_string()}),
        };
        result.insert(rt, value);
    }
    Ok(Json(json!(result)))
}
async fn workflows(State(a): State<App>, u: User) -> ApiResult<Json<Vec<Workflow>>> {
    Ok(Json(a.store.workflows(u.id)?))
}
async fn save_workflow(
    State(a): State<App>,
    u: User,
    Json(mut w): Json<Workflow>,
) -> ApiResult<Json<Workflow>> {
    let lifecycle = a.lifecycle.clone();
    let _guard = lifecycle.read().await;
    if w.id.is_empty() {
        w.id = id();
    }
    if w.id.len() > 80 || w.nodes.len() > 200 || w.edges.len() > 600 || w.name.chars().count() > 160
    {
        return Err(bad("Bozza troppo grande"));
    }
    a.store.save_workflow(u.id, &w)?;
    Ok(Json(a.store.workflow(u.id, &w.id)?))
}
#[derive(Deserialize)]
struct RenameWorkflow {
    name: String,
}
async fn rename_workflow(
    State(a): State<App>,
    u: User,
    Path(id): Path<String>,
    Json(body): Json<RenameWorkflow>,
) -> ApiResult<Json<Workflow>> {
    let lifecycle = a.lifecycle.clone();
    let _guard = lifecycle.read().await;
    Ok(Json(a.store.rename_workflow(u.id, &id, &body.name)?))
}
async fn validate(
    State(a): State<App>,
    u: User,
    Json(w): Json<Workflow>,
) -> ApiResult<Json<Value>> {
    crate::subworkflows::validate_tree(&a, u.id, &w)?;
    Ok(Json(json!({"valid":true})))
}
#[derive(Deserialize)]
struct RunFilter {
    workflow_id: Option<String>,
}
async fn active_workflow_count(State(a): State<App>, u: User) -> ApiResult<Json<Value>> {
    Ok(Json(json!({"count":a.store.active_workflow_count(u.id)?})))
}
/// A run shows the current name of its workflow; the name saved with the run only when the workflow was deleted.
pub(crate) fn run_name<'a>(names: &'a BTreeMap<String, String>, run: &'a Run) -> &'a str {
    names.get(&run.workflow.id).unwrap_or(&run.workflow.name)
}
async fn runs(
    State(a): State<App>,
    u: User,
    Query(filter): Query<RunFilter>,
) -> ApiResult<Json<Value>> {
    let runs = match filter.workflow_id {
        Some(id) => a.store.workflow_runs(u.id, &id)?,
        None => a.store.runs(u.id)?,
    };
    let names = a.store.workflow_names(u.id)?;
    let summaries = runs.iter().map(|r| -> anyhow::Result<Value> {
        let schedule_id = crate::schedules::run_schedule(&a, u.id, &r.id)?;
        Ok(json!({"id":r.id,"name":run_name(&names, r),"workflow_id":r.workflow.id,"status":r.status,"current":r.current,"created":r.created,"updated":r.updated,"parent":r.parent,"schedule_id":schedule_id,"execution":r.execution}))
    }).collect::<anyhow::Result<Vec<_>>>()?;
    Ok(Json(json!(summaries)))
}
#[derive(Deserialize)]
pub(crate) struct StartRun {
    #[serde(default)]
    pub locale: Option<String>,
    pub workflow_id: String,
    #[serde(default)]
    pub input: String,
    pub base_run: Option<String>,
    #[serde(default)]
    pub allow_large_source_copy: bool,
    /// Sent only by the interface after the person chose Create in the dialog about missing
    /// Source folders: never set by schedules, sub-workflows or A2A.
    #[serde(default)]
    pub create_missing_source_folders: bool,
    pub execution: Option<ExecutionPolicy>,
}
async fn create_run(
    State(a): State<App>,
    u: User,
    Json(b): Json<StartRun>,
) -> Result<Json<Run>, axum::response::Response> {
    let lifecycle = a.lifecycle.clone();
    let _guard = lifecycle.write().await;
    match prepare_run(&a, u.id, b, None).await {
        Ok(r) => Ok(Json(r)),
        // Missing Source folders: the code and the list let the interface offer to create them.
        Err(e) => Err(match e.downcast_ref::<crate::storage::MissingSourceFolders>() {
            Some(m) => (StatusCode::CONFLICT, Json(json!({"error":e.to_string(),"code":"source_folders_missing","missing":m.0}))).into_response(),
            None => auth::ApiError::from(e).into_response(),
        }),
    }
}
pub(crate) async fn prepare_run(a: &App, uid: i64, b: StartRun, reserved_id: Option<String>) -> anyhow::Result<Run> {
    crate::auth::ensure_active(a, uid)?;
    let mut w = a.store.workflow(uid, &b.workflow_id)?;
    if let Some(policy) = b.execution {
        crate::supervision::validate(&policy)?;
        w.execution = policy;
    }
    crate::supervision::ensure_model_matches(&a.store.settings(uid)?, &w.execution)?;
    crate::templates::resolve_report_language(&mut w, b.locale.as_deref())?;
    engine::validate_start(a, uid, &w)?;
    crate::agent_auth::ensure_agents_configured(a, uid, &w).await?;
    for folder in crate::storage::check_source_folders(a, &w, b.base_run.is_some(), b.create_missing_source_folders)? {
        tracing::info!(user = uid, folder = %folder.display(), "Created a missing Source folder at run start");
    }
    let copy_limit = a.store.settings(uid)?.source_copy_limit_bytes()?;
    for (i, n) in w.nodes.iter().filter(|n| n.kind == "Source").enumerate() {
        if n.source_type == "folder"
            && !crate::source_access::direct(n)
            && !(i == 0 && b.base_run.is_some())
        {
            let path = crate::storage::node_source_folder(a, n)?;
            let bytes = crate::artifacts::blocking(move || crate::agents::source_copy_size(&path, copy_limit)).await?;
            if bytes > copy_limit && !b.allow_large_source_copy {
                anyhow::bail!(
                    "La cartella supera {} MiB: conferma la copia oppure scegli Modifica sorgente permanentemente",
                    copy_limit / (1024 * 1024)
                );
            }
        }
    }
    let r = engine::create_reserved(a, uid, w, b.input, b.base_run, reserved_id).await?;
    engine::launch(a.clone(), uid, r.id.clone())?;
    Ok(r)
}

async fn run(State(a): State<App>, u: User, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let r = a.store.run(u.id, &id)?;
    let workspace_successor: Option<String> = a.store.db.lock().unwrap().query_row(
        "SELECT id FROM runs WHERE user_id=? AND json_extract(json,'$.context.workspace-predecessor')=? LIMIT 1",
        rusqlite::params![u.id,id],|row|row.get(0)).optional().map_err(anyhow::Error::from)?;
    let artifact_app=&a;
    let artifacts=a.store.artifacts(u.id,&id)?.iter().map(|a|json!({"id":a.id,"node":a.node,"path":a.path,"version":a.version,"hash":a.hash,"session":a.session,"turn":a.turn,"created":a.created,"file":crate::artifacts::file_info(artifact_app,u.id,&r,a)})).collect::<Vec<_>>();
    let names = a.store.workflow_names(u.id)?;
    let children = r.children.iter().map(|call| {
        let child = a.store.run(u.id, &call.run)?;
        Ok(json!({"id":child.id,"node":call.node,"attempt":call.attempt,"name":run_name(&names, &child),"status":child.status,"current":child.current,"created":child.created}))
    }).collect::<anyhow::Result<Vec<Value>>>()?;
    let mut attention = r.clone();
    for _ in 0..crate::subworkflows::MAX_DEPTH {
        if attention.pending.is_some() {
            break;
        }
        let Some(call) = attention.children.iter().rev().find(|c| {
            c.node == attention.current && Some(&c.attempt) == attention.attempts.get(&c.node)
        }) else {
            break;
        };
        attention = a.store.run(u.id, &call.run)?;
    }
    let review_run = attention.pending.as_ref().map(|_| attention.id.clone());
    Ok(Json(
        json!({"workspace_successor":workspace_successor,"revision_available":crate::revision::is_available(&a,u.id,&r),"continue_nodes":crate::continuation::candidates(&a,u.id,&r),"run":r,"children":children,"review_run":review_run,"artifacts":artifacts,"decisions":a.store.decisions(u.id,&id)?}),
    ))
}
#[derive(Deserialize)]
struct Resume {
    #[serde(default)]
    acknowledge: bool,
}
async fn start(
    State(a): State<App>,
    u: User,
    Path(id): Path<String>,
    Json(b): Json<Resume>,
) -> ApiResult<Json<Value>> {
    let lifecycle = a.lifecycle.clone();
    let _guard = lifecycle.read().await;
    let r = a.store.run(u.id, &id)?;
    if r.pending.as_ref().is_some_and(|p| {
        r.execution.mode == ExecutionMode::Interactive
            || (r.execution.mode == ExecutionMode::Assisted && p.proposal.is_some())
    }) {
        return Err(bad("Rispondi alla review in attesa"));
    }
    if r.status == "completed" {
        return Err(bad("Run già completato: crea una nuova esecuzione"));
    }
    if ["failed", "interrupted"].contains(&r.status.as_str()) && !b.acknowledge {
        return Err(bad("Conferma il riesame degli effetti prima del retry"));
    }
    engine::launch(a, u.id, id)?;
    Ok(Json(json!({"ok":true})))
}
#[derive(Deserialize)]
struct ContinueRun {
    node: String,
    #[serde(default)]
    acknowledge: bool,
}
async fn continue_run(
    State(a): State<App>,
    u: User,
    Path(id): Path<String>,
    Json(b): Json<ContinueRun>,
) -> ApiResult<Json<Value>> {
    let lifecycle = a.lifecycle.clone();
    let _guard = lifecycle.write().await;
    crate::continuation::prepare(&a, u.id, &id, &b.node, b.acknowledge)?;
    engine::launch(a, u.id, id)?;
    Ok(Json(json!({"ok":true})))
}
#[derive(Deserialize)]
struct RevisionBody {
    workflow: Workflow,
    node: Option<String>,
    #[serde(default)]
    token: String,
    #[serde(default)]
    acknowledge: bool,
}
async fn revision_preview(
    State(a): State<App>,
    u: User,
    Path(id): Path<String>,
    Json(b): Json<RevisionBody>,
) -> ApiResult<Json<crate::revision::Plan>> {
    let lifecycle = a.lifecycle.clone();
    let _guard = lifecycle.read().await;
    Ok(Json(crate::artifacts::blocking(move || crate::revision::preview(
        &a, u.id, &id, &b.workflow, b.node.as_deref(),
    )).await?))
}
async fn revision_create(
    State(a): State<App>,
    u: User,
    Path(id): Path<String>,
    Json(b): Json<RevisionBody>,
) -> ApiResult<Json<Run>> {
    let lifecycle = a.lifecycle.clone();
    let _guard = lifecycle.write().await;
    if !b.acknowledge {
        return Err(bad("Conferma l’anteprima prima di continuare"));
    }
    let (r, created) =
        crate::revision::create(&a, u.id, &id, b.workflow, b.node.as_deref(), &b.token).await?;
    if created && let Err(error) = engine::launch(a.clone(), u.id, r.id.clone()) {
        let mut saved = a.store.run(u.id, &r.id)?;
        saved.error = Some(format!(
            "Run creata; avvio non riuscito: {error}. Usa Riprendi per riprovare."
        ));
        a.store.save_run(u.id, &saved)?;
    }
    Ok(Json(a.store.run(u.id, &r.id)?))
}

async fn stop(State(a): State<App>, u: User, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let lifecycle = a.lifecycle.clone();
    let _guard = lifecycle.write().await;
    crate::subworkflows::stop(&a, u.id, &id).await?;
    Ok(Json(json!({"ok": true})))
}

async fn pause(State(a): State<App>, u: User, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let lifecycle = a.lifecycle.clone();
    let _guard = lifecycle.read().await;
    crate::subworkflows::pause(&a, u.id, &id)?;
    Ok(Json(
        json!({"ok":true,"message":"Pausa al termine del turno attivo: nessuna sessione viene persa"}),
    ))
}
#[derive(Deserialize)]
struct NoteBody {
    text: String,
}
async fn note(
    State(a): State<App>,
    u: User,
    Path(id): Path<String>,
    Json(b): Json<NoteBody>,
) -> ApiResult<Json<Run>> {
    let lifecycle = a.lifecycle.clone();
    let _guard = lifecycle.read().await;
    Ok(Json(engine::annotate(&a, &u, &id, &b.text)?))
}
#[derive(Deserialize)]
struct DecisionBody {
    action: String,
    #[serde(default)]
    answer: String,
}
async fn decide(
    State(a): State<App>,
    u: User,
    Path(id): Path<String>,
    Json(b): Json<DecisionBody>,
) -> ApiResult<Json<Run>> {
    let lifecycle = a.lifecycle.clone();
    let _guard = lifecycle.read().await;
    let before = a.store.run(u.id, &id)?;
    crate::subworkflows::can_launch(&a, u.id, &before)?;
    let r = engine::decide(&a, &u, &id, &b.action, &b.answer)?;
    if r.status != "failed" {
        engine::launch(a, u.id, id)?;
    }
    Ok(Json(r))
}
#[derive(Deserialize, Default)]
struct After {
    #[serde(default)]
    after: i64,
}
async fn events(
    State(a): State<App>,
    u: User,
    Path(id): Path<String>,
    Query(q): Query<After>,
) -> ApiResult<Json<Vec<Event>>> {
    a.store.run(u.id, &id)?;
    Ok(Json(a.store.events(u.id, &id, q.after)?))
}
async fn stream(
    State(a): State<App>,
    u: User,
    Path(id): Path<String>,
    h: HeaderMap,
) -> ApiResult<Sse<impl futures::Stream<Item = Result<SseEvent, Infallible>>>> {
    a.store.run(u.id, &id)?;
    let mut rx = a.bus.subscribe();
    let token_hash = crate::store::hash(
        h.get("cookie")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| {
                s.split(';')
                    .find_map(|p| p.trim().strip_prefix("nodo_session="))
            })
            .unwrap_or(""),
    );
    let after = h
        .get("last-event-id")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let stream = async_stream::stream! {
        let valid=||a.store.db.lock().unwrap().query_row("SELECT count(*) FROM tokens WHERE hash=? AND expires>?",rusqlite::params![token_hash,now()],|r|r.get::<_,i64>(0)).unwrap_or(0)==1;
        // Always reconcile the snapshot on connection, including after a server restart.
        if valid(){yield Ok(SseEvent::default().event("refresh").data("refresh"));}
        let mut cursor=after;
        loop{if !valid(){break}let batch=a.store.events(u.id,&id,cursor).unwrap_or_default();let len=batch.len();for e in batch{cursor=e.seq;yield Ok(SseEvent::default().id(e.seq.to_string()).json_data(&e).unwrap());}if len<500{break}}
        loop{match rx.recv().await{Ok((uid,e))if uid==u.id&&e.run==id=>{if !valid(){break}yield Ok(SseEvent::default().id(e.seq.to_string()).json_data(&e).unwrap());},Ok(_)=>(),Err(tokio::sync::broadcast::error::RecvError::Lagged(_))=>{if !valid(){break}yield Ok(SseEvent::default().event("refresh").data("refresh"));},Err(_)=>break}}
    };
    Ok(Sse::new(stream).keep_alive(KeepAlive::default()))
}
async fn artifact(State(a): State<App>, u: User, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let mut v = a.store.artifact(u.id, &id)?;
    let run = a.store.run(u.id, &v.run)?;
    let settings=a.store.settings(u.id)?;
    let limit=settings.file_preview_limit_bytes()?;
    let decoded=crate::artifacts::text_view(&a,u.id,&v,limit)?;
    let encoding=decoded.as_ref().and_then(|d|d.encoding);
    let preview=decoded.map(|d|d.text);
    let mut info=crate::artifacts::file_info(&a,u.id,&run,&v);
    info.preview=preview.is_some();
    let view=inline_view(&v.path).map(|(kind,_)|kind).filter(|kind|info.size<=limit&&(*kind!="html"||info.preview));
    let reason=if info.preview||view.is_some() {None} else {Some(if info.size>limit {"size"} else {"format"})};
    v.content=preview.unwrap_or_default();v.file=Some(info);
    let safe = render_markdown(&v.content);
    Ok(Json(json!({"artifact":v,"html":safe,"view":view,"encoding":encoding,"preview_reason":reason,"preview_limit_mb":settings.file_preview_limit_mb})))
}
/// Formats the file viewers render themselves, by extension: (kind, content type).
pub(crate) fn inline_view(name:&str)->Option<(&'static str,&'static str)> {
    match std::path::Path::new(name).extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "jpg"|"jpeg"|"jpe"=>Some(("image","image/jpeg")),
        "png"=>Some(("image","image/png")),
        "gif"=>Some(("image","image/gif")),
        "html"|"htm"=>Some(("html","text/html; charset=utf-8")),
        "pdf"=>Some(("pdf","application/pdf")),
        _=>None,
    }
}
/// Serves an agent-written file for display inside the app. The file is untrusted: the
/// sandbox gives it an opaque origin, so its scripts cannot use the session or the API,
/// and the policy allows no network access. Only inline scripts, styles and data: media run.
/// A PDF is the exception: browsers refuse to open their PDF reader in a sandbox, so it is
/// served unsandboxed with its exact type. The reader runs the document in its own
/// isolation and gives it no access to the page that embeds it.
pub(crate) fn inline_response(bytes:Vec<u8>,content_type:&'static str)->axum::response::Response {
    let mut response=axum::body::Body::from(bytes).into_response();
    for (name,value) in [
        (header::CONTENT_TYPE,content_type),
        (header::CONTENT_SECURITY_POLICY,if content_type=="application/pdf" {"default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'self'; base-uri 'none'; form-action 'none'"} else {"sandbox allow-scripts; default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob:; media-src data: blob:; font-src data:; frame-ancestors 'self'; base-uri 'none'; form-action 'none'"}),
        (header::X_FRAME_OPTIONS,"SAMEORIGIN"),
    ] {
        response.headers_mut().insert(name,axum::http::HeaderValue::from_static(value));
    }
    response
}
/// HTML is always sent as UTF-8, so a page saved in a legacy encoding keeps its accents.
pub(crate) fn inline_bytes(bytes:Vec<u8>,content_type:&str)->Vec<u8> {
    if !content_type.starts_with("text/html")||std::str::from_utf8(&bytes).is_ok() {return bytes}
    match crate::artifacts::decode_text(bytes.clone()) {Some(decoded)=>decoded.text.into_bytes(),None=>bytes}
}
async fn artifact_view(State(app): State<App>, user: User, Path(id): Path<String>) -> ApiResult<axum::response::Response> {
    let artifact=app.store.artifact(user.id,&id)?;
    let (_,content_type)=inline_view(&artifact.path).ok_or_else(||bad("Anteprima non disponibile per questo formato"))?;
    let limit=app.store.settings(user.id)?.file_preview_limit_bytes()?;
    let bytes=if let Some(path)=crate::artifacts::download_path(&app,user.id,&artifact)? {
        if tokio::fs::metadata(&path).await.map_err(|e|bad(e.to_string()))?.len()>limit {return Err(bad("Il file supera il limite di anteprima"))}
        tokio::fs::read(path).await.map_err(|e|bad(e.to_string()))?
    } else {artifact.content.into_bytes()};
    if bytes.len() as u64>limit {return Err(bad("Il file supera il limite di anteprima"))}
    Ok(inline_response(inline_bytes(bytes,content_type),content_type))
}
async fn artifact_download(State(app): State<App>, user: User, Path(id): Path<String>) -> ApiResult<axum::response::Response> {
    use tokio::io::AsyncReadExt;
    let artifact=app.store.artifact(user.id,&id)?;
    let body=if let Some(path)=crate::artifacts::download_path(&app,user.id,&artifact)? {
        let mut file=tokio::fs::File::open(path).await.map_err(|e|bad(e.to_string()))?;
        let stream=async_stream::stream! {
            let mut buffer=vec![0u8;65536];
            loop {match file.read(&mut buffer).await {
                Ok(0)=>break,
                Ok(n)=>yield Ok::<_,std::io::Error>(axum::body::Bytes::copy_from_slice(&buffer[..n])),
                Err(error)=>{yield Err(error);break}
            }}
        };
        axum::body::Body::from_stream(stream)
    } else {axum::body::Body::from(artifact.content)};
    let name=std::path::Path::new(&artifact.path).file_name().unwrap_or_default().to_string_lossy();
    let encoded=name.bytes().map(|b|if b.is_ascii_alphanumeric() || b"-_.".contains(&b) {(b as char).to_string()} else {format!("%{b:02X}")}).collect::<String>();
    let mut response=body.into_response();
    response.headers_mut().insert(header::CONTENT_TYPE,axum::http::HeaderValue::from_static("application/octet-stream"));
    response.headers_mut().insert(header::CONTENT_DISPOSITION,format!("attachment; filename*=UTF-8''{encoded}").parse().map_err(|_|bad("Nome file non valido"))?);
    Ok(response)
}
#[derive(Deserialize)]
struct MarkdownPreview {
    text: String,
}
async fn markdown_preview(_u: User, Json(body): Json<MarkdownPreview>) -> ApiResult<Json<Value>> {
    if body.text.len() > 64000 {
        return Err(bad("Commento troppo lungo"));
    }
    Ok(Json(json!({"html":render_markdown(&body.text)})))
}
fn markdown_html(content: &str) -> String {
    let mut html = String::new();
    pulldown_cmark::html::push_html(
        &mut html,
        pulldown_cmark::Parser::new_ext(
            content,
            pulldown_cmark::Options::ENABLE_TABLES
                | pulldown_cmark::Options::ENABLE_TASKLISTS
                | pulldown_cmark::Options::ENABLE_STRIKETHROUGH,
        )
        .map(|event| match event {
            pulldown_cmark::Event::TaskListMarker(checked) => {
                pulldown_cmark::Event::Text(if checked {
                    "[x] ".into()
                } else {
                    "[ ] ".into()
                })
            }
            other => other,
        }),
    );
    html
}
pub(crate) fn render_markdown(content: &str) -> String {
    ammonia::Builder::default()
        .url_schemes(std::collections::HashSet::new())
        .clean(&markdown_html(content))
        .to_string()
}
pub(crate) fn render_chat_markdown(content: &str) -> String {
    ammonia::Builder::default()
        .url_schemes(["http", "https", "mailto"].into_iter().collect())
        .rm_tags(&["img"])
        .clean(&markdown_html(content))
        .to_string()
}

#[cfg(test)]
mod api_key_preview_tests {
    use super::api_key_preview;
    #[test]
    fn previews_never_return_a_complete_key() {
        assert_eq!(api_key_preview(""), None);
        assert_eq!(api_key_preview("sk-12-secret-middle-xyz").as_deref(), Some("sk-12...xyz"));
        assert_eq!(api_key_preview("short").as_deref(), Some("..."));
        assert_eq!(api_key_preview("12345678").as_deref(), Some("..."));
        assert_eq!(api_key_preview("àèìòù-hidden-ééé").as_deref(), Some("àèìòù...ééé"));
    }
}

#[cfg(test)]
mod artifact_download_tests {
    use super::*;
    #[tokio::test]
    async fn artifact_download_preserves_binary_bytes_names_and_ownership() {
        let dir=tempfile::tempdir().unwrap();
        let app=crate::tests::app(dir.path());
        let bytes=b"\0\xffbinary file";
        let hash=crate::store::hash(bytes);
        let path=crate::artifacts::blob_path(&app,1,&hash).unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();std::fs::write(&path,bytes).unwrap();
        let artifact=Artifact {id:id(),run:"run".into(),node:"task".into(),path:"risultato è.bin".into(),version:1,hash,content:String::new(),session:String::new(),turn:1,created:now(),file:Some(ArtifactFile {modified:now() as u64*1000,root:"/data".into(),location:"/data/result.bin".into(),change:"created".into(),size:bytes.len() as u64,preview:false,blob:true})};
        app.store.add_artifact(1,&artifact).unwrap();
        let response=artifact_download(State(app.clone()),User {id:1,email:String::new()},Path(artifact.id.clone())).await.unwrap();
        assert_eq!(response.headers()[header::CONTENT_TYPE],"application/octet-stream");
        assert!(response.headers()[header::CONTENT_DISPOSITION].to_str().unwrap().contains("risultato%20%C3%A8.bin"));
        assert_eq!(&axum::body::to_bytes(response.into_body(),1024).await.unwrap()[..],bytes);
        assert!(artifact_download(State(app),User {id:2,email:String::new()},Path(artifact.id)).await.is_err());
    }
    #[tokio::test]
    async fn artifact_view_serves_images_html_and_pdf_and_nothing_else() {
        let dir=tempfile::tempdir().unwrap();
        let app=crate::tests::app(dir.path());
        let user=||User {id:1,email:String::new()};
        let add=|name:&str,bytes:&[u8]|{
            let hash=crate::store::hash(bytes);
            let path=crate::artifacts::blob_path(&app,1,&hash).unwrap();
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();std::fs::write(&path,bytes).unwrap();
            let artifact=Artifact {id:id(),run:"run".into(),node:"task".into(),path:name.into(),version:1,hash,content:String::new(),session:String::new(),turn:1,created:now(),file:Some(ArtifactFile {modified:now() as u64*1000,root:"/data".into(),location:format!("/data/{name}"),change:"created".into(),size:bytes.len() as u64,preview:false,blob:true})};
            app.store.add_artifact(1,&artifact).unwrap();artifact.id
        };
        let png=b"\x89PNG\r\n\x1a\n\0pixels";
        for (name,bytes,content_type) in [("out/Chart.PNG",&png[..],"image/png"),("photo.jpeg",&b"\xff\xd8\xff"[..],"image/jpeg"),("anim.gif",&b"GIF89a"[..],"image/gif"),("report.html",&b"<h1>Report</h1><script>parent.document</script>"[..],"text/html; charset=utf-8")] {
            let response=artifact_view(State(app.clone()),user(),Path(add(name,bytes))).await.unwrap();
            assert_eq!(response.headers()[header::CONTENT_TYPE],content_type);
            let policy=response.headers()[header::CONTENT_SECURITY_POLICY].to_str().unwrap();
            assert!(policy.starts_with("sandbox allow-scripts;")&&!policy.contains("allow-same-origin")&&policy.contains("default-src 'none'")&&policy.contains("frame-ancestors 'self'"));
            assert_eq!(response.headers()[header::X_FRAME_OPTIONS],"SAMEORIGIN");
            assert_eq!(&axum::body::to_bytes(response.into_body(),1024).await.unwrap()[..],bytes);
        }
        let legacy=artifact_view(State(app.clone()),user(),Path(add("legacy.htm",b"<p>Attivit\xe0</p>"))).await.unwrap();
        assert_eq!(&axum::body::to_bytes(legacy.into_body(),1024).await.unwrap()[..],"<p>Attività</p>".as_bytes());
        // Other formats are never served inline, whatever their content.
        let pdf=artifact_view(State(app.clone()),user(),Path(add("Manual.PDF",b"%PDF-1.7\n\0binary"))).await.unwrap();
        assert_eq!(pdf.headers()[header::CONTENT_TYPE],"application/pdf");
        let policy=pdf.headers()[header::CONTENT_SECURITY_POLICY].to_str().unwrap();
        assert!(!policy.contains("sandbox")&&!policy.contains("script-src")&&policy.starts_with("default-src 'none';")&&policy.contains("frame-ancestors 'self'"));
        for name in ["script.js","drawing.svg","page.html.txt","page.pdf.html.bin","noextension"] {
            assert!(artifact_view(State(app.clone()),user(),Path(add(name,b"<script>alert(1)</script>"))).await.is_err(),"{name}");
        }
        let image=add("mine.png",png);
        assert!(artifact_view(State(app.clone()),User {id:2,email:String::new()},Path(image.clone())).await.is_err());
        // Over the personal preview limit: no inline view.
        let large=add("large.png",&vec![1u8;1_000_001]);
        app.store.update_settings(1,|settings|{settings.file_preview_limit_mb=1;Ok(())}).unwrap();
        assert!(artifact_view(State(app.clone()),user(),Path(large)).await.is_err());
        assert!(artifact_view(State(app),user(),Path(image)).await.is_ok());
    }
}

#[cfg(test)]
mod settings_isolation_tests {
    use super::*;
    fn user()->User{User{id:1,email:"test@local".into()}}
    #[tokio::test]
    async fn atlassian_settings_are_private_preserved_and_cleared_independently() {
        let dir=tempfile::tempdir().unwrap();let app=crate::tests::app(dir.path());
        let initial=public_settings(&app,&user(),&app.store.settings(1).unwrap());
        let first=patch_settings(State(app.clone()),user(),Json(json!({"revision":initial["_revision"],"changes":{"connections":{"atlassian":{"base_url":"https://demo.atlassian.net","username":"user@example.test","token":"private-bitbucket-token","repository":"workspace/repo"}}}}))).await.unwrap().0;
        assert_eq!(first["connections"]["atlassian"]["token"],"");assert_eq!(first["connections"]["atlassian"]["configured"],true);assert!(!first.to_string().contains("private-bitbucket-token"));
        let next=patch_settings(State(app.clone()),user(),Json(json!({"revision":first["_revision"],"changes":{"connections":{"atlassian":{"token":"","repository":"workspace/other"}}}}))).await.unwrap().0;
        assert_eq!(app.store.settings(1).unwrap().connections["atlassian"].token,"private-bitbucket-token");
        assert!(!std::fs::read(dir.path().join("system/nodo.sqlite")).unwrap().windows(b"private-bitbucket-token".len()).any(|s|s==b"private-bitbucket-token"));
        let other=public_settings(&app,&User{id:2,email:String::new()},&app.store.settings(2).unwrap());assert!(other["connections"].get("atlassian").is_none());
        let changed=patch_settings(State(app.clone()),user(),Json(json!({"revision":next["_revision"],"changes":{"connections":{"atlassian":{"username":"other@example.test","token":""}}}}))).await.unwrap().0;
        assert_eq!(changed["connections"]["atlassian"]["configured"],false);
        let cleared=patch_settings(State(app.clone()),user(),Json(json!({"revision":changed["_revision"],"changes":{"connections":{"atlassian":{"token":"__CLEAR__"}}}}))).await.unwrap().0;assert_eq!(cleared["connections"]["atlassian"]["configured"],false);
    }
    #[tokio::test]
    async fn partial_settings_preserve_other_services_and_reject_stale_writes() {
        let dir=tempfile::tempdir().unwrap();let app=crate::tests::app(dir.path());
        let original=public_settings(&app,&user(),&app.store.settings(1).unwrap());
        let first=patch_settings(State(app.clone()),user(),Json(json!({"revision":original["_revision"],"changes":{"connections":{"servicenow":{"base_url":"https://dev12345.service-now.com","authentication":"basic","username":"api.user","password":"test-pdi-secret"}}}}))).await.unwrap().0;
        let next=patch_settings(State(app.clone()),user(),Json(json!({"revision":first["_revision"],"changes":{"agents":{"pi":{"model":"chosen-model","api_key":"test-pi-key"}}}}))).await.unwrap().0;
        let saved=app.store.settings(1).unwrap();assert_eq!(saved.connections["servicenow"].password,"test-pdi-secret");assert_eq!(saved.agents["pi"].model,"chosen-model");assert_eq!(saved.agents["pi"].api_key,"test-pi-key");
        assert!(!next.to_string().contains("test-pdi-secret"));assert!(!next.to_string().contains("test-pi-key"));
        assert_eq!(save_settings(State(app.clone()),user(),Json(original.clone())).await.unwrap_err().0,StatusCode::CONFLICT);
        assert_eq!(patch_settings(State(app.clone()),user(),Json(json!({"revision":first["_revision"],"changes":{"agents":{"pi":{"model":"stale"}}}}))).await.unwrap_err().0,StatusCode::CONFLICT);
        assert_eq!(save_settings(State(app.clone()),user(),Json(json!({"agents":{}}))).await.unwrap_err().0,StatusCode::CONFLICT);
        assert_eq!(app.store.settings(1).unwrap().agents["pi"].model,"chosen-model");
        assert!(patch_settings(State(app.clone()),user(),Json(json!({"revision":next["_revision"],"changes":{"agents":{"pi":{"model":"should-not-save"}},"connections":{"servicenow":{"base_url":"http://invalid.example"}}}}))).await.is_err());
        assert_eq!(app.store.settings(1).unwrap().agents["pi"].model,"chosen-model");
        let clear=patch_settings(State(app.clone()),user(),Json(json!({"revision":next["_revision"],"changes":{"agents":{"pi":{"api_key":"__CLEAR__"}}}}))).await.unwrap().0;
        assert!(app.store.settings(1).unwrap().agents["pi"].api_key.is_empty());assert_eq!(app.store.settings(1).unwrap().connections["servicenow"].password,"test-pdi-secret");
        assert!(patch_settings(State(app.clone()),user(),Json(json!({"revision":clear["_revision"],"changes":{"unknown":"bad"}}))).await.is_err());
    }
    #[tokio::test]
    async fn concurrent_saves_are_atomic_and_mcp_changes_are_scoped() {
        let dir=tempfile::tempdir().unwrap();let app=crate::tests::app(dir.path());let revision=settings_revision(&app.store.settings(1).unwrap());
        let a=json!({"revision":revision,"changes":{"agents":{"pi":{"model":"first"}}}});
        let b=json!({"revision":revision,"changes":{"agents":{"pi":{"model":"second"}}}});
        let (left,right)=tokio::join!(patch_settings(State(app.clone()),user(),Json(a)),patch_settings(State(app.clone()),user(),Json(b)));
        assert_ne!(left.is_ok(),right.is_ok());let error=if let Err(e)=left{e}else{right.unwrap_err()};assert_eq!(error.0,StatusCode::CONFLICT);
        let revision=settings_revision(&app.store.settings(1).unwrap());
        let added=patch_settings(State(app.clone()),user(),Json(json!({"revision":revision,"changes":{"mcp_servers":{"demo":{"name":"Demo","transport":"stdio","command":"echo","args":[],"env":{"TOKEN":"dummy"},"auth":{"mode":"none"}}}}}))).await.unwrap().0;
        assert_eq!(app.store.settings(1).unwrap().mcp_servers["demo"].env["TOKEN"],"dummy");
        let _ = patch_settings(State(app.clone()),user(),Json(json!({"revision":added["_revision"],"changes":{"mcp_servers":{"demo":null}}}))).await.unwrap();
        let saved=app.store.settings(1).unwrap();assert!(saved.mcp_servers.is_empty());assert!(["first","second"].contains(&saved.agents["pi"].model.as_str()));
    }
    #[tokio::test]
    async fn only_the_first_administrator_saves_mcp_server_variables_by_name() {
        let dir=tempfile::tempdir().unwrap();let app=crate::tests::app(dir.path());
        let server=|names:Value|json!({"mcp_servers":{"service":{"name":"Service","transport":"stdio","command":"python3","args":["server.py"],"env":{"MODE":"test"},"env_from_server":names,"auth":{"mode":"none"}}}});
        let other=User{id:2,email:"other@test.local".into()};
        let revision=settings_revision(&app.store.settings(2).unwrap());
        let refused=patch_settings(State(app.clone()),other.clone(),Json(json!({"revision":revision,"changes":server(json!(["MY_SERVICE_TOKEN"]))}))).await.unwrap_err();
        assert!(refused.1.contains("ID 1"),"{}",refused.1);assert!(app.store.settings(2).unwrap().mcp_servers.is_empty());
        // Literal variables stay available to every account.
        let _ = patch_settings(State(app.clone()),other,Json(json!({"revision":revision,"changes":server(json!([]))}))).await.unwrap();
        let revision=settings_revision(&app.store.settings(1).unwrap());
        for (names,needle) in [(json!(["HOME"]),"HOME"),(json!(["GIT_DIR"]),"GIT_DIR"),(json!(["MODE"]),"MODE"),(json!(["BAD-NAME"]),"Nome")] {
            let error=patch_settings(State(app.clone()),user(),Json(json!({"revision":revision,"changes":server(names)}))).await.unwrap_err();
            assert!(error.1.contains(needle),"{}",error.1);
        }
        let saved=patch_settings(State(app.clone()),user(),Json(json!({"revision":revision,"changes":server(json!(["MY_SERVICE_TOKEN"]))}))).await.unwrap().0;
        assert_eq!(saved["mcp_servers"]["service"]["env_from_server"],json!(["MY_SERVICE_TOKEN"]));
        assert_eq!(app.store.settings(1).unwrap().mcp_servers["service"].env_from_server,vec!["MY_SERVICE_TOKEN".to_string()]);
    }
    #[tokio::test]
    async fn local_endpoint_changes_do_not_reuse_existing_provider_secrets() {
        let dir=tempfile::tempdir().unwrap();let app=crate::tests::app(dir.path());
        let revision=settings_revision(&app.store.settings(1).unwrap());
        let first=patch_settings(State(app.clone()),user(),Json(json!({"revision":revision,"changes":{"agents":{"pi":{"provider":"local","base_url":"http://127.0.0.1:1234/v1","model":"local-model","api_key":"first-endpoint-key"}}}}))).await.unwrap().0;
        assert_eq!(first["agents"]["pi"]["configured"],true);
        let second=patch_settings(State(app.clone()),user(),Json(json!({"revision":first["_revision"],"changes":{"agents":{"pi":{"base_url":"http://127.0.0.1:11434/v1"}}}}))).await.unwrap().0;
        assert!(app.store.settings(1).unwrap().agents["pi"].api_key.is_empty());assert_eq!(second["agents"]["pi"]["configured"],true);
        let keyed=patch_settings(State(app.clone()),user(),Json(json!({"revision":second["_revision"],"changes":{"agents":{"pi":{"api_key":"second-endpoint-key"}}}}))).await.unwrap().0;
        let _=patch_settings(State(app.clone()),user(),Json(json!({"revision":keyed["_revision"],"changes":{"agents":{"pi":{"provider":"openai"}}}}))).await.unwrap();
        assert!(app.store.settings(1).unwrap().agents["pi"].api_key.is_empty());
        let before=serde_json::to_value(app.store.settings(1).unwrap()).unwrap();let revision=settings_revision(&app.store.settings(1).unwrap());
        assert!(patch_settings(State(app.clone()),user(),Json(json!({"revision":revision,"changes":{"agents":{"pi":{"provider":"local","base_url":"file:///tmp/server"}}}}))).await.is_err());
        assert_eq!(serde_json::to_value(app.store.settings(1).unwrap()).unwrap(),before);
    }
    #[tokio::test]
    async fn runs_show_the_current_workflow_name_and_keep_their_own_after_deletion() {
        let dir=tempfile::tempdir().unwrap();let app=crate::tests::app(dir.path());
        let workflow=crate::presets::all().remove(0);let original=workflow.name.clone();
        app.store.save_workflow(1,&workflow).unwrap();app.store.save_workflow(2,&workflow).unwrap();
        let first=crate::engine::create(&app,1,workflow.clone(),"Input".into(),None).await.unwrap();
        let other=crate::engine::create(&app,2,workflow.clone(),"Input".into(),None).await.unwrap();
        let listed=|uid:i64|{let app=app.clone();async move{runs(State(app),User{id:uid,email:String::new()},Query(RunFilter{workflow_id:None})).await.unwrap().0}};
        let name=|rows:&Value,id:&str|rows.as_array().unwrap().iter().find(|row|row["id"]==id).unwrap()["name"].clone();
        assert_eq!(name(&listed(1).await,&first.id),original.as_str());
        app.store.rename_workflow(1,&workflow.id,"Renamed workflow").unwrap();
        // Run list, FinOps and the per-workflow filter show the new name; another user's workflow is unaffected.
        assert_eq!(name(&listed(1).await,&first.id),"Renamed workflow");
        assert_eq!(name(&runs(State(app.clone()),user(),Query(RunFilter{workflow_id:Some(workflow.id.clone())})).await.unwrap().0,&first.id),"Renamed workflow");
        assert_eq!(name(&listed(2).await,&other.id),original.as_str());
        let report=crate::finops::report(&app,1).unwrap();
        assert_eq!(name(&report["runs"],&first.id),"Renamed workflow");assert_eq!(report["workflows"][0]["name"],"Renamed workflow");
        // Storage labels and the child runs listed in a parent run follow the same rule.
        let label=|app:&App|{let app=app.clone();let id=first.id.clone();async move{
            let listing=crate::storage::list(State(app),User{id:1,email:String::new()},Query(serde_json::from_value(json!({"root":"workspaces"})).unwrap())).await.unwrap().0;
            listing["entries"].as_array().unwrap().iter().find(|entry|entry["name"]==id.as_str()).unwrap()["label"].as_str().unwrap().to_string()}};
        let short:String=first.id.chars().take(8).collect();
        assert_eq!(label(&app).await,format!("Renamed workflow · {short}"));
        let mut child_workflow=crate::presets::all().remove(1);child_workflow.name="Child before rename".into();
        app.store.save_workflow(1,&child_workflow).unwrap();
        let child=crate::engine::create(&app,1,child_workflow.clone(),"Input".into(),None).await.unwrap();
        let mut parent=app.store.run(1,&first.id).unwrap();
        parent.children.push(ChildRun{run:child.id.clone(),node:"call".into(),attempt:1});app.store.save_run(1,&parent).unwrap();
        let children=|app:&App|{let app=app.clone();let id=first.id.clone();async move{run(State(app),User{id:1,email:String::new()},Path(id)).await.unwrap().0["children"].clone()}};
        assert_eq!(children(&app).await[0]["name"],"Child before rename");
        app.store.rename_workflow(1,&child_workflow.id,"Child after rename").unwrap();
        assert_eq!(children(&app).await[0]["name"],"Child after rename");assert_eq!(children(&app).await[0]["id"],child.id.as_str());
        // The copy saved with the run is the record of what ran: it is not rewritten.
        assert_eq!(app.store.run(1,&first.id).unwrap().workflow.name,original);
        // A deleted workflow leaves its runs with the name they were saved with.
        app.store.db.lock().unwrap().execute("DELETE FROM workflows WHERE user_id=1 AND id=?",[&workflow.id]).unwrap();
        assert_eq!(name(&listed(1).await,&first.id),original.as_str());
        assert_eq!(name(&crate::finops::report(&app,1).unwrap()["runs"],&first.id),original.as_str());
        assert_eq!(label(&app).await,format!("{original} · {short}"));
        app.store.db.lock().unwrap().execute("DELETE FROM workflows WHERE user_id=1 AND id=?",[&child_workflow.id]).unwrap();
        assert_eq!(children(&app).await[0]["name"],"Child before rename");
    }
    async fn patch_pi(app: &App, uid: i64, pi: Value) -> Value {
        let revision=settings_revision(&app.store.settings(uid).unwrap());
        patch_settings(State(app.clone()),User{id:uid,email:String::new()},Json(json!({"revision":revision,"changes":{"agents":{"pi":pi}}}))).await.unwrap().0
    }
    #[tokio::test]
    async fn pi_keeps_one_private_key_per_provider() {
        let dir=tempfile::tempdir().unwrap();let app=crate::tests::app(dir.path());
        let pi=|app:&App|app.store.settings(1).unwrap().agents["pi"].clone();
        patch_pi(&app,1,json!({"provider":"anthropic","model":"m","api_key":"anthropic-private-key"})).await;
        // Changing provider without a key must not move the previous key onto the new provider.
        let switched=patch_pi(&app,1,json!({"provider":"openrouter"})).await;
        assert!(pi(&app).api_key.is_empty());assert_eq!(pi(&app).provider_keys["anthropic"].api_key,"anthropic-private-key");
        assert!(switched["agents"]["pi"]["api_key_preview"].is_null());assert_eq!(switched["agents"]["pi"]["api_key_previews"]["anthropic"],"anthr...key");
        patch_pi(&app,1,json!({"api_key":"openrouter-private-key"})).await;
        let back=patch_pi(&app,1,json!({"provider":"anthropic"})).await;
        assert_eq!(pi(&app).api_key,"anthropic-private-key");assert_eq!(pi(&app).provider_keys["openrouter"].api_key,"openrouter-private-key");assert!(!pi(&app).provider_keys.contains_key("anthropic"));
        assert_eq!(back["agents"]["pi"]["api_key_previews"],json!({"anthropic":"anthr...key","openrouter":"openr...key"}));
        for text in [back.to_string(),settings(State(app.clone()),user()).await.unwrap().0.to_string()] {
            assert!(!text.contains("anthropic-private-key")&&!text.contains("openrouter-private-key")&&!text.contains("provider_keys"));
        }
        // Clients cannot write or delete stored keys directly, with either save mode.
        let revision=settings_revision(&app.store.settings(1).unwrap());
        assert!(patch_settings(State(app.clone()),user(),Json(json!({"revision":revision,"changes":{"agents":{"pi":{"provider_keys":{"xai":{"api_key":"injected"}}}}}}))).await.is_err());
        let mut full=back.clone();full["_revision"]=json!(revision);full["agents"]["pi"]["provider_keys"]=json!({"xai":{"api_key":"injected"}});
        let _=save_settings(State(app.clone()),user(),Json(full)).await.unwrap();
        assert_eq!(pi(&app).provider_keys.keys().collect::<Vec<_>>(),["openrouter"]);assert_eq!(pi(&app).api_key,"anthropic-private-key");
        // Every stored key is redacted, selected or not.
        let redacted=crate::agents::redact("a=anthropic-private-key b=openrouter-private-key",&app.store.settings(1).unwrap());
        assert_eq!(redacted,"a=[redacted] b=[redacted]");
        // A short selected key that is a prefix of a stored one must not leave the rest of it readable.
        let mut prefixed=app.store.settings(1).unwrap();prefixed.agents.get_mut("pi").unwrap().api_key="openrouter-".into();
        assert_eq!(crate::agents::redact("b=openrouter-private-key",&prefixed),"b=[redacted]");
        // Removing the key removes only the selected provider's key.
        patch_pi(&app,1,json!({"api_key":"__CLEAR__"})).await;
        assert!(pi(&app).api_key.is_empty());assert_eq!(pi(&app).provider_keys["openrouter"].api_key,"openrouter-private-key");
        patch_pi(&app,1,json!({"provider":"openrouter"})).await;
        assert_eq!(pi(&app).api_key,"openrouter-private-key");assert!(pi(&app).provider_keys.is_empty());
        assert!(!std::fs::read(dir.path().join("system/nodo.sqlite")).unwrap().windows(b"openrouter-private-key".len()).any(|s|s==b"openrouter-private-key"));
    }
    #[tokio::test]
    async fn pi_multi_provider_ignores_and_keeps_per_provider_keys() {
        let dir=tempfile::tempdir().unwrap();let app=crate::tests::app(dir.path());
        patch_pi(&app,1,json!({"provider":"openrouter","model":"m","api_key":"openrouter-private-key"})).await;
        patch_pi(&app,1,json!({"provider":"anthropic","api_key":"anthropic-private-key"})).await;
        patch_pi(&app,1,json!({"multi_provider":true,"provider":"openai"})).await;
        let settings=app.store.settings(1).unwrap();
        for provider in ["openrouter","anthropic","openai",""] {
            let config=crate::pi_providers::effective(&settings,provider,"m","").unwrap();
            assert!(config.api_key.is_empty());
            assert!(crate::pi_providers::environment(&config,|_|None).values().all(|value|!value.contains("private-key")));
        }
        assert!(crate::agents::redact("anthropic-private-key openrouter-private-key",&settings).matches("[redacted]").count()==2);
        patch_pi(&app,1,json!({"multi_provider":false,"provider":"openrouter"})).await;
        let pi=app.store.settings(1).unwrap().agents["pi"].clone();
        assert_eq!(pi.api_key,"openrouter-private-key");assert_eq!(pi.provider_keys["anthropic"].api_key,"anthropic-private-key");
        let env=crate::pi_providers::environment(&pi,|_|None);
        assert_eq!(env.get("OPENROUTER_API_KEY").map(String::as_str),Some("openrouter-private-key"));assert!(!env.contains_key("ANTHROPIC_API_KEY"));
    }
    #[tokio::test]
    async fn pi_legacy_key_belongs_to_the_selected_provider_and_local_keys_follow_the_endpoint() {
        let dir=tempfile::tempdir().unwrap();let app=crate::tests::app(dir.path());
        let legacy:Settings=serde_json::from_value(json!({"agents":{"pi":{"provider":"openrouter","model":"m","api_key":"legacy-private-key","multi_provider":false,"base_url":"","effort":"low","codemode":false}}})).unwrap();
        assert!(legacy.agents["pi"].provider_keys.is_empty());app.store.save_settings(1,&legacy).unwrap();
        patch_pi(&app,1,json!({"provider":"local","base_url":"http://127.0.0.1:1234/v1","api_key":"local-private-key"})).await;
        assert_eq!(app.store.settings(1).unwrap().agents["pi"].provider_keys["openrouter"].api_key,"legacy-private-key");
        patch_pi(&app,1,json!({"provider":"openrouter"})).await;
        assert_eq!(app.store.settings(1).unwrap().agents["pi"].api_key,"legacy-private-key");
        // Back to local with the same endpoint: the key returns. With another endpoint it is not used, only put aside.
        let same=patch_pi(&app,1,json!({"provider":"local"})).await;
        assert_eq!(app.store.settings(1).unwrap().agents["pi"].api_key,"local-private-key");assert_eq!(same["agents"]["pi"]["api_key_preview"],"local...key");
        patch_pi(&app,1,json!({"provider":"openrouter"})).await;
        let moved=patch_pi(&app,1,json!({"provider":"local","base_url":"http://127.0.0.1:11434/v1"})).await;
        let pi=app.store.settings(1).unwrap().agents["pi"].clone();
        assert!(pi.api_key.is_empty());assert!(!pi.provider_keys.contains_key("local"));assert_eq!(pi.local_keys[0].base_url,"http://127.0.0.1:1234");assert!(moved["agents"]["pi"]["api_key_previews"].get("local").is_none());
        assert_eq!(pi.provider_keys["openrouter"].api_key,"legacy-private-key");
        // A stored local key stays bound to the endpoint it was put aside with, also when the URL field is empty.
        let mut bound=AgentConfig{provider:"openrouter".into(),..Default::default()};
        bound.provider_keys.insert("local".into(),crate::model::ProviderKey{api_key:"local-private-key".into(),base_url:"http://127.0.0.1:1234/v1".into()});
        assert_eq!(bound.saved_key("local","http://127.0.0.1:1234/v1/"),"local-private-key");
        // The path does not matter; protocol, host and port do.
        for url in ["http://127.0.0.1:1234","http://127.0.0.1:1234/openai/v1"] {assert_eq!(bound.saved_key("local",url),"local-private-key");}
        for url in ["https://127.0.0.1:1234/v1","http://127.0.0.1:1235/v1","http://localhost:1234/v1","http://127.0.0.1:1234.evil.test/v1","http://127.0.0.1:1234@evil.test/v1","not a url"] {assert!(bound.saved_key("local",url).is_empty(),"{url}");}
        if std::env::var("PI_LOCAL_BASE_URL").is_err() {assert!(bound.saved_key("local","").is_empty());}
        bound.provider_keys.get_mut("local").unwrap().base_url.clear();
        assert!(bound.saved_key("local","http://127.0.0.1:1234/v1").is_empty());
    }
    #[tokio::test]
    async fn pi_keeps_one_key_per_local_server() {
        let dir=tempfile::tempdir().unwrap();let app=crate::tests::app(dir.path());
        let pi=|app:&App|app.store.settings(1).unwrap().agents["pi"].clone();
        let previews=|v:&Value|v["agents"]["pi"]["api_key_server_previews"].clone();
        let (a,b)=("http://127.0.0.1:1234","https://llama.example");
        patch_pi(&app,1,json!({"provider":"local","model":"m","base_url":format!("{a}/v1"),"api_key":"server-a-private-key"})).await;
        // Another server without a key: the first key is put aside, not used and not shown for the new server.
        let moved=patch_pi(&app,1,json!({"base_url":format!("{b}/v1")})).await;
        assert!(pi(&app).api_key.is_empty());assert!(moved["agents"]["pi"]["api_key_preview"].is_null());assert!(moved["agents"]["pi"]["api_key_previews"].get("local").is_none());
        assert_eq!(previews(&moved),json!({a:"serve...key"}));
        let env=crate::pi_providers::environment(&pi(&app),|_|None);assert!(!format!("{env:?}").contains("private-key"));
        // Neither runs on the selected server nor on a node's own URL receive a key that was put aside.
        for url in ["",a,b] {assert!(crate::pi_providers::effective(&app.store.settings(1).unwrap(),"","m",url).unwrap().api_key.is_empty());}
        for url in ["https://127.0.0.1:1234","http://127.0.0.1:1235","http://localhost:1234","http://evil.test:1234"] {
            patch_pi(&app,1,json!({"base_url":url})).await;assert!(pi(&app).api_key.is_empty(),"{url}");
        }
        for url in ["http://127.0.0.1:1234@evil.test","http://127.0.0.1:1234.evil.test",""] {assert!(pi(&app).saved_key("local",url).is_empty(),"{url}");}
        // A typed key belongs to the new server only; each one returns on its own server, on any path.
        patch_pi(&app,1,json!({"base_url":b,"api_key":"server-b-private-key"})).await;
        let back=patch_pi(&app,1,json!({"base_url":format!("{a}/other/v1")})).await;
        assert_eq!(pi(&app).api_key,"server-a-private-key");assert_eq!(back["agents"]["pi"]["api_key_preview"],"serve...key");assert_eq!(previews(&back),json!({a:"serve...key",b:"serve...key"}));
        for text in [back.to_string(),settings(State(app.clone()),user()).await.unwrap().0.to_string()] {assert!(!text.contains("private-key")&&!text.contains("local_keys"));}
        // Clients cannot write stored keys, with either save mode.
        let revision=settings_revision(&app.store.settings(1).unwrap());
        assert!(patch_settings(State(app.clone()),user(),Json(json!({"revision":revision,"changes":{"agents":{"pi":{"local_keys":[{"api_key":"injected","base_url":a}]}}}}))).await.is_err());
        let mut full=back.clone();full["_revision"]=json!(revision);full["agents"]["pi"]["local_keys"]=json!([{"api_key":"injected","base_url":"http://injected.test"}]);
        let _=save_settings(State(app.clone()),user(),Json(full)).await.unwrap();
        assert_eq!(pi(&app).local_keys.iter().map(|k|k.api_key.as_str()).collect::<Vec<_>>(),["server-b-private-key"]);
        // Keys put aside are redacted and checked against the other services.
        assert_eq!(crate::agents::redact("a=server-a-private-key b=server-b-private-key",&app.store.settings(1).unwrap()),"a=[redacted] b=[redacted]");
        let mut crossed=app.store.settings(1).unwrap();crossed.connections.entry("servicenow".into()).or_default().password="server-b-private-key".into();
        assert!(reject_cross_service_credentials(&crossed).is_err());
        // Other providers, and saves that do not touch Pi, keep every local key.
        patch_pi(&app,1,json!({"provider":"openrouter","base_url":""})).await;
        assert_eq!(pi(&app).local_keys.len(),2);assert!(pi(&app).api_key.is_empty());
        patch_pi(&app,1,json!({"model":"other"})).await;assert_eq!(pi(&app).local_keys.len(),2);
        patch_pi(&app,1,json!({"provider":"local","base_url":b})).await;assert_eq!(pi(&app).api_key,"server-b-private-key");
        // Replacing or removing a key concerns only the server in the form, for good.
        patch_pi(&app,1,json!({"base_url":a,"api_key":"server-a-new-private-key"})).await;
        patch_pi(&app,1,json!({"base_url":b,"api_key":"__CLEAR__"})).await;
        assert!(pi(&app).api_key.is_empty());
        patch_pi(&app,1,json!({"base_url":a})).await;assert_eq!(pi(&app).api_key,"server-a-new-private-key");assert!(pi(&app).local_keys.is_empty());
        patch_pi(&app,1,json!({"base_url":b})).await;assert!(pi(&app).api_key.is_empty());
        // Only the most recently used servers are remembered.
        for n in 0..12 {patch_pi(&app,1,json!({"base_url":format!("http://s{n}.test/v1"),"api_key":format!("bounded-key-{n}")})).await;}
        let kept=pi(&app).local_keys;assert_eq!(kept.len(),AgentConfig::MAX_LOCAL_KEYS);assert_eq!(kept[0].base_url,"http://s10.test");assert_eq!(kept[9].base_url,"http://s1.test");
        assert!(!std::fs::read(dir.path().join("system/nodo.sqlite")).unwrap().windows(b"bounded-key-3".len()).any(|s|s==b"bounded-key-3"));
    }
    #[tokio::test]
    async fn pi_local_key_of_older_settings_joins_the_keys_per_server() {
        let dir=tempfile::tempdir().unwrap();let app=crate::tests::app(dir.path());
        for (bound,kept) in [("http://127.0.0.1:1234/v1",true),("http://127.0.0.1:1234",true),("",false)] {
            let old=json!({"provider":"openrouter","model":"m","api_key":"cloud-private-key","provider_keys":{"local":{"api_key":"legacy-private-key","base_url":bound},"xai":{"api_key":"xai-private-key","base_url":""}}});
            let mut legacy=app.store.settings(1).unwrap();legacy.agents.insert("pi".into(),serde_json::from_value(old.clone()).unwrap());
            // Loading changes nothing, so the revision of the stored settings stays the same.
            let loaded=serde_json::to_value(&legacy.agents["pi"]).unwrap();assert_eq!(loaded["provider_keys"],old["provider_keys"]);assert!(loaded.get("local_keys").is_none());
            assert_eq!(legacy.agents["pi"].saved_key("local","http://127.0.0.1:1234/x"),if kept {"legacy-private-key"} else {""});
            app.store.save_settings(1,&legacy).unwrap();
            patch_pi(&app,1,json!({"provider":"local","base_url":"http://other.test"})).await;
            let pi=app.store.settings(1).unwrap().agents["pi"].clone();
            assert!(pi.api_key.is_empty());assert_eq!(pi.provider_keys.keys().collect::<Vec<_>>(),["openrouter","xai"]);assert_eq!(pi.local_keys.len(),usize::from(kept));
            patch_pi(&app,1,json!({"base_url":"http://127.0.0.1:1234"})).await;
            assert_eq!(app.store.settings(1).unwrap().agents["pi"].api_key,if kept {"legacy-private-key"} else {""});
        }
    }
    #[tokio::test]
    async fn pi_users_never_inherit_a_local_key_the_admin_put_aside() {
        let dir=tempfile::tempdir().unwrap();let app=crate::tests::app(dir.path());
        patch_pi(&app,1,json!({"provider":"local","model":"m","base_url":"http://a.test","api_key":"admin-a-private-key"})).await;
        patch_pi(&app,1,json!({"base_url":"http://b.test","api_key":"admin-b-private-key"})).await;
        let key=|url:&str|crate::agents::effective_agent_config(&app,2,"pi",&AgentConfig{provider:"local".into(),base_url:url.into(),..Default::default()}).unwrap().api_key;
        assert!(key("http://a.test").is_empty());assert_eq!(key("http://b.test"),"admin-b-private-key");
        let user=app.store.settings(2).unwrap();
        assert_eq!(crate::agents::redact_for_user(&app,2,"admin-a-private-key",&user),"[redacted]");
        assert_eq!(public_settings(&app,&User{id:2,email:String::new()},&user)["agents"]["pi"]["api_key_server_previews"],json!({}));
    }
    #[tokio::test]
    async fn pi_users_inherit_only_the_admins_selected_provider_key() {
        let dir=tempfile::tempdir().unwrap();let app=crate::tests::app(dir.path());
        patch_pi(&app,1,json!({"provider":"openrouter","model":"m","api_key":"admin-openrouter-key"})).await;
        patch_pi(&app,1,json!({"provider":"anthropic","api_key":"admin-anthropic-key"})).await;
        let config=|provider:&str|AgentConfig{provider:provider.into(),model:"m".into(),..Default::default()};
        assert_eq!(crate::agents::effective_agent_config(&app,2,"pi",&config("anthropic")).unwrap().api_key,"admin-anthropic-key");
        assert!(crate::agents::effective_agent_config(&app,2,"pi",&config("openrouter")).unwrap().api_key.is_empty());
        assert_eq!(crate::agents::redact_for_user(&app,2,"admin-openrouter-key",&Settings::default()),"[redacted]");
    }

}

#[cfg(test)]
mod servicenow_oauth_settings_tests {
    use super::*;
    fn user()->User{User{id:1,email:"oauth-settings@test.local".into()}}
    #[tokio::test]
    async fn oauth_settings_are_masked_encrypted_preserved_and_cleared(){
        let dir=tempfile::tempdir().unwrap();let app=crate::tests::app(dir.path());
        let initial=public_settings(&app,&user(),&app.store.settings(1).unwrap());
        let first=patch_settings(State(app.clone()),user(),Json(json!({"revision":initial["_revision"],"changes":{"connections":{"servicenow":{"base_url":"https://dev12345.service-now.com","authentication":"client_credentials","client_id":"client-test","client_secret":"private-client-secret-123","oauth_scope":"useraccount"}}}}))).await.unwrap().0;
        assert_eq!(first["connections"]["servicenow"]["client_secret"],"");assert_eq!(first["connections"]["servicenow"]["configured"],true);assert!(!first.to_string().contains("private-client-secret-123"));
        assert_eq!(app.store.settings(1).unwrap().connections["servicenow"].client_secret,"private-client-secret-123");
        let second=patch_settings(State(app.clone()),user(),Json(json!({"revision":first["_revision"],"changes":{"connections":{"servicenow":{"client_secret":"","oauth_scope":""}}}}))).await.unwrap().0;
        assert_eq!(second["connections"]["servicenow"]["configured"],true);
        let rejected=patch_settings(State(app.clone()),user(),Json(json!({"revision":second["_revision"],"changes":{"agents":{"pi":{"api_key":"private-client-secret-123"}}}}))).await;assert!(rejected.is_err());
        let third=patch_settings(State(app.clone()),user(),Json(json!({"revision":second["_revision"],"changes":{"connections":{"servicenow":{"client_id":"new-client"}}}}))).await.unwrap().0;assert_eq!(third["connections"]["servicenow"]["configured"],false);
        let fourth=patch_settings(State(app.clone()),user(),Json(json!({"revision":third["_revision"],"changes":{"connections":{"servicenow":{"client_secret":"replacement-secret"}}}}))).await.unwrap().0;assert_eq!(fourth["connections"]["servicenow"]["configured"],true);
        let cleared=patch_settings(State(app.clone()),user(),Json(json!({"revision":fourth["_revision"],"changes":{"connections":{"servicenow":{"client_secret":"__CLEAR__"}}}}))).await.unwrap().0;assert_eq!(cleared["connections"]["servicenow"]["configured"],false);
        let bytes=std::fs::read(dir.path().join("system/nodo.sqlite")).unwrap();assert!(!bytes.windows("private-client-secret-123".len()).any(|w|w==b"private-client-secret-123"));
    }
}
