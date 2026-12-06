//! API för E-postlistor: listor, mottagare, egna listor, förhandsvisning, utskick och arkiv.

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::ToSchema;
use uuid::Uuid;

use super::{
    ID, MANAGE, SEND,
    lists::{self, ListDef, Recipient},
    mail, render,
};
use crate::{
    AppState,
    auth::CurrentUser,
    authz::{Permission, role_label},
    error::{ApiError, ApiResult},
    jobs::{self, Job},
    modules::person_path,
    routes::{audit, bodies::load_visible_body},
};

/// Högst så många utskick per enhet och dygn (skydd mot missbruk, avsnitt 6.3).
const MAX_PER_DAY: i64 = 20;
/// Bilagor sammanlagt. API:t tar emot högst 1 MiB JSON, och bilagorna skickas som base64.
const MAX_ATTACHMENTS: usize = 700 * 1024;
const BOUNCE_ADDRESS: &str = "studs@lists.scouterna.se";

const CATEGORIES: [&str; 3] = ["information", "kallelse", "nyhetsbrev"];

async fn load_unit(state: &AppState, user: &CurrentUser, key: &str, perm: Permission) -> ApiResult<(Uuid, String)> {
    let (id, kind, path) = load_visible_body(state, user, key, Permission::MEMBERS_READ).await?;
    if !matches!(kind.as_str(), "group" | "troop") {
        return Err(ApiError::BadRequest("e-postlistor finns för kårer och avdelningar".into()));
    }
    if !user.0.can(perm, &path) {
        return Err(ApiError::Forbidden);
    }
    Ok((id, path))
}

/// Bara listor vars enhet den inloggade får skicka till.
fn sendable(user: &CurrentUser, l: &ListDef) -> bool {
    user.0.can(SEND, &l.owner_path)
}

/// Rollnycklar i skälen visas med rollens namn.
fn readable(mut r: Recipient) -> Recipient {
    for reason in &mut r.reasons {
        if let Some(rest) = reason.strip_prefix("Roll: ")
            && let Some((key, unit)) = rest.split_once(" i ")
        {
            *reason = format!("{} i {unit}", role_label(key));
        }
    }
    r
}

async fn resolve_all(state: &AppState, user: &CurrentUser, chosen: &[ListDef]) -> ApiResult<Vec<Recipient>> {
    let mut all = Vec::new();
    for l in chosen {
        all.extend(lists::resolve(state, &user.0, l).await?.into_iter().map(readable));
    }
    Ok(lists::merge(all))
}

// ---------------------------------------------------------------------------------------------
// Listor

#[derive(Debug, Serialize, ToSchema)]
pub struct ListInfo {
    #[serde(flatten)]
    pub list: ListDef,
    pub recipients: usize,
    /// Mottagare som saknar e-postadress.
    pub missing_email: usize,
    pub can_send: bool,
    /// Egen lista som den inloggade får ta bort.
    pub can_delete: bool,
}

/// Enhetens listor (för en kår även avdelningarnas) med antal mottagare. Kräver `mailing_lists_send`.
#[utoipa::path(get, path = "/v1/bodies/{id}/mail/lists", tag = "mailing_lists",
    params(("id" = String, Path, description = "Kårens eller avdelningens id eller nyckel")),
    responses((status = 200, body = [ListInfo]), (status = 403, body = crate::error::Problem), (status = 404, body = crate::error::Problem)))]
pub async fn get_lists(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(key): Path<String>,
) -> ApiResult<Json<Vec<ListInfo>>> {
    let (id, _) = load_unit(&state, &user, &key, SEND).await?;
    let mut out = Vec::new();
    for l in lists::lists_for(&state.db, id).await? {
        if !user.0.can(Permission::MEMBERS_READ, &l.owner_path) {
            continue;
        }
        let rs = lists::resolve(&state, &user.0, &l).await?;
        let merged = lists::merge(rs);
        out.push(ListInfo {
            recipients: merged.iter().filter(|r| r.email.is_some()).count(),
            missing_email: merged.iter().filter(|r| r.email.is_none()).count(),
            can_send: sendable(&user, &l),
            can_delete: l.kind == "custom" && user.0.can(MANAGE, &l.owner_path),
            list: l,
        });
    }
    Ok(Json(out))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateList {
    pub name: String,
    /// Urval i medlemslistans filterspråk, t.ex. från en sparad vy: `status=active&troop_type=sparare`.
    pub query: String,
    /// `member`, `guardians` eller `both`.
    pub audience: String,
}

/// Skapar en egen lista från ett urval i medlemslistan. Kräver `mailing_lists_manage`.
#[utoipa::path(post, path = "/v1/bodies/{id}/mail/lists", tag = "mailing_lists",
    params(("id" = String, Path, description = "Kårens eller avdelningens id eller nyckel")),
    request_body = CreateList,
    responses((status = 201, body = ListInfo), (status = 400, body = crate::error::Problem), (status = 403, body = crate::error::Problem)))]
