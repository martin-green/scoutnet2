//! Webhooks: kårens system får händelser (t.ex. att en scout har flyttats) som signerade
//! POST-anrop, i stället för att fråga efter ändringar (planen 6.3).
//!
//! Kedjan använder kärnans utbyggnadspunkter: händelsen sparas i outboxen i samma transaktion som
//! ändringen, modulen får den i [`handle_event`] och köar en leverans per mottagare, och varje
//! leverans är ett jobb i kön med återförsök ([`deliver`]).
//!
//! Formatet följer Standard Webhooks (<https://www.standardwebhooks.com>): rubrikerna
//! `webhook-id`, `webhook-timestamp` och `webhook-signature` (`v1,` + base64 av HMAC-SHA256 över
//! `id.tidsstämpel.kropp`). Kroppen innehåller id:n, aldrig personuppgifter. Mottagaren hämtar
//! uppgifterna via API:t med sina egna behörigheter.
//!
//! Skydd mot SSRF: bara `https`, inga adresser i interna nät, ingen omdirigering, och anropet går
//! till den adress som kontrollerades (ingen ny DNS-uppslagning efter kontrollen).

use std::{
    net::{IpAddr, SocketAddr},
    time::{Duration, Instant},
};

use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::{delete, get, post},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use chrono::{DateTime, Utc};
use hmac::{Hmac, KeyInit, Mac};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::Sha256;
use utoipa::ToSchema;
use uuid::Uuid;

use super::compat::load_group;
use crate::{
    AppState,
    auth::CurrentUser,
    authz::Permission,
    error::{ApiError, ApiResult},
    events::{self, Event, NewEvent},
    jobs::{self, Job},
    routes::audit,
};

/// Händelser som kan skickas som webhooks. Modulen prenumererar på dem ([`super::MANIFEST`]).
pub const EVENTS: &[&str] = &[
    events::kind::MEMBER_JOINED,
    events::kind::MEMBER_LEFT,
    events::kind::PLACEMENT_CHANGED,
    crate::modules::attendance::EVENT_RECORDED,
    PING,
];
/// Testhändelse som skickas till en enda mottagare.
pub const PING: &str = "integrations.ping";
/// Jobbet som gör ett anrop.
pub const JOB_DELIVER: &str = "deliver";
/// Schemalagt jobb som gallrar gamla leveranser.
pub const JOB_CLEANUP: &str = "cleanup";

const MAX_ENDPOINTS: i64 = 10;
const TIMEOUT: Duration = Duration::from_secs(10);
const KEEP_DELIVERIES_DAYS: i32 = 30;

