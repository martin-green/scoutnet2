//! API för Märken och programmet: avdelningens vy, avprickning, möten med steg och personens karta.

use std::collections::{HashMap, HashSet};

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    routing::{get, post, put},
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use super::{
    READ, WRITE,
    rules::{BadgeState, ProgramMap, piece},
    store::{self, Progress},
};
use crate::{
    AppState,
    auth::CurrentUser,
    authz::Permission,
    error::{ApiError, ApiResult},
    modules::{
        self,
        attendance::{self, TermQuery, api::MeetingBrief, parse_term},
        person_path,
    },
    routes::{audit, bodies::load_visible_body},
};

// ---------------------------------------------------------------------------------------------
// Avdelningen

#[derive(Debug, Serialize, ToSchema)]
pub struct TroopProgram {
    pub term: String,
    /// Kartan för avdelningens gren. Saknas om grenen inte har någon karta.
    pub map: Option<ProgramMap>,
    pub scouts: Vec<ScoutProgress>,
    /// Avprickningar som väntar på att en ledare godkänner dem.
    pub pending: Vec<PendingItem>,
    /// Terminens möten med sina steg. Saknas när modulen Närvaro är av.
    pub meetings: Option<Vec<MeetingSteps>>,
    /// Om den inloggade får pricka av, godkänna och koppla steg till möten.
    pub can_write: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ScoutProgress {
    pub id: Uuid,
    pub first_name: String,
    pub last_name: String,
    pub done: Vec<Uuid>,
    pub pending: Vec<Uuid>,
    /// Tagna märken.
    pub badges: Vec<Uuid>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PendingItem {
    pub person_id: Uuid,
    pub name: String,
    pub step_id: Uuid,
    /// `attendance` (från ett möte) eller `scout` (scouten har anmält själv).
    pub source: String,
    pub meeting: Option<String>,
    pub recorded_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MeetingSteps {
    pub meeting: MeetingBrief,
    pub step_ids: Vec<Uuid>,
}

#[derive(Debug, sqlx::FromRow)]
struct Scout {
    id: Uuid,
    first_name: String,
    last_name: String,
}

async fn load_troop(state: &AppState, user: &CurrentUser, key: &str) -> ApiResult<(Uuid, String)> {
    let (id, kind, path) = load_visible_body(state, user, key, READ).await?;
    if kind != "troop" {
        return Err(ApiError::BadRequest("märken visas per avdelning".into()));
    }
    Ok((id, path))
}

async fn troop_program(
    state: &AppState,
    user: &CurrentUser,
    troop_id: Uuid,
    path: &str,
    q: &TermQuery,
) -> ApiResult<TroopProgram> {
    let term = parse_term(q.term.as_deref())?;
    let can_write = user.0.can(WRITE, path);
    let map = store::map_for_troop(&state.db, troop_id).await?;
    let scouts = sqlx::query_as::<_, Scout>(
        "SELECT p.id, p.first_name, p.last_name FROM person p
         WHERE p.id IN (SELECT pl.person_id FROM placement pl JOIN body b ON b.id = pl.body_id
                        WHERE b.path <@ $1::ltree AND pl.valid @> current_date AND NOT pl.is_leader)
         ORDER BY p.first_name, p.last_name",
    )
    .bind(path)
    .fetch_all(&state.db)
    .await?;
    let Some(map) = map else {
        return Ok(TroopProgram {
            term: term.to_string(),
            map: None,
            scouts: Vec::new(),
            pending: Vec::new(),
            meetings: None,
            can_write,
        });
    };
    let ids: Vec<Uuid> = scouts.iter().map(|s| s.id).collect();
    let progress = store::progress(&state.db, &map, &ids).await?;
    let earned: Vec<(Uuid, Uuid)> =
        sqlx::query_as("SELECT person_id, badge_id FROM program_badge_earned WHERE person_id = ANY($1)")
            .bind(&ids)
            .fetch_all(&state.db)
            .await?;

    // Möten och deras steg, om Närvaro är på för avdelningen.
    let meetings = if modules::is_active(state, attendance::ID, path).await? {
        let list = attendance::api::troop_meetings(&state.db, troop_id, term.start(), term.end()).await?;
        let meeting_ids: Vec<Uuid> = list.iter().map(|m| m.id).collect();
        let tags: Vec<(Uuid, Uuid)> =
            sqlx::query_as("SELECT meeting_id, step_id FROM program_meeting_step WHERE meeting_id = ANY($1)")
                .bind(&meeting_ids)
                .fetch_all(&state.db)
                .await?;
        Some(
            list.into_iter()
                .map(|m| MeetingSteps {
                    step_ids: tags.iter().filter(|t| t.0 == m.id).map(|t| t.1).collect(),
                    meeting: m,
                })
                .collect::<Vec<_>>(),
        )
    } else {
        None
    };
    let meeting_names: HashMap<Uuid, String> = meetings
        .iter()
        .flatten()
        .map(|m| (m.meeting.id, format!("{} {}", m.meeting.name, m.meeting.date.format("%-d/%-m"))))
        .collect();
    let names: HashMap<Uuid, String> =
        scouts.iter().map(|s| (s.id, format!("{} {}", s.first_name, s.last_name))).collect();
    let pending = progress
        .iter()
        .filter(|p| p.status == "pending")
        .map(|p| PendingItem {
            person_id: p.person_id,
            name: names.get(&p.person_id).cloned().unwrap_or_default(),
            step_id: p.step_id,
            source: p.source.clone(),
            meeting: p.meeting_id.and_then(|m| meeting_names.get(&m).cloned()),
            recorded_at: p.recorded_at,
        })
        .collect();
    let scouts = scouts
        .into_iter()
        .map(|s| ScoutProgress {
            done: progress.iter().filter(|p| p.person_id == s.id && p.status == "done").map(|p| p.step_id).collect(),
            pending: progress
                .iter()
                .filter(|p| p.person_id == s.id && p.status == "pending")
                .map(|p| p.step_id)
                .collect(),
            badges: earned.iter().filter(|e| e.0 == s.id).map(|e| e.1).collect(),
            id: s.id,
            first_name: s.first_name,
            last_name: s.last_name,
        })
        .collect();
    Ok(TroopProgram { term: term.to_string(), map: Some(map), scouts, pending, meetings, can_write })
}

/// Avdelningens karta, scouternas framsteg, väntande godkännanden och terminens möten med steg.
#[utoipa::path(get, path = "/v1/bodies/{id}/program", tag = "program",
    params(("id" = String, Path, description = "Avdelningens id eller nyckel, t.ex. `troop-5003`"), TermQuery),
    responses((status = 200, body = TroopProgram), (status = 404, body = crate::error::Problem)))]
pub async fn get_troop_program(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(key): Path<String>,
    Query(q): Query<TermQuery>,
) -> ApiResult<Json<TroopProgram>> {
    let (troop_id, path) = load_troop(&state, &user, &key).await?;
    Ok(Json(troop_program(&state, &user, troop_id, &path, &q).await?))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ProgressAction {
    pub person_ids: Vec<Uuid>,
    pub step_id: Uuid,
    /// `complete` (pricka av), `approve` (godkänn väntande) eller `undo` (ångra).
    pub action: String,
}

/// Prickar av, godkänner eller ångrar ett steg för en eller flera scouter i avdelningen. Kräver `program_write`.
#[utoipa::path(post, path = "/v1/bodies/{id}/program/progress", tag = "program",
    params(("id" = String, Path, description = "Avdelningens id eller nyckel"), TermQuery),
    request_body = ProgressAction,
    responses((status = 200, body = TroopProgram), (status = 400, body = crate::error::Problem), (status = 403, body = crate::error::Problem)))]
