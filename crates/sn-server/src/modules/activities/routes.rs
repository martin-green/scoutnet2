//! API för Aktiviteter: listan med Mina, För dig och Alla, anmälan och avanmälan med väntelista,
//! och arrangörens deltagarlista med incheckning (docs/moduler/aktiviteter.md).

use std::collections::HashMap;

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use super::{
    EVENT_CANCELLED, EVENT_PROMOTED, EVENT_REGISTERED, MANAGE,
    rules::{self, CancelRule, Target, Who},
};
use crate::{
    AppState,
    auth::CurrentUser,
    authz::Permission,
    error::{ApiError, ApiResult},
    events::{self, NewEvent},
    modules::{self, person_path},
    routes::{audit, bodies::load_visible_body},
};

// ---------------------------------------------------------------------------------------------
// Den inloggade och barnen

#[derive(Debug, Clone, sqlx::FromRow)]
struct Participant {
    id: Uuid,
    name: String,
    birth_date: NaiveDate,
    troop_type: Option<String>,
    path: Option<String>,
}

/// Den inloggade och barnen där den inloggade är vårdnadshavare.
async fn participants(db: &sqlx::PgPool, user: &CurrentUser) -> sqlx::Result<Vec<Participant>> {
    sqlx::query_as(
        "SELECT p.id, p.first_name || ' ' || p.last_name AS name, p.birth_date, mc.troop_type, mc.effective_path::text AS path
         FROM person p LEFT JOIN member_current mc ON mc.id = p.id
         WHERE p.id = $1 OR p.id IN (SELECT child_id FROM guardian WHERE account_person_id = $1)
         ORDER BY p.id <> $1, p.birth_date",
    )
    .bind(user.0.person_id)
    .fetch_all(db)
    .await
}

fn roles_of(user: &CurrentUser) -> Vec<String> {
    user.0.grants.iter().map(|g| g.role_key.clone()).collect()
}

// ---------------------------------------------------------------------------------------------
// Listan