// ---------------------------------------------------------------------------------------------
// API för kårens mottagare

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct WebhookInfo {
    pub id: Uuid,
    pub url: String,
    pub description: String,
    /// Händelser som skickas. Tom lista: alla.
    pub events: Vec<String>,
    pub created_at: DateTime<Utc>,
    pub created_by: Option<String>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct WebhookDelivery {
    pub id: i64,
    pub endpoint_id: Uuid,
    pub endpoint_url: String,
    /// Händelsetyp, t.ex. `placement.changed`.
    pub event: String,
    /// `pending` (skickas eller försöks igen), `delivered`, `failed` (gavs upp) eller `cancelled`.
    pub status: String,
    pub attempts: i32,
    pub response_status: Option<i32>,
    pub duration_ms: Option<i32>,
    pub last_error: Option<String>,
    pub created_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Webhooks {
    pub endpoints: Vec<WebhookInfo>,
    /// De senaste 30 leveranserna till kårens mottagare.
    pub deliveries: Vec<WebhookDelivery>,
    /// Händelser som kan väljas.
    pub available_events: Vec<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateWebhook {
    /// `https://…`. Får inte peka på interna nät.
    pub url: String,
    #[serde(default)]
    pub description: String,
    /// Händelser som ska skickas. Tom lista: alla.
    #[serde(default)]
    pub events: Vec<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CreatedWebhook {
    pub info: WebhookInfo,
    /// Nyckeln som anropen signeras med (`whsec_…`). Visas bara nu.
    pub secret: String,
}

const ENDPOINT_SELECT: &str = "SELECT e.id, e.url, e.description, e.events, e.created_at,
        p.first_name || ' ' || p.last_name AS created_by
 FROM webhook_endpoint e LEFT JOIN account a ON a.id = e.created_by LEFT JOIN person p ON p.id = a.person_id";

/// Kårens mottagare och de senaste leveranserna. Kräver `members_manage`.
#[utoipa::path(get, path = "/v1/bodies/{id}/webhooks", tag = "integrations",
    params(("id" = String, Path, description = "Kårens id eller nyckel, t.ex. `group-1001`")),
    responses((status = 200, body = Webhooks), (status = 403, body = crate::error::Problem), (status = 404, body = crate::error::Problem)))]
pub async fn list_webhooks(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(key): Path<String>,
) -> ApiResult<Json<Webhooks>> {
    let (group_id, ..) = load_group(&state, &user, &key).await?;
    let (endpoints, deliveries) = tokio::try_join!(
        sqlx::query_as::<_, WebhookInfo>(sqlx::AssertSqlSafe(format!(
            "{ENDPOINT_SELECT} WHERE e.body_id = $1 AND e.revoked_at IS NULL ORDER BY e.created_at"
        )))
        .bind(group_id)
        .fetch_all(&state.db),
        sqlx::query_as::<_, WebhookDelivery>(
            "SELECT d.id, d.endpoint_id, e.url AS endpoint_url, ev.kind AS event, d.status, d.attempts, d.response_status, d.duration_ms,
                    d.last_error, d.created_at, d.finished_at
             FROM webhook_delivery d JOIN webhook_endpoint e ON e.id = d.endpoint_id JOIN event ev ON ev.id = d.event_id
             WHERE e.body_id = $1 ORDER BY d.id DESC LIMIT 30",
        )
        .bind(group_id)
        .fetch_all(&state.db),
    )?;
    Ok(Json(Webhooks { endpoints, deliveries, available_events: EVENTS.iter().map(|e| (*e).into()).collect() }))
}

/// Lägger till en mottagare. Adressen kontrolleras direkt (https, inte interna nät).
#[utoipa::path(post, path = "/v1/bodies/{id}/webhooks", tag = "integrations",
    params(("id" = String, Path, description = "Kårens id eller nyckel")),
    request_body = CreateWebhook,
    responses((status = 201, body = CreatedWebhook), (status = 400, body = crate::error::Problem), (status = 403, body = crate::error::Problem)))]
pub async fn create_webhook(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(key): Path<String>,
    Json(req): Json<CreateWebhook>,
) -> ApiResult<(StatusCode, Json<CreatedWebhook>)> {
    let (group_id, ..) = load_group(&state, &user, &key).await?;
    let description = req.description.trim();
    if description.chars().count() > 80 {
        return Err(ApiError::BadRequest("beskrivningen får vara högst 80 tecken".into()));
    }
    let mut events = req.events.clone();
    events.sort();
    events.dedup();
    events.retain(|e| e != PING);
    if let Some(bad) = events.iter().find(|e| !EVENTS.contains(&e.as_str())) {
        return Err(ApiError::BadRequest(format!("okänd händelse: {bad}")));
    }
    let url = req.url.trim();
    let target = check_url(url, state.config.webhook_allow_loopback).await.map_err(ApiError::BadRequest)?;
    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM webhook_endpoint WHERE body_id = $1 AND revoked_at IS NULL")
            .bind(group_id)
            .fetch_one(&state.db)
            .await?;
    if count >= MAX_ENDPOINTS {
        return Err(ApiError::Conflict(format!("en kår kan ha högst {MAX_ENDPOINTS} mottagare")));
    }
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| anyhow::anyhow!("slumptal: {e}"))?;
    let secret = format!("whsec_{}", STANDARD.encode(bytes));
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO webhook_endpoint (body_id, url, description, events, secret, created_by)
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
    )
    .bind(group_id)
    .bind(target.url.as_str())
    .bind(description)
    .bind(&events)
    .bind(&secret)
    .bind(user.0.account_id)
    .fetch_one(&state.db)
    .await?;
    audit(
        &state.db,
        user.0.account_id,
        "webhook.create",
        "body",
        group_id,
        json!({ "webhook": id, "host": target.host, "events": events }),
    )
    .await;
    let info = sqlx::query_as::<_, WebhookInfo>(sqlx::AssertSqlSafe(format!("{ENDPOINT_SELECT} WHERE e.id = $1")))
        .bind(id)
        .fetch_one(&state.db)
        .await?;
    Ok((StatusCode::CREATED, Json(CreatedWebhook { info, secret })))
}

/// Mottagare som den inloggade får hantera: kårens id.
async fn load_endpoint(state: &AppState, user: &CurrentUser, id: Uuid) -> ApiResult<Uuid> {
    let row: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT e.body_id, b.path::text FROM webhook_endpoint e JOIN body b ON b.id = e.body_id
         WHERE e.id = $1 AND e.revoked_at IS NULL",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await?;
    row.filter(|(_, path)| user.0.can(Permission::MEMBERS_MANAGE, path)).map(|(b, _)| b).ok_or(ApiError::NotFound)
}