pub async fn create_list(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(key): Path<String>,
    Json(req): Json<CreateList>,
) -> ApiResult<(StatusCode, Json<ListInfo>)> {
    let (id, _) = load_unit(&state, &user, &key, MANAGE).await?;
    let name = req.name.trim();
    if name.is_empty() || name.chars().count() > 80 {
        return Err(ApiError::BadRequest("namnet ska vara 1–80 tecken".into()));
    }
    if !["member", "guardians", "both"].contains(&req.audience.as_str()) {
        return Err(ApiError::BadRequest("målgruppen ska vara member, guardians eller both".into()));
    }
    // Sortering och sidor hör inte till urvalet.
    let query: String = req
        .query
        .trim_start_matches('?')
        .split('&')
        .filter(|p| !p.is_empty() && !["sort=", "limit=", "offset="].iter().any(|k| p.starts_with(k)))
        .collect::<Vec<_>>()
        .join("&");
    lists::parse_query(&query)?;
    let list_id: Uuid = sqlx::query_scalar(
        "INSERT INTO mail_list (body_id, name, query, audience, created_by) VALUES ($1, $2, $3, $4, $5) RETURNING id",
    )
    .bind(id)
    .bind(name)
    .bind(&query)
    .bind(&req.audience)
    .bind(user.0.account_id)
    .fetch_one(&state.db)
    .await?;
    audit(&state.db, user.0.account_id, "mail_list.create", "body", id, json!({ "list": list_id, "query": query }))
        .await;
    let l = lists::lists_for(&state.db, id)
        .await?
        .into_iter()
        .find(|l| l.key == format!("custom:{list_id}"))
        .ok_or(ApiError::NotFound)?;
    let merged = lists::merge(lists::resolve(&state, &user.0, &l).await?);
    Ok((
        StatusCode::CREATED,
        Json(ListInfo {
            recipients: merged.iter().filter(|r| r.email.is_some()).count(),
            missing_email: merged.iter().filter(|r| r.email.is_none()).count(),
            can_send: sendable(&user, &l),
            can_delete: true,
            list: l,
        }),
    ))
}

/// Tar bort en egen lista. Utskick som redan har gått finns kvar i arkivet.
#[utoipa::path(delete, path = "/v1/mail/lists/{id}", tag = "mailing_lists",
    params(("id" = Uuid, Path, description = "Listans id")),
    responses((status = 204), (status = 404, body = crate::error::Problem)))]
pub async fn delete_list(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let row: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT l.body_id, b.path::text FROM mail_list l JOIN body b ON b.id = l.body_id WHERE l.id = $1 AND l.archived_at IS NULL",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await?;
    let Some((body_id, _)) = row.filter(|(_, p)| user.0.can(MANAGE, p)) else { return Err(ApiError::NotFound) };
    sqlx::query("UPDATE mail_list SET archived_at = now() WHERE id = $1").bind(id).execute(&state.db).await?;
    audit(&state.db, user.0.account_id, "mail_list.delete", "body", body_id, json!({ "list": id })).await;
    Ok(StatusCode::NO_CONTENT)
}

// ---------------------------------------------------------------------------------------------
// Förhandsvisning och utskick

#[derive(Debug, Deserialize, ToSchema)]
pub struct Draft {
    /// Listornas nycklar.
    pub lists: Vec<String>,
    pub subject: String,
    /// Text i formatet: `# rubrik`, `**fet**`, `*kursiv*`, `- punkt`, `1. nummer`, `[text](https://…)`.
    /// Fält: `{förnamn}`, `{barnets_namn}`, `{avdelning}`.
    pub body: String,
    /// `information`, `kallelse` eller `nyhetsbrev`.
    #[serde(default = "default_category")]
    pub category: String,
    /// Mottagaren som förhandsvisningen visas för (index i listan över mottagare).
    #[serde(default)]
    pub preview_for: Option<usize>,
}