#[derive(Debug, Clone, sqlx::FromRow)]
struct Row {
    id: Uuid,
    name: String,
    description: String,
    kind: String,
    starts_at: DateTime<Utc>,
    ends_at: DateTime<Utc>,
    location: String,
    closes_at: DateTime<Utc>,
    capacity: Option<i32>,
    fee_ore: i32,
    target_troop_types: Vec<String>,
    target_roles: Vec<String>,
    min_age: Option<i32>,
    max_age: Option<i32>,
    cancellation: serde_json::Value,
    organizer_id: Uuid,
    organizer_name: String,
    organizer_kind: String,
    organizer_number: i32,
    organizer_path: String,
    parent_name: Option<String>,
    registered: i64,
    waitlist: i64,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct Organizer {
    pub id: Uuid,
    pub name: String,
    pub kind: String,
    pub number: i32,
    /// Arrangören med sammanhang, t.ex. "Spårhundarna, Björkdalens scoutkår".
    pub context: String,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct MyRegistration {
    pub person_id: Uuid,
    pub name: String,
    /// `registered`, `waitlist` eller `cancelled`.
    pub status: String,
    /// Plats i väntelistan (1 = först).
    pub waitlist_position: Option<i64>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ActivityRow {
    pub id: Uuid,
    pub name: String,
    /// `hike`, `camp`, `course` eller `event`.
    pub kind: String,
    pub organizer: Organizer,
    pub starts_at: DateTime<Utc>,
    pub ends_at: DateTime<Utc>,
    pub location: String,
    pub fee_ore: i32,
    pub closes_at: DateTime<Utc>,
    pub capacity: Option<i32>,
    pub registered: i64,
    pub waitlist: i64,
    pub places_left: Option<i64>,
    pub is_open: bool,
    pub is_past: bool,
    /// Dagar tills anmälan stänger, om den är öppen.
    pub closes_in_days: Option<i64>,
    /// Riktar sig till mig eller något av mina barn.
    pub for_you: bool,
    pub mine: Vec<MyRegistration>,
}

const SELECT: &str = "SELECT a.id, a.name, a.description, a.kind, a.starts_at, a.ends_at, a.location, a.closes_at, a.capacity, a.fee_ore,
        a.target_troop_types, a.target_roles, a.min_age, a.max_age, a.cancellation,
        b.id AS organizer_id, b.name AS organizer_name, b.kind AS organizer_kind, b.number AS organizer_number,
        b.path::text AS organizer_path, (SELECT x.name FROM body x WHERE x.id = b.parent_id) AS parent_name,
        (SELECT count(*) FROM registration r WHERE r.activity_id = a.id AND r.status = 'registered') AS registered,
        (SELECT count(*) FROM registration r WHERE r.activity_id = a.id AND r.status = 'waitlist') AS waitlist
 FROM activity a JOIN body b ON b.id = a.organizer_id";

fn target(r: &Row) -> Target {
    Target {
        troop_types: r.target_troop_types.clone(),
        roles: r.target_roles.clone(),
        min_age: r.min_age,
        max_age: r.max_age,
    }
}

fn who(p: &Participant, at: NaiveDate, roles: &[String], is_self: bool) -> Who {
    let mut age = at.year() - p.birth_date.year();
    if at.ordinal() < p.birth_date.ordinal() {
        age -= 1;
    }
    Who { troop_type: p.troop_type.clone(), age, roles: if is_self { roles.to_vec() } else { Vec::new() } }
}

async fn rows_visible(
    state: &AppState,
    user: &CurrentUser,
    ps: &[Participant],
    only: Option<Uuid>,
) -> ApiResult<Vec<Row>> {
    // Arrangörer i min och barnens kedja (uppåt), och allt under de enheter där jag har en roll.
    let up: Vec<String> =
        ps.iter().filter_map(|p| p.path.clone()).chain(user.0.grants.iter().map(|g| g.body_path.clone())).collect();
    let down = user.0.roots_for(Permission::BODY_READ);
    let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{SELECT} WHERE ($3::uuid IS NULL OR a.id = $3)
           AND (b.path @> ANY($1::text[]::ltree[]) OR b.path <@ ANY($2::text[]::ltree[]))
         ORDER BY a.starts_at"
    )))
    .bind(&up)
    .bind(&down)
    .bind(only)
    .fetch_all(&state.db)
    .await?;
    // Arrangemang där modulen är av för arrangören visas inte.
    let mut active: HashMap<String, bool> = HashMap::new();
    let mut out = Vec::new();
    for r in rows {
        let on = if let Some(v) = active.get(&r.organizer_path) {
            *v
        } else {
            let v = modules::is_active(state, super::ID, &r.organizer_path).await?;
            active.insert(r.organizer_path.clone(), v);
            v
        };
        if on {
            out.push(r);
        }
    }
    Ok(out)
}

async fn my_registrations(
    db: &sqlx::PgPool,
    ps: &[Participant],
) -> sqlx::Result<Vec<(Uuid, Uuid, String, Option<i64>)>> {
    let ids: Vec<Uuid> = ps.iter().map(|p| p.id).collect();
    sqlx::query_as(
        "SELECT r.activity_id, r.person_id, r.status,
                CASE WHEN r.status = 'waitlist' THEN (SELECT count(*) FROM registration w WHERE w.activity_id = r.activity_id
                     AND w.status = 'waitlist' AND w.created_at <= r.created_at) END AS position
         FROM registration r WHERE r.person_id = ANY($1)",
    )
    .bind(&ids)
    .fetch_all(db)
    .await
}