/// Tar bort en mottagare. Leveranser som inte har gått iväg avbryts.
#[utoipa::path(delete, path = "/v1/webhooks/{id}", tag = "integrations",
    params(("id" = Uuid, Path, description = "Mottagarens id")),
    responses((status = 204), (status = 404, body = crate::error::Problem)))]
pub async fn revoke_webhook(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let body_id = load_endpoint(&state, &user, id).await?;
    sqlx::query("UPDATE webhook_endpoint SET revoked_at = now() WHERE id = $1").bind(id).execute(&state.db).await?;
    audit(&state.db, user.0.account_id, "webhook.revoke", "body", body_id, json!({ "webhook": id })).await;
    Ok(StatusCode::NO_CONTENT)
}

/// Skickar en testhändelse (`integrations.ping`) till mottagaren, genom hela kedjan: outbox, kö och anrop.
#[utoipa::path(post, path = "/v1/webhooks/{id}/ping", tag = "integrations",
    params(("id" = Uuid, Path, description = "Mottagarens id")),
    responses((status = 202), (status = 404, body = crate::error::Problem)))]
pub async fn ping_webhook(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let body_id = load_endpoint(&state, &user, id).await?;
    crate::modules::require(&state, super::ID, &body_path(&state, body_id).await?).await?;
    let mut tx = state.db.begin().await?;
    events::publish(
        &mut tx,
        NewEvent {
            kind: PING,
            subject_type: "webhook",
            subject_id: id,
            body_id,
            data: json!({}),
            actor: Some(user.0.account_id),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::ACCEPTED)
}

async fn body_path(state: &AppState, body_id: Uuid) -> ApiResult<String> {
    Ok(sqlx::query_scalar("SELECT path::text FROM body WHERE id = $1").bind(body_id).fetch_one(&state.db).await?)
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/v1/bodies/{id}/webhooks", get(list_webhooks).post(create_webhook))
        .route("/v1/webhooks/{id}", delete(revoke_webhook))
        .route("/v1/webhooks/{id}/ping", post(ping_webhook))
}

// ---------------------------------------------------------------------------------------------
// Händelser och leveranser (jobbkön)

/// En händelse har sparats: köa en leverans till varje mottagare i kåren (eller överliggande
/// enhet) som vill ha den. Tål att köras flera gånger, eftersom en leverans finns en gång per
/// mottagare och händelse.
pub async fn handle_event(state: &AppState, event: &Event) -> anyhow::Result<()> {
    let Some(path) = &event.body_path else { return Ok(()) };
    // En testhändelse går bara till den mottagare som den gäller.
    let only = (event.kind == PING).then_some(event.subject_id);
    let mut tx = state.db.begin().await?;
    let created: Vec<i64> = sqlx::query_scalar(
        "INSERT INTO webhook_delivery (endpoint_id, event_id)
         SELECT e.id, $3 FROM webhook_endpoint e JOIN body b ON b.id = e.body_id
         WHERE e.revoked_at IS NULL AND b.path @> $1::ltree
           AND ($4::uuid IS NULL OR e.id = $4)
           AND ($4::uuid IS NOT NULL OR cardinality(e.events) = 0 OR $2 = ANY(e.events))
         ON CONFLICT (endpoint_id, event_id) DO NOTHING
         RETURNING id",
    )
    .bind(path)
    .bind(&event.kind)
    .bind(event.id)
    .bind(only)
    .fetch_all(&mut *tx)
    .await?;
    for id in created {
        jobs::enqueue(&mut tx, super::ID, JOB_DELIVER, json!({ "delivery_id": id })).await?;
    }
    tx.commit().await?;
    Ok(())
}

#[derive(Debug, sqlx::FromRow)]
struct DeliveryRow {
    status: String,
    url: String,
    secret: String,
    revoked: bool,
    event_id: i64,
    kind: String,
    subject_type: String,
    subject_id: Uuid,
    occurred_at: DateTime<Utc>,
    data: serde_json::Value,
    body_id: Option<Uuid>,
    body_kind: Option<String>,
    body_number: Option<i32>,
}

/// Gör ett anrop. Ett fel ger ett nytt försök via jobbkön. Efter sista försöket ges leveransen upp.
pub async fn deliver(state: &AppState, job: &Job) -> anyhow::Result<()> {
    let id = job.payload["delivery_id"].as_i64().ok_or_else(|| anyhow::anyhow!("delivery_id saknas"))?;
    let Some(d) = sqlx::query_as::<_, DeliveryRow>(
        "SELECT d.status, e.url, e.secret, e.revoked_at IS NOT NULL AS revoked, ev.id AS event_id, ev.kind,
                ev.subject_type, ev.subject_id, ev.occurred_at, ev.data, b.id AS body_id, b.kind AS body_kind,
                b.number AS body_number
         FROM webhook_delivery d JOIN webhook_endpoint e ON e.id = d.endpoint_id JOIN event ev ON ev.id = d.event_id
         LEFT JOIN body b ON b.id = ev.body_id
         WHERE d.id = $1",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await?
    else {
        return Ok(());
    };
    if d.status != "pending" {
        return Ok(());
    }
    if d.revoked {
        sqlx::query("UPDATE webhook_delivery SET status = 'cancelled', finished_at = now() WHERE id = $1")
            .bind(id)
            .execute(&state.db)
            .await?;
        return Ok(());
    }

    let msg_id = format!("evt_{}", d.event_id);
    let payload = json!({
        "id": msg_id,
        "type": d.kind,
        "occurred_at": d.occurred_at,
        "body": d.body_id.map(|id| json!({ "id": id, "kind": d.body_kind, "number": d.body_number })),
        "subject": { "type": d.subject_type, "id": d.subject_id },
        "data": d.data,
    });
    let body = serde_json::to_vec(&payload)?;
    let timestamp = Utc::now().timestamp();
    let signature = sign(&d.secret, &msg_id, timestamp, &body)?;

    let started = Instant::now();
    let result = send(state, &d.url, &msg_id, timestamp, &signature, body).await;
    let duration_ms = i32::try_from(started.elapsed().as_millis()).unwrap_or(i32::MAX);
    let (status_code, error) = match result {
        Ok(code) if (200..300).contains(&code) => (Some(i32::from(code)), None),
        Ok(code) => (Some(i32::from(code)), Some(format!("mottagaren svarade {code}"))),
        Err(e) => (None, Some(e)),
    };
    let status = match &error {
        None => "delivered",
        Some(_) if job.is_last_attempt() => "failed",
        Some(_) => "pending",
    };
    sqlx::query(
        "UPDATE webhook_delivery SET status = $2, attempts = attempts + 1, response_status = $3, duration_ms = $4,
                last_error = $5, finished_at = CASE WHEN $2 = 'pending' THEN NULL ELSE now() END
         WHERE id = $1",
    )
    .bind(id)
    .bind(status)
    .bind(status_code)
    .bind(duration_ms)
    .bind(&error)
    .execute(&state.db)
    .await?;
    match error {
        Some(e) => anyhow::bail!(e),
        None => Ok(()),
    }
}

/// Gallrar leveranser äldre än 30 dagar.
pub async fn cleanup(state: &AppState) -> anyhow::Result<()> {
    sqlx::query("DELETE FROM webhook_delivery WHERE created_at < now() - make_interval(days => $1)")
        .bind(KEEP_DELIVERIES_DAYS)
        .execute(&state.db)
        .await?;
    Ok(())
}

/// Signatur enligt Standard Webhooks: `v1,` + base64(HMAC-SHA256(nyckel, `id.tidsstämpel.kropp`)).
fn sign(secret: &str, msg_id: &str, timestamp: i64, body: &[u8]) -> anyhow::Result<String> {
    let key = STANDARD.decode(secret.strip_prefix("whsec_").unwrap_or(secret))?;
    let mut mac = Hmac::<Sha256>::new_from_slice(&key).map_err(|e| anyhow::anyhow!("nyckel: {e}"))?;
    mac.update(format!("{msg_id}.{timestamp}.").as_bytes());
    mac.update(body);
    Ok(format!("v1,{}", STANDARD.encode(mac.finalize().into_bytes())))
}

async fn send(
    state: &AppState,
    url: &str,
    msg_id: &str,
    timestamp: i64,
    signature: &str,
    body: Vec<u8>,
) -> Result<u16, String> {
    let target = check_url(url, state.config.webhook_allow_loopback).await?;
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(TIMEOUT)
        .connect_timeout(Duration::from_secs(5))
        .user_agent("Scoutnet2-Webhooks/0.1")
        // Anropet går till de adresser som kontrollerades, inte till en ny DNS-uppslagning.
        .resolve_to_addrs(&target.host, &target.addrs)
        .build()
        .map_err(|e| e.to_string())?;
    let response = client
        .post(target.url)
        .header("content-type", "application/json")
        .header("webhook-id", msg_id)
        .header("webhook-timestamp", timestamp.to_string())
        .header("webhook-signature", signature)
        .body(body)
        .send()
        .await
        .map_err(|e| format!("kunde inte nå mottagaren: {e}"))?;
    Ok(response.status().as_u16())
}

// ---------------------------------------------------------------------------------------------
// Kontroll av adressen (SSRF)

#[derive(Debug)]
struct Target {
    url: Url,
    host: String,
    addrs: Vec<SocketAddr>,
}

/// Godkänner bara `https` till publika adresser. Med `allow_loopback` (utveckling) går även
/// `http` till den egna datorn.
async fn check_url(raw: &str, allow_loopback: bool) -> Result<Target, String> {
    let url = Url::parse(raw).map_err(|_| "ogiltig adress".to_owned())?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err("adressen får inte innehålla användarnamn eller lösenord".into());
    }
    let host = url.host_str().ok_or("adressen saknar värd")?.trim_matches(['[', ']']).to_owned();
    let port = url.port_or_known_default().ok_or("adressen saknar port")?;
    let addrs: Vec<SocketAddr> =
        tokio::net::lookup_host((host.as_str(), port)).await.map_err(|_| format!("hittar inte {host}"))?.collect();
    if addrs.is_empty() {
        return Err(format!("hittar inte {host}"));
    }
    let loopback = addrs.iter().all(|a| a.ip().is_loopback());
    match url.scheme() {
        "https" => {}
        "http" if allow_loopback && loopback => {}
        _ => return Err("adressen måste börja med https://".into()),
    }
    if !(allow_loopback && loopback)
        && let Some(bad) = addrs.iter().find(|a| !is_public(a.ip()))
    {
        return Err(format!("{host} pekar på en intern adress ({})", bad.ip()));
    }
    Ok(Target { url, host, addrs })
}

/// Sant för adresser på internet. Falskt för den egna datorn, privata och interna nät,
/// länklokala adresser (bl.a. molnets metadatatjänst 169.254.169.254) och liknande.
fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            !(v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
                || v4.is_documentation()
                || a == 0
                || (a == 100 && (64..128).contains(&b)) // delad adressrymd (CGNAT)
                || (a == 198 && (b == 18 || b == 19)) // test av nätutrustning
                || a >= 240)
        }
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => is_public(IpAddr::V4(v4)),
            None => {
                !(v6.is_loopback()
                    || v6.is_unspecified()
                    || v6.is_multicast()
                    || v6.is_unique_local()
                    || v6.is_unicast_link_local()
                    || v6.segments()[0] == 0x2001 && v6.segments()[1] == 0x0db8)
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn internal_addresses_are_rejected() {
        for ip in [
            "10.0.0.1",
            "172.16.5.4",
            "192.168.1.1",
            "127.0.0.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "::1",
            "fd00::1",
            "fe80::1",
            "::ffff:10.0.0.1",
        ] {
            assert!(!is_public(ip.parse().expect("ip")), "{ip} ska räknas som intern");
        }
        for ip in ["8.8.8.8", "193.11.1.1", "2a00:1450:4001::1"] {
            assert!(is_public(ip.parse().expect("ip")), "{ip} ska räknas som publik");
        }
    }

    #[tokio::test]
    async fn only_https_to_public_hosts() {
        assert!(check_url("http://127.0.0.1:9/x", false).await.is_err(), "http och loopback utan undantag");
        assert!(check_url("https://127.0.0.1:9/x", false).await.is_err(), "loopback");
        assert!(check_url("http://127.0.0.1:9/x", true).await.is_ok(), "undantaget för utveckling");
        assert!(check_url("https://user:pw@127.0.0.1/x", true).await.is_err(), "inloggning i adressen");
        assert!(check_url("ftp://127.0.0.1/x", true).await.is_err());
        assert!(check_url("http://10.0.0.1/x", true).await.is_err(), "undantaget gäller bara den egna datorn");
    }

    #[test]
    fn signature_matches_standard_webhooks_example() {
        // Exempel från Standard Webhooks-specifikationen.
        let secret = "whsec_MfKQ9r8GKYqrTwjUPD8ILPZIo2LaLaSw";
        let body = br#"{"test": 2432232314}"#;
        let sig = sign(secret, "msg_p5jXN8AQM9LWM0D4loKWxJek", 1_614_265_330, body).expect("signatur");
        assert_eq!(sig, "v1,g0hM9SsE+OTPJTGt/tmIKtSyZlE3uFJELVlNIOLJ1OE=");
    }
}