fn default_category() -> String {
    "information".into()
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Preview {
    pub recipients: Vec<Recipient>,
    pub missing_email: Vec<Recipient>,
    pub from: String,
    pub html: String,
    pub text: String,
    /// T.ex. att texten verkar innehålla ett personnummer.
    pub warnings: Vec<String>,
}

struct Prepared {
    chosen: Vec<ListDef>,
    recipients: Vec<Recipient>,
    missing: Vec<Recipient>,
    sender_name: String,
    sender_email: Option<String>,
    from_name: String,
    from_address: String,
    unit_name: String,
}

async fn prepare(state: &AppState, user: &CurrentUser, body_id: Uuid, d: &Draft) -> ApiResult<Prepared> {
    if d.lists.is_empty() || d.lists.len() > 10 {
        return Err(ApiError::BadRequest("välj 1–10 listor".into()));
    }
    if !CATEGORIES.contains(&d.category.as_str()) {
        return Err(ApiError::BadRequest(format!("okänd kategori: {}", d.category)));
    }
    let available = lists::lists_for(&state.db, body_id).await?;
    let mut chosen = Vec::new();
    for k in &d.lists {
        let l =
            available.iter().find(|l| &l.key == k).ok_or_else(|| ApiError::BadRequest(format!("okänd lista: {k}")))?;
        if !sendable(user, l) {
            return Err(ApiError::Forbidden);
        }
        chosen.push(l.clone());
    }
    let (recipients, missing): (Vec<Recipient>, Vec<Recipient>) =
        resolve_all(state, user, &chosen).await?.into_iter().partition(|r| r.email.is_some());
    let (sender_name, sender_email): (String, Option<String>) =
        sqlx::query_as("SELECT first_name || ' ' || last_name, email FROM person WHERE id = $1")
            .bind(user.0.person_id)
            .fetch_one(&state.db)
            .await?;
    let unit_name: String =
        sqlx::query_scalar("SELECT name FROM body WHERE id = $1").bind(chosen[0].owner_id).fetch_one(&state.db).await?;
    Ok(Prepared {
        from_name: format!("{sender_name} via {}", chosen[0].name),
        from_address: chosen[0].address.clone(),
        recipients,
        missing,
        sender_name,
        sender_email,
        unit_name,
        chosen,
    })
}

fn fields(r: &Recipient) -> render::Fields {
    render::Fields { first_name: r.first_name.clone(), child_name: r.child_name.clone(), troop: r.troop.clone() }
}

fn warnings(d: &Draft) -> Vec<String> {
    let mut w = Vec::new();
    if render::looks_like_national_id(&d.body) || render::looks_like_national_id(&d.subject) {
        w.push("Texten verkar innehålla ett personnummer. Skicka inte personnummer med e-post.".into());
    }
    w
}

/// Förhandsvisar ett utskick: mottagare med skäl, de som saknar e-post, och meddelandet för en mottagare.
#[utoipa::path(post, path = "/v1/bodies/{id}/mail/preview", tag = "mailing_lists",
    params(("id" = String, Path, description = "Kårens eller avdelningens id eller nyckel")),
    request_body = Draft,
    responses((status = 200, body = Preview), (status = 400, body = crate::error::Problem), (status = 403, body = crate::error::Problem)))]