fn to_row(
    r: &Row,
    ps: &[Participant],
    mine: &[(Uuid, Uuid, String, Option<i64>)],
    roles: &[String],
    me: Uuid,
) -> ActivityRow {
    let now = Utc::now();
    let is_open = r.closes_at > now && r.starts_at > now;
    let start = r.starts_at.date_naive();
    let t = target(r);
    ActivityRow {
        id: r.id,
        name: r.name.clone(),
        kind: r.kind.clone(),
        organizer: Organizer {
            id: r.organizer_id,
            name: r.organizer_name.clone(),
            kind: r.organizer_kind.clone(),
            number: r.organizer_number,
            context: match (&r.parent_name, r.organizer_kind.as_str()) {
                (Some(p), "troop" | "patrol") => format!("{}, {p}", r.organizer_name),
                _ => r.organizer_name.clone(),
            },
        },
        starts_at: r.starts_at,
        ends_at: r.ends_at,
        location: r.location.clone(),
        fee_ore: r.fee_ore,
        closes_at: r.closes_at,
        capacity: r.capacity,
        registered: r.registered,
        waitlist: r.waitlist,
        places_left: r.capacity.map(|c| (i64::from(c) - r.registered).max(0)),
        is_open,
        is_past: r.ends_at < now,
        closes_in_days: is_open.then(|| (r.closes_at - now).num_days()),
        for_you: is_open && ps.iter().any(|p| rules::matches(&t, &who(p, start, roles, p.id == me))),
        mine: mine
            .iter()
            .filter(|m| m.0 == r.id)
            .map(|m| MyRegistration {
                person_id: m.1,
                name: ps.iter().find(|p| p.id == m.1).map(|p| p.name.clone()).unwrap_or_default(),
                status: m.2.clone(),
                waitlist_position: m.3,
            })
            .collect(),
    }
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ListQuery {
    /// `mine` (Mina, även tidigare), `for_you` (För dig) eller `all` (Alla kommande).
    pub tab: Option<String>,
    /// Fritext i namn, plats och arrangör.
    pub q: Option<String>,
}

/// Arrangemangen för den inloggade och barnen, med status på varje rad.
#[utoipa::path(get, path = "/v1/activities", tag = "activities",
    params(ListQuery),
    responses((status = 200, body = [ActivityRow]), (status = 401, body = crate::error::Problem)))]