pub async fn post_progress(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(key): Path<String>,
    Query(q): Query<TermQuery>,
    Json(req): Json<ProgressAction>,
) -> ApiResult<Json<TroopProgram>> {
    let (troop_id, path) = load_troop(&state, &user, &key).await?;
    if !user.0.can(WRITE, &path) {
        return Err(ApiError::Forbidden);
    }
    let map = store::map_for_troop(&state.db, troop_id).await?.ok_or(ApiError::NotFound)?;
    if !map.has_step(req.step_id) {
        return Err(ApiError::BadRequest("steget finns inte på avdelningens karta".into()));
    }
    if req.person_ids.is_empty() || req.person_ids.len() > 200 {
        return Err(ApiError::BadRequest("välj 1–200 scouter".into()));
    }
    // Bara scouter som är placerade i avdelningen.
    let placed: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT pl.person_id FROM placement pl JOIN body b ON b.id = pl.body_id
         WHERE b.path <@ $1::ltree AND pl.valid @> current_date AND NOT pl.is_leader AND pl.person_id = ANY($2)",
    )
    .bind(&path)
    .bind(&req.person_ids)
    .fetch_all(&state.db)
    .await?;
    if placed.len() != req.person_ids.iter().collect::<HashSet<_>>().len() {
        return Err(ApiError::BadRequest("någon av personerna är inte scout i avdelningen".into()));
    }
    let actor = Some(user.0.account_id);
    let mut tx = state.db.begin().await?;
    let completed: Vec<Uuid> = match req.action.as_str() {
        "complete" => sqlx::query_scalar(
            "INSERT INTO program_progress (person_id, step_id, status, source, recorded_by, approved_by, approved_at)
                 SELECT p, $2, 'done', 'leader', $3, $3, now() FROM unnest($1::uuid[]) AS p
                 ON CONFLICT (person_id, step_id) DO UPDATE
                   SET status = 'done', approved_by = $3, approved_at = now() WHERE program_progress.status = 'pending'
                 RETURNING person_id",
        )
        .bind(&placed)
        .bind(req.step_id)
        .bind(user.0.account_id)
        .fetch_all(&mut *tx)
        .await?,
        "approve" => {
            sqlx::query_scalar(
                "UPDATE program_progress SET status = 'done', approved_by = $3, approved_at = now()
                 WHERE person_id = ANY($1) AND step_id = $2 AND status = 'pending' RETURNING person_id",
            )
            .bind(&placed)
            .bind(req.step_id)
            .bind(user.0.account_id)
            .fetch_all(&mut *tx)
            .await?
        }
        "undo" => {
            sqlx::query("DELETE FROM program_progress WHERE person_id = ANY($1) AND step_id = $2")
                .bind(&placed)
                .bind(req.step_id)
                .execute(&mut *tx)
                .await?;
            Vec::new()
        }
        other => return Err(ApiError::BadRequest(format!("okänd åtgärd: {other}"))),
    };
    let pairs: Vec<(Uuid, Uuid)> = completed.iter().map(|p| (*p, req.step_id)).collect();
    store::publish_completed(&mut tx, &pairs, troop_id, actor).await?;
    store::refresh_badges(&mut tx, &placed, troop_id, actor).await?;
    tx.commit().await?;
    audit(
        &state.db,
        user.0.account_id,
        &format!("program.{}", req.action),
        "body",
        troop_id,
        serde_json::json!({ "persons": placed, "step": req.step_id }),
    )
    .await;
    Ok(Json(troop_program(&state, &user, troop_id, &path, &q).await?))
}