pub async fn preview(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(key): Path<String>,
    Json(d): Json<Draft>,
) -> ApiResult<Json<Preview>> {
    let (id, path) = load_unit(&state, &user, &key, SEND).await?;
    if !user.0.can(Permission::MEMBERS_CONTACT_READ, &path) {
        return Err(ApiError::Forbidden);
    }
    let p = prepare(&state, &user, id, &d).await?;
    let sample = p.recipients.get(d.preview_for.unwrap_or(0)).cloned().unwrap_or_else(|| Recipient {
        person_id: None,
        guardian_person_id: None,
        child_id: None,
        name: "Mottagare".into(),
        email: None,
        reasons: Vec::new(),
        first_name: "Förnamn".into(),
        child_name: "Barnets namn".into(),
        troop: "Avdelningen".into(),
    });
    let body = render::fill(&d.body, &fields(&sample));
    Ok(Json(Preview {
        from: format!("{} <{}>", p.from_name, p.from_address),
        html: render::wrap_html(&p.unit_name, &p.chosen[0].name, &render::to_html(&body)),
        text: render::to_text(&body),
        warnings: warnings(&d),
        recipients: p.recipients,
        missing_email: p.missing,
    }))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct NewAttachment {
    pub filename: String,
    /// Filen som base64.
    pub data: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SendMessage {
    #[serde(flatten)]
    pub draft: Draft,
    #[serde(default)]
    pub attachments: Vec<NewAttachment>,
    /// Testutskick till avsändaren själv.
    #[serde(default)]
    pub test: bool,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct MessageSummary {
    pub id: Uuid,
    pub subject: String,
    pub category: String,
    pub sender_name: String,
    pub list_names: Vec<String>,
    pub is_test: bool,
    pub recipient_count: i32,
    pub sent: i64,
    pub failed: i64,
    pub pending: i64,
    pub attachments: i64,
    pub created_at: DateTime<Utc>,
}

/// Filtyp efter innehållet, inte efter filnamnet. Bara PDF, bilder och kalenderfiler i etapp 0.
fn sniff(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(b"%PDF-") {
        Some("application/pdf")
    } else if data.starts_with(&[0x89, b'P', b'N', b'G']) {
        Some("image/png")
    } else if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if data.starts_with(b"GIF8") {
        Some("image/gif")
    } else if data.starts_with(b"BEGIN:VCALENDAR") {
        Some("text/calendar")
    } else {
        None
    }
}

const SUMMARY_SELECT: &str =
    "SELECT m.id, m.subject, m.category, m.sender_name, m.list_names, m.is_test, m.recipient_count,
        count(r.id) FILTER (WHERE r.status = 'sent') AS sent,
        count(r.id) FILTER (WHERE r.status = 'failed') AS failed,
        count(r.id) FILTER (WHERE r.status = 'pending') AS pending,
        (SELECT count(*) FROM mail_attachment a WHERE a.message_id = m.id) AS attachments, m.created_at
 FROM mail_message m LEFT JOIN mail_recipient r ON r.message_id = m.id";

/// Skickar ett utskick (eller ett testutskick till dig själv). Leveransen sker i jobbkön.
#[utoipa::path(post, path = "/v1/bodies/{id}/mail/messages", tag = "mailing_lists",
    params(("id" = String, Path, description = "Kårens eller avdelningens id eller nyckel")),
    request_body = SendMessage,
    responses((status = 201, body = MessageSummary), (status = 400, body = crate::error::Problem), (status = 403, body = crate::error::Problem),
        (status = 409, description = "För många utskick i dag", body = crate::error::Problem)))]
#[expect(clippy::too_many_lines, reason = "kontroller och sparande i en transaktion, linjär kod")]
pub async fn send_message(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(key): Path<String>,
    Json(req): Json<SendMessage>,
) -> ApiResult<(StatusCode, Json<MessageSummary>)> {
    let (id, _) = load_unit(&state, &user, &key, SEND).await?;
    let d = &req.draft;
    let subject = d.subject.trim();
    if subject.is_empty() || subject.chars().count() > 200 || d.body.trim().is_empty() || d.body.len() > 50_000 {
        return Err(ApiError::BadRequest("ämne (1–200 tecken) och text krävs".into()));
    }
    if !warnings(d).is_empty() {
        return Err(ApiError::BadRequest("texten verkar innehålla ett personnummer".into()));
    }
    let mut files = Vec::new();
    let mut total = 0;
    for a in &req.attachments {
        let data = STANDARD.decode(a.data.trim()).map_err(|_| ApiError::BadRequest("bilagan är inte base64".into()))?;
        total += data.len();
        if total > MAX_ATTACHMENTS {
            return Err(ApiError::BadRequest("bilagorna får vara högst 700 kB tillsammans i prototypen".into()));
        }
        let content_type = sniff(&data)
            .ok_or_else(|| ApiError::BadRequest(format!("{}: bara PDF, bilder och kalenderfiler", a.filename)))?;
        let filename: String =
            a.filename.chars().filter(|c| !c.is_control() && !"/\\\"".contains(*c)).take(120).collect();
        files.push((if filename.is_empty() { "bilaga".to_owned() } else { filename }, content_type, data));
    }
    let today: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM mail_message WHERE body_id = $1 AND NOT is_test AND created_at > now() - interval '1 day'",
    )
    .bind(id)
    .fetch_one(&state.db)
    .await?;
    if !req.test && today >= MAX_PER_DAY {
        return Err(ApiError::Conflict(format!("högst {MAX_PER_DAY} utskick per dygn och enhet")));
    }
    let p = prepare(&state, &user, id, d).await?;
    let recipients: Vec<Recipient> = if req.test {
        let email = p.sender_email.clone().ok_or_else(|| ApiError::BadRequest("du har ingen e-postadress".into()))?;
        let sample = p.recipients.first().cloned();
        vec![Recipient {
            person_id: None,
            guardian_person_id: None,
            child_id: None,
            name: p.sender_name.clone(),
            email: Some(email),
            reasons: vec!["Testutskick till dig själv".into()],
            first_name: sample.as_ref().map_or_else(|| "Förnamn".into(), |s| s.first_name.clone()),
            child_name: sample.as_ref().map(|s| s.child_name.clone()).unwrap_or_default(),
            troop: sample.map(|s| s.troop).unwrap_or_default(),
        }]
    } else {
        p.recipients.clone()
    };
    if recipients.is_empty() {
        return Err(ApiError::BadRequest("listorna har inga mottagare med e-post".into()));
    }

    let mut tx = state.db.begin().await?;
    let message_id: Uuid = sqlx::query_scalar(
        "INSERT INTO mail_message (body_id, sender_account_id, sender_name, sender_email, from_name, from_address, list_keys,
                                   list_names, category, subject, body_text, is_test, recipient_count)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13) RETURNING id",
    )
    .bind(id)
    .bind(user.0.account_id)
    .bind(&p.sender_name)
    .bind(&p.sender_email)
    .bind(&p.from_name)
    .bind(&p.from_address)
    .bind(p.chosen.iter().map(|l| l.key.clone()).collect::<Vec<_>>())
    .bind(p.chosen.iter().map(|l| l.name.clone()).collect::<Vec<_>>())
    .bind(&d.category)
    .bind(subject)
    .bind(&d.body)
    .bind(req.test)
    .bind(i32::try_from(recipients.len()).unwrap_or(i32::MAX))
    .fetch_one(&mut *tx)
    .await?;
    for (filename, content_type, data) in &files {
        sqlx::query(
            "INSERT INTO mail_attachment (message_id, filename, content_type, size, data) VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(message_id)
        .bind(filename)
        .bind(content_type)
        .bind(i32::try_from(data.len()).unwrap_or(i32::MAX))
        .bind(data)
        .execute(&mut *tx)
        .await?;
    }
    for r in &recipients {
        sqlx::query(
            "INSERT INTO mail_recipient (message_id, person_id, guardian_person_id, child_id, name, email, reasons,
                                         first_name, child_name, troop)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) ON CONFLICT (message_id, email) DO NOTHING",
        )
        .bind(message_id)
        .bind(r.person_id)
        .bind(r.guardian_person_id)
        .bind(r.child_id)
        .bind(&r.name)
        .bind(r.email.as_deref().unwrap_or_default())
        .bind(&r.reasons)
        .bind(&r.first_name)
        .bind(&r.child_name)
        .bind(&r.troop)
        .execute(&mut *tx)
        .await?;
    }
    jobs::enqueue(&mut tx, ID, super::JOB_SEND, json!({ "message_id": message_id })).await?;
    tx.commit().await?;
    audit(
        &state.db,
        user.0.account_id,
        if req.test { "mail.test" } else { "mail.send" },
        "body",
        id,
        json!({ "message": message_id, "lists": d.lists, "recipients": recipients.len(), "attachments": files.len() }),
    )
    .await;
    let summary = sqlx::query_as::<_, MessageSummary>(sqlx::AssertSqlSafe(format!(
        "{SUMMARY_SELECT} WHERE m.id = $1 GROUP BY m.id"
    )))
    .bind(message_id)
    .fetch_one(&state.db)
    .await?;
    Ok((StatusCode::CREATED, Json(summary)))
}