pub async fn list(
    State(state): State<AppState>,
    user: CurrentUser,
    Query(q): Query<ListQuery>,
) -> ApiResult<Json<Vec<ActivityRow>>> {
    let ps = participants(&state.db, &user).await?;
    let rows = rows_visible(&state, &user, &ps, None).await?;
    let mine = my_registrations(&state.db, &ps).await?;
    let roles = roles_of(&user);
    let text = q.q.as_deref().map(str::to_lowercase).filter(|t| !t.trim().is_empty());
    let mut out: Vec<ActivityRow> = rows
        .iter()
        .map(|r| to_row(r, &ps, &mine, &roles, user.0.person_id))
        .filter(|r| match q.tab.as_deref().unwrap_or("for_you") {
            "mine" => r.mine.iter().any(|m| m.status != "cancelled"),
            "all" => !r.is_past,
            _ => r.for_you,
        })
        .filter(|r| {
            text.as_ref().is_none_or(|t| {
                [&r.name, &r.location, &r.organizer.context].iter().any(|s| s.to_lowercase().contains(t.as_str()))
            })
        })
        .collect();
    if q.tab.as_deref() == Some("mine") {
        // Kommande först, i datumordning, sedan tidigare med det senaste först.
        out.sort_by_key(|r| (r.is_past, if r.is_past { -r.starts_at.timestamp() } else { r.starts_at.timestamp() }));
    }
    Ok(Json(out))
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Session {
    pub id: Uuid,
    pub name: String,
    pub starts_at: DateTime<Utc>,
    pub ends_at: DateTime<Utc>,
    pub capacity: Option<i32>,
    pub leader: String,
    pub taken: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RegistrationOption {
    pub person_id: Uuid,
    pub name: String,
    /// Arrangemanget riktar sig till personen.
    pub in_target: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ActivityDetail {
    #[serde(flatten)]
    pub row: ActivityRow,
    pub description: String,
    pub sessions: Vec<Session>,
    /// Avbokningsreglerna som text.
    pub cancellation: Vec<String>,
    /// Vem den inloggade kan anmäla: sig själv och barnen.
    pub can_register: Vec<RegistrationOption>,
    pub can_manage: bool,
}

async fn detail(state: &AppState, user: &CurrentUser, id: Uuid) -> ApiResult<ActivityDetail> {
    let ps = participants(&state.db, user).await?;
    let r = rows_visible(state, user, &ps, Some(id)).await?.into_iter().next().ok_or(ApiError::NotFound)?;
    let mine = my_registrations(&state.db, &ps).await?;
    let roles = roles_of(user);
    let cancel_rules: Vec<CancelRule> = serde_json::from_value(r.cancellation.clone()).unwrap_or_default();
    let sessions = sqlx::query_as(
        "SELECT s.id, s.name, s.starts_at, s.ends_at, s.capacity, s.leader,
                (SELECT count(*) FROM registration x WHERE x.activity_id = s.activity_id AND x.status = 'registered'
                    AND s.id = ANY(x.session_ids)) AS taken
         FROM activity_session s WHERE s.activity_id = $1 ORDER BY s.starts_at, s.name",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await?;
    let t = target(&r);
    let start = r.starts_at.date_naive();
    Ok(ActivityDetail {
        description: r.description.clone(),
        sessions,
        cancellation: rules::describe(&cancel_rules),
        can_register: ps
            .iter()
            .map(|p| RegistrationOption {
                person_id: p.id,
                name: p.name.clone(),
                in_target: rules::matches(&t, &who(p, start, &roles, p.id == user.0.person_id)),
            })
            .collect(),
        can_manage: user.0.can(MANAGE, &r.organizer_path),
        row: to_row(&r, &ps, &mine, &roles, user.0.person_id),
    })
}

/// Ett arrangemang med pass, avbokningsregler och vem den inloggade kan anmäla.
#[utoipa::path(get, path = "/v1/activities/{id}", tag = "activities",
    params(("id" = Uuid, Path, description = "Arrangemangets id")),
    responses((status = 200, body = ActivityDetail), (status = 404, body = crate::error::Problem)))]
pub async fn get_activity(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<ActivityDetail>> {
    Ok(Json(detail(&state, &user, id).await?))
}

// ---------------------------------------------------------------------------------------------
// Anmälan och avanmälan

#[derive(Debug, Deserialize, ToSchema)]
pub struct Register {
    pub person_id: Uuid,
    #[serde(default)]
    pub food: String,
    #[serde(default)]
    pub session_ids: Vec<Uuid>,
}

async fn publish(
    tx: &mut sqlx::PgConnection,
    kind: &str,
    person: Uuid,
    organizer: Uuid,
    activity: Uuid,
    actor: Uuid,
) -> sqlx::Result<i64> {
    events::publish(
        tx,
        NewEvent {
            kind,
            subject_type: "person",
            subject_id: person,
            body_id: organizer,
            data: serde_json::json!({ "activity_id": activity }),
            actor: Some(actor),
        },
    )
    .await
}

/// Anmäler den inloggade eller ett barn. När arrangemanget är fullt hamnar anmälan på väntelistan.
#[utoipa::path(post, path = "/v1/activities/{id}/registrations", tag = "activities",
    params(("id" = Uuid, Path, description = "Arrangemangets id")),
    request_body = Register,
    responses((status = 200, body = ActivityDetail), (status = 400, body = crate::error::Problem), (status = 403, body = crate::error::Problem),
        (status = 409, body = crate::error::Problem)))]
pub async fn register(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
    Json(req): Json<Register>,
) -> ApiResult<Json<ActivityDetail>> {
    let d = detail(&state, &user, id).await?;
    if !d.can_register.iter().any(|o| o.person_id == req.person_id) {
        return Err(ApiError::Forbidden);
    }
    if !d.row.is_open {
        return Err(ApiError::Conflict("anmälan är stängd".into()));
    }
    if d.row.mine.iter().any(|m| m.person_id == req.person_id && m.status != "cancelled") {
        return Err(ApiError::Conflict("redan anmäld".into()));
    }
    if let Some(bad) = req.session_ids.iter().find(|s| !d.sessions.iter().any(|x| x.id == **s)) {
        return Err(ApiError::BadRequest(format!("okänt pass {bad}")));
    }
    if let Some(full) = d
        .sessions
        .iter()
        .find(|s| req.session_ids.contains(&s.id) && s.capacity.is_some_and(|c| s.taken >= i64::from(c)))
    {
        return Err(ApiError::Conflict(format!("passet {} är fullt", full.name)));
    }
    let mut tx = state.db.begin().await?;
    // Lås arrangemanget, så att två anmälningar inte tar samma sista plats.
    let capacity: Option<i32> = sqlx::query_scalar("SELECT capacity FROM activity WHERE id = $1 FOR UPDATE")
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    let taken: i64 =
        sqlx::query_scalar("SELECT count(*) FROM registration WHERE activity_id = $1 AND status = 'registered'")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
    let status = if capacity.is_some_and(|c| taken >= i64::from(c)) { "waitlist" } else { "registered" };
    sqlx::query(
        "INSERT INTO registration (activity_id, person_id, registered_by, status, food, session_ids) VALUES ($1, $2, $3, $4, $5, $6)
         ON CONFLICT (activity_id, person_id) DO UPDATE SET status = EXCLUDED.status, food = EXCLUDED.food,
             session_ids = EXCLUDED.session_ids, registered_by = EXCLUDED.registered_by, created_at = now(),
             cancelled_at = NULL, cancel_fee_ore = NULL",
    )
    .bind(id)
    .bind(req.person_id)
    .bind(user.0.account_id)
    .bind(status)
    .bind(req.food.trim().chars().take(300).collect::<String>())
    .bind(&req.session_ids)
    .execute(&mut *tx)
    .await?;
    publish(&mut tx, EVENT_REGISTERED, req.person_id, d.row.organizer.id, id, user.0.account_id).await?;
    tx.commit().await?;
    audit(
        &state.db,
        user.0.account_id,
        "activities.register",
        "person",
        req.person_id,
        serde_json::json!({ "activity": id, "status": status }),
    )
    .await;
    Ok(Json(detail(&state, &user, id).await?))
}

/// Avanmäler (självservice). Avgiften räknas efter avbokningsregeln, och den som står först på
/// väntelistan får platsen.
#[utoipa::path(delete, path = "/v1/activities/{id}/registrations/{person}", tag = "activities",
    params(("id" = Uuid, Path, description = "Arrangemangets id"), ("person" = Uuid, Path, description = "Personens id")),
    responses((status = 200, body = ActivityDetail), (status = 403, body = crate::error::Problem), (status = 404, body = crate::error::Problem)))]