// ---------------------------------------------------------------------------------------------
// Möten

#[derive(Debug, Deserialize, Serialize, ToSchema)]
pub struct MeetingStepsUpdate {
    pub step_ids: Vec<Uuid>,
}

/// Kopplar programsteg till ett möte. Närvarande scouter får stegen direkt, och scouter som
/// registreras senare får dem när närvaron sparas. Kräver `program_write`.
#[utoipa::path(put, path = "/v1/meetings/{id}/program-steps", tag = "program",
    params(("id" = Uuid, Path, description = "Mötets id")),
    request_body = MeetingStepsUpdate,
    responses((status = 200, body = MeetingStepsUpdate), (status = 400, body = crate::error::Problem), (status = 404, body = crate::error::Problem)))]
pub async fn put_meeting_steps(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
    Json(req): Json<MeetingStepsUpdate>,
) -> ApiResult<Json<MeetingStepsUpdate>> {
    let (meeting, path) = attendance::api::meeting(&state.db, id).await?.ok_or(ApiError::NotFound)?;
    if !user.0.can(READ, &path) {
        return Err(ApiError::NotFound);
    }
    modules::require(&state, super::ID, &path).await?;
    if !user.0.can(WRITE, &path) {
        return Err(ApiError::Forbidden);
    }
    let map = store::map_for_troop(&state.db, meeting.troop_id).await?.ok_or(ApiError::NotFound)?;
    let mut steps = req.step_ids.clone();
    steps.sort_unstable();
    steps.dedup();
    if steps.len() > 10 || steps.iter().any(|s| !map.has_step(*s)) {
        return Err(ApiError::BadRequest("högst 10 steg från avdelningens karta".into()));
    }
    let mut tx = state.db.begin().await?;
    sqlx::query("DELETE FROM program_meeting_step WHERE meeting_id = $1").bind(id).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO program_meeting_step (meeting_id, step_id) SELECT $1, s FROM unnest($2::uuid[]) AS s")
        .bind(id)
        .bind(&steps)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    store::sync_meeting(&state, id).await?;
    audit(&state.db, user.0.account_id, "program.meeting_steps", "meeting", id, serde_json::json!({ "steps": steps }))
        .await;
    Ok(Json(MeetingStepsUpdate { step_ids: steps }))
}