/// Enhetens utskick (avsändarnas arkiv). Kräver `mailing_lists_send`.
#[utoipa::path(get, path = "/v1/bodies/{id}/mail/messages", tag = "mailing_lists",
    params(("id" = String, Path, description = "Kårens eller avdelningens id eller nyckel")),
    responses((status = 200, body = [MessageSummary]), (status = 403, body = crate::error::Problem)))]
pub async fn list_messages(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(key): Path<String>,
) -> ApiResult<Json<Vec<MessageSummary>>> {
    let (_, path) = load_unit(&state, &user, &key, SEND).await?;
    Ok(Json(
        sqlx::query_as::<_, MessageSummary>(sqlx::AssertSqlSafe(format!(
            "{SUMMARY_SELECT} JOIN body b ON b.id = m.body_id WHERE b.path <@ $1::ltree
             AND (NOT m.is_test OR m.sender_account_id = $2) GROUP BY m.id ORDER BY m.created_at DESC LIMIT 50"
        )))
        .bind(&path)
        .bind(user.0.account_id)
        .fetch_all(&state.db)
        .await?,
    ))
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct AttachmentInfo {
    pub id: Uuid,
    pub filename: String,
    pub content_type: String,
    pub size: i32,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct RecipientStatus {
    pub name: String,
    pub email: String,
    pub reasons: Vec<String>,
    /// `pending`, `sent` eller `failed`.
    pub status: String,
    pub last_error: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MessageDetail {
    pub summary: MessageSummary,
    pub from: String,
    /// Meddelandet som HTML i kårens mall (för den som läser i arkivet: med de egna fälten ifyllda).
    pub html: String,
    pub attachments: Vec<AttachmentInfo>,
    /// Mottagarna och leveransen. Bara för den som får skicka från enheten.
    pub recipients: Option<Vec<RecipientStatus>>,
}

#[derive(Debug, sqlx::FromRow)]
struct MessageRow {
    body_id: Uuid,
    path: String,
    unit_name: String,
    from_name: String,
    from_address: String,
    list_names: Vec<String>,
    body_text: String,
    is_test: bool,
    sender_account_id: Option<Uuid>,
}

/// Läsrätt: avsändarsidan (behörighet att skicka i enheten) eller mottagare (själv, som vårdnadshavare eller som barnet).
async fn message_access(
    state: &AppState,
    user: &CurrentUser,
    id: Uuid,
) -> ApiResult<(MessageRow, bool, Option<render::Fields>)> {
    let row = sqlx::query_as::<_, MessageRow>(
        "SELECT m.body_id, b.path::text AS path, b.name AS unit_name, m.from_name, m.from_address, m.list_names, m.body_text,
                m.is_test, m.sender_account_id
         FROM mail_message m JOIN body b ON b.id = m.body_id WHERE m.id = $1",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await?
    .ok_or(ApiError::NotFound)?;
    let sender_side = user.0.can(SEND, &row.path) && (!row.is_test || row.sender_account_id == Some(user.0.account_id));
    let mine: Option<(String, String, String)> = sqlx::query_as(
        "SELECT first_name, child_name, troop FROM mail_recipient
         WHERE message_id = $1 AND $2 IN (person_id, guardian_person_id, child_id) LIMIT 1",
    )
    .bind(id)
    .bind(user.0.person_id)
    .fetch_optional(&state.db)
    .await?;
    if !sender_side && (mine.is_none() || row.is_test) {
        return Err(ApiError::NotFound);
    }
    let fields = mine.map(|(first_name, child_name, troop)| render::Fields { first_name, child_name, troop });
    Ok((row, sender_side, fields))
}

/// Ett utskick: meddelandet, bilagorna och (för avsändarsidan) leveransen per mottagare.
#[utoipa::path(get, path = "/v1/mail/messages/{id}", tag = "mailing_lists",
    params(("id" = Uuid, Path, description = "Utskickets id")),
    responses((status = 200, body = MessageDetail), (status = 404, body = crate::error::Problem)))]
pub async fn get_message(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<MessageDetail>> {
    let (row, sender_side, fields) = message_access(&state, &user, id).await?;
    let summary = sqlx::query_as::<_, MessageSummary>(sqlx::AssertSqlSafe(format!(
        "{SUMMARY_SELECT} WHERE m.id = $1 GROUP BY m.id"
    )))
    .bind(id)
    .fetch_one(&state.db)
    .await?;
    let attachments = sqlx::query_as::<_, AttachmentInfo>(
        "SELECT id, filename, content_type, size FROM mail_attachment WHERE message_id = $1 ORDER BY filename",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await?;
    let recipients = if sender_side {
        Some(
            sqlx::query_as::<_, RecipientStatus>(
                "SELECT name, email, reasons, status, last_error FROM mail_recipient WHERE message_id = $1 ORDER BY name",
            )
            .bind(id)
            .fetch_all(&state.db)
            .await?,
        )
    } else {
        None
    };
    let body = fields.as_ref().map_or_else(|| row.body_text.clone(), |f| render::fill(&row.body_text, f));
    let _ = row.body_id;
    Ok(Json(MessageDetail {
        from: format!("{} <{}>", row.from_name, row.from_address),
        html: render::wrap_html(
            &row.unit_name,
            row.list_names.first().map_or("", String::as_str),
            &render::to_html(&body),
        ),
        summary,
        attachments,
        recipients,
    }))
}

/// En bilaga i ett utskick. Samma läsrätt som utskicket.
#[utoipa::path(get, path = "/v1/mail/messages/{id}/attachments/{attachment}", tag = "mailing_lists",
    params(("id" = Uuid, Path, description = "Utskickets id"), ("attachment" = Uuid, Path, description = "Bilagans id")),
    responses((status = 200, description = "Filen"), (status = 404, body = crate::error::Problem)))]
pub async fn get_attachment(
    State(state): State<AppState>,
    user: CurrentUser,
    Path((id, attachment)): Path<(Uuid, Uuid)>,
) -> ApiResult<Response> {
    message_access(&state, &user, id).await?;
    let (filename, content_type, data): (String, String, Vec<u8>) =
        sqlx::query_as("SELECT filename, content_type, data FROM mail_attachment WHERE id = $1 AND message_id = $2")
            .bind(attachment)
            .bind(id)
            .fetch_optional(&state.db)
            .await?
            .ok_or(ApiError::NotFound)?;
    let ascii: String =
        filename.chars().map(|c| if c.is_ascii_alphanumeric() || ".-_".contains(c) { c } else { '_' }).collect();
    let disposition = HeaderValue::from_str(&format!("attachment; filename=\"{ascii}\""))
        .unwrap_or_else(|_| HeaderValue::from_static("attachment"));
    Ok((
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_str(&content_type).unwrap_or(HeaderValue::from_static("application/octet-stream")),
            ),
            (header::CONTENT_DISPOSITION, disposition),
        ],
        data,
    )
        .into_response())
}