pub async fn cancel(
    State(state): State<AppState>,
    user: CurrentUser,
    Path((id, person)): Path<(Uuid, Uuid)>,
) -> ApiResult<Json<ActivityDetail>> {
    let d = detail(&state, &user, id).await?;
    if !d.can_register.iter().any(|o| o.person_id == person) {
        return Err(ApiError::Forbidden);
    }
    if d.row.is_past {
        return Err(ApiError::Conflict("arrangemanget har redan varit".into()));
    }
    let rules: Vec<CancelRule> =
        sqlx::query_scalar::<_, serde_json::Value>("SELECT cancellation FROM activity WHERE id = $1")
            .bind(id)
            .fetch_one(&state.db)
            .await
            .map(|v| serde_json::from_value(v).unwrap_or_default())?;
    let mut tx = state.db.begin().await?;
    sqlx::query("SELECT 1 FROM activity WHERE id = $1 FOR UPDATE").bind(id).execute(&mut *tx).await?;
    let was: Option<String> = sqlx::query_scalar(
        "SELECT status FROM registration WHERE activity_id = $1 AND person_id = $2 AND status <> 'cancelled'",
    )
    .bind(id)
    .bind(person)
    .fetch_optional(&mut *tx)
    .await?;
    let was = was.ok_or(ApiError::NotFound)?;
    let fee = if was == "registered" { rules::cancel_fee(&rules, d.row.fee_ore, Utc::now().date_naive()) } else { 0 };
    sqlx::query(
        "UPDATE registration SET status = 'cancelled', cancelled_at = now(), cancel_fee_ore = $3 WHERE activity_id = $1 AND person_id = $2",
    )
    .bind(id)
    .bind(person)
    .bind(fee)
    .execute(&mut *tx)
    .await?;
    publish(&mut tx, EVENT_CANCELLED, person, d.row.organizer.id, id, user.0.account_id).await?;
    if was == "registered" {
        let next: Option<Uuid> = sqlx::query_scalar(
            "UPDATE registration SET status = 'registered' WHERE id = (
                 SELECT id FROM registration WHERE activity_id = $1 AND status = 'waitlist' ORDER BY created_at LIMIT 1)
             RETURNING person_id",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(p) = next {
            publish(&mut tx, EVENT_PROMOTED, p, d.row.organizer.id, id, user.0.account_id).await?;
        }
    }
    tx.commit().await?;
    audit(
        &state.db,
        user.0.account_id,
        "activities.cancel",
        "person",
        person,
        serde_json::json!({ "activity": id, "fee_ore": fee }),
    )
    .await;
    Ok(Json(detail(&state, &user, id).await?))
}