// ---------------------------------------------------------------------------------------------
// Personens karta (fliken Märken och Min profil)

#[derive(Debug, Serialize, ToSchema)]
pub struct PersonProgram {
    /// Kartan för personens gren. Saknas om personen inte är scout i en avdelning med karta.
    pub map: Option<ProgramMap>,
    pub progress: Vec<Progress>,
    /// Steg som är nästa möjliga på kartan.
    pub open_steps: Vec<Uuid>,
    pub badges: Vec<BadgeState>,
    /// Steget där pjäsen står.
    pub piece: Option<Uuid>,
    /// Personen själv kan anmäla steg som klara.
    pub can_report: bool,
}

async fn person_program(state: &AppState, person: Uuid, is_self: bool) -> ApiResult<PersonProgram> {
    let troop: Option<Uuid> = sqlx::query_scalar("SELECT troop_id FROM member_current WHERE id = $1")
        .bind(person)
        .fetch_optional(&state.db)
        .await?
        .flatten();
    let map = match troop {
        Some(t) => store::map_for_troop(&state.db, t).await?,
        None => None,
    };
    let Some(map) = map else {
        return Ok(PersonProgram {
            map: None,
            progress: Vec::new(),
            open_steps: Vec::new(),
            badges: Vec::new(),
            piece: None,
            can_report: false,
        });
    };
    let progress = store::progress(&state.db, &map, &[person]).await?;
    let done = store::done_set(&progress, person);
    let in_order: Vec<Uuid> = progress.iter().filter(|p| p.status == "done").map(|p| p.step_id).collect();
    Ok(PersonProgram {
        open_steps: map.open_steps(&done),
        badges: map.badge_states(&done),
        piece: piece(&in_order),
        can_report: is_self,
        progress,
        map: Some(map),
    })
}