// ---------------------------------------------------------------------------------------------
// Arkivet på Min profil (fliken Utskick)

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct ArchiveItem {
    pub id: Uuid,
    pub subject: String,
    pub sender_name: String,
    pub list_names: Vec<String>,
    pub category: String,
    pub reasons: Vec<String>,
    pub attachments: i64,
    pub created_at: DateTime<Utc>,
}

/// Utskick till personen, till personens vårdnadshavare, eller till personen som vårdnadshavare.
#[utoipa::path(get, path = "/v1/people/{id}/mail", tag = "mailing_lists",
    params(("id" = Uuid, Path, description = "Personens id")),
    responses((status = 200, body = [ArchiveItem]), (status = 403, body = crate::error::Problem), (status = 404, body = crate::error::Problem)))]
pub async fn person_archive(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<ArchiveItem>>> {
    let is_self = user.0.person_id == id;
    if !is_self {
        let path = person_path(&state.db, id).await?.ok_or(ApiError::NotFound)?;
        if !user.0.can(Permission::MEMBERS_READ, &path) {
            return Err(ApiError::NotFound);
        }
        if !user.0.can(SEND, &path) {
            return Err(ApiError::Forbidden);
        }
    }
    Ok(Json(
        sqlx::query_as::<_, ArchiveItem>(
            "SELECT DISTINCT ON (m.created_at, m.id) m.id, m.subject, m.sender_name, m.list_names, m.category, r.reasons,
                    (SELECT count(*) FROM mail_attachment a WHERE a.message_id = m.id) AS attachments, m.created_at
             FROM mail_recipient r JOIN mail_message m ON m.id = r.message_id
             WHERE $1 IN (r.person_id, r.guardian_person_id, r.child_id) AND NOT m.is_test
             ORDER BY m.created_at DESC, m.id LIMIT 100",
        )
        .bind(id)
        .fetch_all(&state.db)
        .await?,
    ))
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/v1/bodies/{id}/mail/lists", get(get_lists).post(create_list))
        .route("/v1/mail/lists/{id}", delete(delete_list))
        .route("/v1/bodies/{id}/mail/preview", post(preview))
        .route("/v1/bodies/{id}/mail/messages", get(list_messages).post(send_message))
        .route("/v1/mail/messages/{id}", get(get_message))
        .route("/v1/mail/messages/{id}/attachments/{attachment}", get(get_attachment))
        .route("/v1/people/{id}/mail", get(person_archive))
}

// ---------------------------------------------------------------------------------------------
// Leverans (jobbkön)

#[derive(Debug, sqlx::FromRow)]
struct Pending {
    id: i64,
    name: String,
    email: String,
    first_name: String,
    child_name: String,
    troop: String,
}

/// Levererar ett utskick till mottagarna som inte har fått det. Ett fel ger nytt försök via jobbkön.
pub async fn deliver(state: &AppState, job: &Job) -> anyhow::Result<()> {
    let message_id: Uuid = job.payload["message_id"]
        .as_str()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| anyhow::anyhow!("message_id saknas"))?;
    let Some(row) = sqlx::query_as::<_, (String, String, Option<String>, String, String, String, Vec<String>)>(
        "SELECT m.from_name, m.from_address, m.sender_email, m.subject, m.body_text, b.name, m.list_names
         FROM mail_message m JOIN body b ON b.id = m.body_id WHERE m.id = $1",
    )
    .bind(message_id)
    .fetch_optional(&state.db)
    .await?
    else {
        return Ok(());
    };
    let (from_name, from_address, reply_to, subject, body_text, unit_name, list_names) = row;
    let attachments: Vec<mail::Attachment> = sqlx::query_as::<_, (String, String, Vec<u8>)>(
        "SELECT filename, content_type, data FROM mail_attachment WHERE message_id = $1",
    )
    .bind(message_id)
    .fetch_all(&state.db)
    .await?
    .into_iter()
    .map(|(filename, content_type, data)| mail::Attachment { filename, content_type, data })
    .collect();
    let pending: Vec<Pending> = sqlx::query_as(
        "SELECT id, name, email, first_name, child_name, troop FROM mail_recipient WHERE message_id = $1 AND status <> 'sent'",
    )
    .bind(message_id)
    .fetch_all(&state.db)
    .await?;
    if pending.is_empty() {
        return Ok(());
    }
    let fail_all = |error: String| async move {
        sqlx::query(
            "UPDATE mail_recipient SET status = CASE WHEN $3 THEN 'failed' ELSE 'pending' END, last_error = $2
             WHERE message_id = $1 AND status <> 'sent'",
        )
        .bind(message_id)
        .bind(&error)
        .bind(job.is_last_attempt())
        .execute(&state.db)
        .await?;
        anyhow::bail!(error)
    };
    let Some(addr) = state.config.smtp.clone() else {
        return fail_all("ingen e-posttjänst är konfigurerad (SN_SMTP)".into()).await;
    };
    let mut smtp = match mail::Smtp::connect(&addr).await {
        Ok(s) => s,
        Err(e) => return fail_all(format!("kunde inte nå e-posttjänsten: {e}")).await,
    };
    let list_id = from_address.replace('@', ".");
    let list_name = list_names.first().cloned().unwrap_or_default();
    let mut failures = 0;
    for r in pending {
        let f = render::Fields { first_name: r.first_name, child_name: r.child_name, troop: r.troop };
        let body = render::fill(&body_text, &f);
        let m = mail::Message {
            from_name: from_name.clone(),
            from_address: from_address.clone(),
            reply_to: reply_to.clone(),
            to_name: r.name,
            to_address: r.email.clone(),
            subject: render::fill(&subject, &f),
            list_id: list_id.clone(),
            message_id: format!("<{message_id}.{}@scoutnet2>", r.id),
            text: render::to_text(&body),
            html: render::wrap_html(&unit_name, &list_name, &render::to_html(&body)),
            attachments: attachments.clone(),
        };
        let raw = mail::build(&m, Utc::now());
        let result = smtp.send(BOUNCE_ADDRESS, &r.email, &raw).await;
        let (status, error) = match &result {
            Ok(()) => ("sent", None),
            Err(e) if job.is_last_attempt() => ("failed", Some(e.to_string())),
            Err(e) => ("pending", Some(e.to_string())),
        };
        failures += usize::from(result.is_err());
        sqlx::query(
            "UPDATE mail_recipient SET status = $2, last_error = $3, sent_at = CASE WHEN $2 = 'sent' THEN now() END WHERE id = $1",
        )
        .bind(r.id)
        .bind(status)
        .bind(error)
        .execute(&state.db)
        .await?;
    }
    smtp.quit().await;
    if failures > 0 {
        anyhow::bail!("{failures} mottagare kunde inte nås");
    }
    Ok(())
}