// ---------------------------------------------------------------------------------------------
// Arrangören

#[derive(Debug, Deserialize, ToSchema)]
pub struct NewSession {
    pub name: String,
    pub starts_at: DateTime<Utc>,
    pub ends_at: DateTime<Utc>,
    pub capacity: Option<i32>,
    #[serde(default)]
    pub leader: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct NewActivity {
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// `hike`, `camp`, `course` eller `event`.
    pub kind: String,
    pub starts_at: DateTime<Utc>,
    pub ends_at: DateTime<Utc>,
    #[serde(default)]
    pub location: String,
    pub closes_at: DateTime<Utc>,
    pub capacity: Option<i32>,
    #[serde(default)]
    pub fee_ore: i32,
    #[serde(default)]
    pub target_troop_types: Vec<String>,
    #[serde(default)]
    pub target_roles: Vec<String>,
    pub min_age: Option<i32>,
    pub max_age: Option<i32>,
    #[serde(default)]
    pub cancellation: Vec<CancelRule>,
    #[serde(default)]
    pub sessions: Vec<NewSession>,
}

/// Skapar ett arrangemang med enheten som arrangör. Kräver `activities_manage`.
#[utoipa::path(post, path = "/v1/bodies/{id}/activities", tag = "activities",
    params(("id" = String, Path, description = "Arrangörens id eller nyckel")),
    request_body = NewActivity,
    responses((status = 201, body = ActivityDetail), (status = 400, body = crate::error::Problem), (status = 403, body = crate::error::Problem)))]