async fn check_person(state: &AppState, user: &CurrentUser, id: Uuid) -> ApiResult<bool> {
    let path = person_path(&state.db, id).await?.ok_or(ApiError::NotFound)?;
    let is_self = user.0.person_id == id;
    if !is_self && !user.0.can(Permission::MEMBERS_READ, &path) {
        return Err(ApiError::NotFound);
    }
    if !is_self && !user.0.can(READ, &path) {
        return Err(ApiError::Forbidden);
    }
    Ok(is_self)
}

/// Personens karta: avprickningar, öppna steg, märken och pjäsens plats.
#[utoipa::path(get, path = "/v1/people/{id}/program", tag = "program",
    params(("id" = Uuid, Path, description = "Personens id")),
    responses((status = 200, body = PersonProgram), (status = 403, body = crate::error::Problem), (status = 404, body = crate::error::Problem)))]
pub async fn get_person_program(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<PersonProgram>> {
    let is_self = check_person(&state, &user, id).await?;
    Ok(Json(person_program(&state, id, is_self).await?))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ReportStep {
    pub step_id: Uuid,
}

/// Scouten anmäler själv att ett steg är klart. Ledaren godkänner. Bara för den egna kartan.
#[utoipa::path(post, path = "/v1/people/{id}/program/report", tag = "program",
    params(("id" = Uuid, Path, description = "Personens id (den inloggade)")),
    request_body = ReportStep,
    responses((status = 200, body = PersonProgram), (status = 400, body = crate::error::Problem), (status = 403, body = crate::error::Problem)))]
pub async fn report_step(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
    Json(req): Json<ReportStep>,
) -> ApiResult<Json<PersonProgram>> {
    if !check_person(&state, &user, id).await? {
        return Err(ApiError::Forbidden);
    }
    let current = person_program(&state, id, true).await?;
    let map = current.map.as_ref().ok_or(ApiError::NotFound)?;
    if !map.has_step(req.step_id) {
        return Err(ApiError::BadRequest("steget finns inte på din karta".into()));
    }
    sqlx::query(
        "INSERT INTO program_progress (person_id, step_id, status, source, recorded_by)
         VALUES ($1, $2, 'pending', 'scout', $3) ON CONFLICT (person_id, step_id) DO NOTHING",
    )
    .bind(id)
    .bind(req.step_id)
    .bind(user.0.account_id)
    .execute(&state.db)
    .await?;
    audit(&state.db, user.0.account_id, "program.report", "person", id, serde_json::json!({ "step": req.step_id }))
        .await;
    Ok(Json(person_program(&state, id, true).await?))
}

/// Scouten tar tillbaka en egen anmälan som ingen ledare har godkänt ännu.
#[utoipa::path(delete, path = "/v1/people/{id}/program/report/{step}", tag = "program",
    params(("id" = Uuid, Path, description = "Personens id (den inloggade)"), ("step" = Uuid, Path, description = "Stegets id")),
    responses((status = 200, body = PersonProgram), (status = 403, body = crate::error::Problem)))]
pub async fn withdraw_report(
    State(state): State<AppState>,
    user: CurrentUser,
    Path((id, step)): Path<(Uuid, Uuid)>,
) -> ApiResult<Json<PersonProgram>> {
    if !check_person(&state, &user, id).await? {
        return Err(ApiError::Forbidden);
    }
    sqlx::query("DELETE FROM program_progress WHERE person_id = $1 AND step_id = $2 AND status = 'pending' AND source = 'scout'")
        .bind(id)
        .bind(step)
        .execute(&state.db)
        .await?;
    Ok(Json(person_program(&state, id, true).await?))
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/v1/bodies/{id}/program", get(get_troop_program))
        .route("/v1/bodies/{id}/program/progress", post(post_progress))
        .route("/v1/meetings/{id}/program-steps", put(put_meeting_steps))
        .route("/v1/people/{id}/program", get(get_person_program))
        .route("/v1/people/{id}/program/report", post(report_step))
        .route("/v1/people/{id}/program/report/{step}", axum::routing::delete(withdraw_report))
}