pub async fn create(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(key): Path<String>,
    Json(req): Json<NewActivity>,
) -> ApiResult<(StatusCode, Json<ActivityDetail>)> {
    let (body_id, _, path) = load_visible_body(&state, &user, &key, Permission::BODY_READ).await?;
    if !user.0.can(MANAGE, &path) {
        return Err(ApiError::Forbidden);
    }
    let name = req.name.trim();
    if name.is_empty()
        || name.chars().count() > 120
        || !["hike", "camp", "course", "event"].contains(&req.kind.as_str())
    {
        return Err(ApiError::BadRequest("namn (1–120 tecken) och typ (hike, camp, course, event) krävs".into()));
    }
    if req.ends_at < req.starts_at || req.closes_at > req.starts_at {
        return Err(ApiError::BadRequest("slut efter start, och anmälan ska stänga före start".into()));
    }
    let mut tx = state.db.begin().await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO activity (organizer_id, name, description, kind, starts_at, ends_at, location, closes_at, capacity, fee_ore,
                               target_troop_types, target_roles, min_age, max_age, cancellation, created_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16) RETURNING id",
    )
    .bind(body_id)
    .bind(name)
    .bind(&req.description)
    .bind(&req.kind)
    .bind(req.starts_at)
    .bind(req.ends_at)
    .bind(&req.location)
    .bind(req.closes_at)
    .bind(req.capacity)
    .bind(req.fee_ore.max(0))
    .bind(&req.target_troop_types)
    .bind(&req.target_roles)
    .bind(req.min_age)
    .bind(req.max_age)
    .bind(serde_json::to_value(&req.cancellation).unwrap_or_default())
    .bind(user.0.account_id)
    .fetch_one(&mut *tx)
    .await?;
    for s in &req.sessions {
        sqlx::query("INSERT INTO activity_session (activity_id, name, starts_at, ends_at, capacity, leader) VALUES ($1, $2, $3, $4, $5, $6)")
            .bind(id)
            .bind(&s.name)
            .bind(s.starts_at)
            .bind(s.ends_at)
            .bind(s.capacity)
            .bind(&s.leader)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    audit(&state.db, user.0.account_id, "activities.create", "body", body_id, serde_json::json!({ "activity": id }))
        .await;
    Ok((StatusCode::CREATED, Json(detail(&state, &user, id).await?)))
}

/// Arrangemang som enheten ordnar. Kräver `activities_manage`.
#[utoipa::path(get, path = "/v1/bodies/{id}/activities", tag = "activities",
    params(("id" = String, Path, description = "Arrangörens id eller nyckel")),
    responses((status = 200, body = [ActivityRow]), (status = 403, body = crate::error::Problem)))]
pub async fn organized(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(key): Path<String>,
) -> ApiResult<Json<Vec<ActivityRow>>> {
    let (body_id, _, path) = load_visible_body(&state, &user, &key, Permission::BODY_READ).await?;
    if !user.0.can(MANAGE, &path) {
        return Err(ApiError::Forbidden);
    }
    let rows: Vec<Row> =
        sqlx::query_as(sqlx::AssertSqlSafe(format!("{SELECT} WHERE a.organizer_id = $1 ORDER BY a.starts_at DESC")))
            .bind(body_id)
            .fetch_all(&state.db)
            .await?;
    Ok(Json(rows.iter().map(|r| to_row(r, &[], &[], &[], user.0.person_id)).collect()))
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct ParticipantRow {
    pub person_id: Uuid,
    pub name: String,
    pub age: i32,
    pub unit: Option<String>,
    pub status: String,
    /// Specialkost. Syns bara för arrangören.
    pub food: String,
    pub sessions: Vec<String>,
    pub checked_in_at: Option<DateTime<Utc>>,
    pub cancel_fee_ore: Option<i32>,
    pub created_at: DateTime<Utc>,
}

async fn require_manage(state: &AppState, user: &CurrentUser, id: Uuid) -> ApiResult<()> {
    let path: String =
        sqlx::query_scalar("SELECT b.path::text FROM activity a JOIN body b ON b.id = a.organizer_id WHERE a.id = $1")
            .bind(id)
            .fetch_optional(&state.db)
            .await?
            .ok_or(ApiError::NotFound)?;
    if !user.0.can(MANAGE, &path) {
        return Err(ApiError::NotFound);
    }
    modules::require(state, super::ID, &path).await
}

/// Deltagarlistan för arrangören: anmälda, väntelista och avanmälda, med specialkost och incheckning.
#[utoipa::path(get, path = "/v1/activities/{id}/participants", tag = "activities",
    params(("id" = Uuid, Path, description = "Arrangemangets id")),
    responses((status = 200, body = [ParticipantRow]), (status = 404, body = crate::error::Problem)))]
pub async fn participants_list(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<ParticipantRow>>> {
    require_manage(&state, &user, id).await?;
    audit(&state.db, user.0.account_id, "activities.participants", "activity", id, serde_json::json!({})).await;
    Ok(Json(
        sqlx::query_as(
            "SELECT r.person_id, p.first_name || ' ' || p.last_name AS name, date_part('year', age(p.birth_date))::int AS age,
                    coalesce(mc.troop_name, mc.group_name) AS unit, r.status, r.food,
                    coalesce((SELECT array_agg(s.name ORDER BY s.starts_at) FROM activity_session s WHERE s.id = ANY(r.session_ids)), '{}')
                        AS sessions,
                    r.checked_in_at, r.cancel_fee_ore, r.created_at
             FROM registration r JOIN person p ON p.id = r.person_id LEFT JOIN member_current mc ON mc.id = p.id
             WHERE r.activity_id = $1
             ORDER BY array_position(ARRAY['registered', 'waitlist', 'cancelled'], r.status), r.created_at",
        )
        .bind(id)
        .fetch_all(&state.db)
        .await?,
    ))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CheckIn {
    pub checked_in: bool,
}

/// Checkar in en deltagare på plats (eller ångrar).
#[utoipa::path(put, path = "/v1/activities/{id}/participants/{person}/check-in", tag = "activities",
    params(("id" = Uuid, Path, description = "Arrangemangets id"), ("person" = Uuid, Path, description = "Personens id")),
    request_body = CheckIn,
    responses((status = 204), (status = 404, body = crate::error::Problem)))]
pub async fn check_in(
    State(state): State<AppState>,
    user: CurrentUser,
    Path((id, person)): Path<(Uuid, Uuid)>,
    Json(req): Json<CheckIn>,
) -> ApiResult<StatusCode> {
    require_manage(&state, &user, id).await?;
    let n = sqlx::query(
        "UPDATE registration SET checked_in_at = CASE WHEN $3 THEN now() END
         WHERE activity_id = $1 AND person_id = $2 AND status = 'registered'",
    )
    .bind(id)
    .bind(person)
    .bind(req.checked_in)
    .execute(&state.db)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(ApiError::NotFound);
    }
    Ok(StatusCode::NO_CONTENT)
}

/// En annan persons arrangemang (fliken i personkortet). För sig själv: samma som Mina.
#[utoipa::path(get, path = "/v1/people/{id}/activities", tag = "activities",
    params(("id" = Uuid, Path, description = "Personens id")),
    responses((status = 200, body = [MyActivity]), (status = 403, body = crate::error::Problem), (status = 404, body = crate::error::Problem)))]
pub async fn person_activities(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<MyActivity>>> {
    let own = participants(&state.db, &user).await?.iter().any(|p| p.id == id);
    if !own {
        let path = person_path(&state.db, id).await?.ok_or(ApiError::NotFound)?;
        if !user.0.can(Permission::MEMBERS_READ, &path) {
            return Err(ApiError::NotFound);
        }
        if !user.0.can(MANAGE, &path) {
            return Err(ApiError::Forbidden);
        }
    }
    Ok(Json(
        sqlx::query_as(
            "SELECT a.id, a.name, a.starts_at, a.location, b.name AS organizer, r.status
             FROM registration r JOIN activity a ON a.id = r.activity_id JOIN body b ON b.id = a.organizer_id
             WHERE r.person_id = $1 AND r.status <> 'cancelled' ORDER BY a.starts_at DESC",
        )
        .bind(id)
        .fetch_all(&state.db)
        .await?,
    ))
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct MyActivity {
    pub id: Uuid,
    pub name: String,
    pub starts_at: DateTime<Utc>,
    pub location: String,
    pub organizer: String,
    pub status: String,
}
