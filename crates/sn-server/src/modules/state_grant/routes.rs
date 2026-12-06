//! API för Statsbidrag: kontroll och jämförelse mellan nivåerna, nivåval, ögonblicksbild,
//! årsmöten med justering och protokoll, och ansökan.

use std::collections::HashMap;

use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderValue, header},
    response::{IntoResponse, Response},
};
use chrono::{Datelike, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use super::{MANAGE, MEETING, READ, rules};
use crate::{
    AppState,
    auth::CurrentUser,
    error::{ApiError, ApiResult},
    modules::{self, attendance},
    pdf::Page,
    routes::{audit, bodies::load_visible_body},
};

/// Stadgan som antas på årsmötet (påhittat utdrag i prototypen).
pub const BYLAWS: &str = "Stadga för patrull eller avdelning (exempel, version 2026). \
1. Föreningen är en del av Scouterna och följer Scouternas stadgar. \
2. Föreningen har till ändamål att bedriva scoutverksamhet för barn och unga. \
3. Årsmötet hålls varje år före mars månads utgång. \
4. Styrelsen består av ordförande (patrulledare), vice ordförande och revisor.";

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct YearQuery {
    /// Bidragsår (året som ögonblicksbilden 31 december gäller). Standard: innevarande år.
    pub year: Option<i32>,
}

fn year_or_current(y: Option<i32>) -> i32 {
    y.unwrap_or_else(|| Utc::now().year())
}

async fn load_group(state: &AppState, user: &CurrentUser, key: &str) -> ApiResult<(Uuid, String)> {
    let (id, kind, path) = load_visible_body(state, user, key, READ).await?;
    if kind != "group" {
        return Err(ApiError::BadRequest("statsbidraget söks per kår".into()));
    }
    Ok((id, path))
}

// ---------------------------------------------------------------------------------------------
// Medlemmar och föreningar

#[derive(Debug, Clone, sqlx::FromRow)]
struct MemberRow {
    person_id: Uuid,
    birth_year: i32,
    troop_id: Option<Uuid>,
    patrol_id: Option<Uuid>,
    is_leader: bool,
    confirmed: bool,
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct Unit {
    id: Uuid,
    number: i32,
    kind: String,
    name: String,
    parent_id: Option<Uuid>,
}

/// Medlemmarna från ögonblicksbilden om den finns, annars som de är nu.
async fn members(
    db: &sqlx::PgPool,
    group_id: Uuid,
    year: i32,
) -> sqlx::Result<(Vec<MemberRow>, Option<chrono::DateTime<Utc>>)> {
    let taken: Option<chrono::DateTime<Utc>> =
        sqlx::query_scalar("SELECT max(taken_at) FROM state_grant_snapshot WHERE group_id = $1 AND year = $2")
            .bind(group_id)
            .bind(year)
            .fetch_one(db)
            .await?;
    if taken.is_some() {
        let rows = sqlx::query_as(
            "SELECT person_id, birth_year, troop_id, patrol_id, is_leader, confirmed FROM state_grant_snapshot
             WHERE group_id = $1 AND year = $2",
        )
        .bind(group_id)
        .bind(year)
        .fetch_all(db)
        .await?;
        return Ok((rows, taken));
    }
    let rows = sqlx::query_as(
        "SELECT mc.id AS person_id, extract(year FROM mc.birth_date)::int AS birth_year, mc.troop_id, mc.patrol_id, mc.is_leader,
                EXISTS (SELECT 1 FROM membership_term t WHERE t.person_id = mc.id AND t.group_id = $1
                        AND t.term_id IN ($2 * 10, $2 * 10 + 1)) AS confirmed
         FROM member_current mc WHERE mc.group_id = $1 AND mc.membership_status = 'active'",
    )
    .bind(group_id)
    .bind(year)
    .fetch_all(db)
    .await?;
    Ok((rows, None))
}

async fn units(db: &sqlx::PgPool, group_path: &str) -> sqlx::Result<Vec<Unit>> {
    sqlx::query_as(
        "SELECT id, number, kind, name, parent_id FROM body WHERE path <@ $1::ltree AND kind IN ('group', 'troop', 'patrol')
         AND status = 'active' ORDER BY nlevel(path), name",
    )
    .bind(group_path)
    .fetch_all(db)
    .await
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct Association {
    pub body_id: Uuid,
    /// Enhetens nummer (för adressen, t.ex. `/patrull/7001`).
    pub number: i32,
    pub name: String,
    pub kind: String,
    pub check: rules::Check,
    /// Årsmötets status: `none`, `draft` eller `signed`.
    pub meeting: String,
    pub meeting_id: Option<Uuid>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct LevelResult {
    /// `group`, `troop` eller `patrol`.
    pub level: String,
    pub label: String,
    pub associations: Vec<Association>,
    pub passing: usize,
    /// Medlemmar i åldersspannet i godkända föreningar.
    pub counted_members: usize,
    pub estimate_ore: i64,
}

fn to_members(rows: &[&MemberRow]) -> Vec<rules::Member> {
    rows.iter()
        .map(|m| rules::Member { person_id: m.person_id, birth_year: m.birth_year, confirmed: m.confirmed })
        .collect()
}

fn levels(
    rules_: &rules::Rules,
    year: i32,
    rows: &[MemberRow],
    units: &[Unit],
    meetings: &HashMap<Uuid, (Uuid, String)>,
) -> (Vec<LevelResult>, Vec<String>) {
    let mut out = Vec::new();
    let mut suggestions = Vec::new();
    for (level, label) in [("group", "Kåren"), ("troop", "Avdelningar"), ("patrol", "Patruller")] {
        let mut associations = Vec::new();
        for u in units.iter().filter(|u| u.kind == level) {
            let ms: Vec<&MemberRow> = rows
                .iter()
                .filter(|m| match level {
                    "group" => true,
                    "troop" => m.troop_id == Some(u.id),
                    _ => m.patrol_id == Some(u.id),
                })
                .collect();
            let (meeting_id, meeting) =
                meetings.get(&u.id).map_or((None, "none".to_owned()), |(id, st)| (Some(*id), st.clone()));
            associations.push(Association {
                body_id: u.id,
                number: u.number,
                name: u.name.clone(),
                kind: u.kind.clone(),
                check: rules::check(rules_, year, &to_members(&ms)),
                meeting,
                meeting_id,
            });
        }
        let passing: Vec<&Association> = associations.iter().filter(|a| a.check.ok).collect();
        out.push(LevelResult {
            level: level.into(),
            label: label.into(),
            passing: passing.len(),
            counted_members: passing.iter().map(|a| a.check.in_age).sum(),
            estimate_ore: passing.iter().map(|a| a.check.estimate_ore).sum(),
            associations,
        });
    }
    // Förslag: scouter utan patrull, och små patruller som tillsammans skulle räcka.
    for troop in units.iter().filter(|u| u.kind == "troop") {
        let has_patrols = units.iter().any(|u| u.kind == "patrol" && u.parent_id == Some(troop.id));
        let without =
            rows.iter().filter(|m| m.troop_id == Some(troop.id) && m.patrol_id.is_none() && !m.is_leader).count();
        if has_patrols && without > 0 {
            suggestions.push(format!("{without} scouter saknar patrull i {}", troop.name));
        }
        let small: Vec<&Association> = out[2]
            .associations
            .iter()
            .filter(|a| !a.check.ok && units.iter().any(|u| u.id == a.body_id && u.parent_id == Some(troop.id)))
            .collect();
        if small.len() >= 2 {
            let sum: usize = small.iter().take(2).map(|a| a.check.members).sum();
            if sum >= rules_.min_members {
                suggestions.push(format!("{} och {} har tillsammans {sum} medlemmar", small[0].name, small[1].name));
            }
        }
    }
    (out, suggestions)
}

#[derive(Debug, Serialize, ToSchema)]
pub struct StateGrant {
    pub year: i32,
    pub rules: rules::Rules,
    /// Vald nivå: `group`, `troop` eller `patrol`. Standard: den som ger mest.
    pub level: String,
    pub level_chosen: bool,
    pub levels: Vec<LevelResult>,
    pub suggestions: Vec<String>,
    /// När ögonblicksbilden togs. Saknas: kontrollen bygger på läget just nu.
    pub snapshot_taken_at: Option<chrono::DateTime<Utc>>,
    pub application: Option<ApplicationInfo>,
    /// Det som saknas innan ansökan kan skickas.
    pub missing: Vec<String>,
    pub can_manage: bool,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct ApplicationInfo {
    pub level: String,
    pub status: String,
    pub associations: i32,
    pub members: i32,
    pub estimate_ore: i64,
    pub submitted_at: chrono::DateTime<Utc>,
}

async fn state_grant(
    state: &AppState,
    user: &CurrentUser,
    group_id: Uuid,
    path: &str,
    year: i32,
) -> ApiResult<StateGrant> {
    let r = rules::Rules::default();
    let (rows, taken) = members(&state.db, group_id, year).await?;
    let units = units(&state.db, path).await?;
    let meetings: HashMap<Uuid, (Uuid, String)> = sqlx::query_as::<_, (Uuid, Uuid, String)>(
        "SELECT m.body_id, m.id, m.status FROM state_grant_meeting m JOIN body b ON b.id = m.body_id
         WHERE m.year = $1 AND b.path <@ $2::ltree",
    )
    .bind(year)
    .bind(path)
    .fetch_all(&state.db)
    .await?
    .into_iter()
    .map(|(b, id, st)| (b, (id, st)))
    .collect();
    let (levels, suggestions) = levels(&r, year, &rows, &units, &meetings);
    let chosen: Option<String> =
        sqlx::query_scalar("SELECT level FROM state_grant_choice WHERE group_id = $1 AND year = $2")
            .bind(group_id)
            .bind(year)
            .fetch_optional(&state.db)
            .await?;
    let best = levels.iter().max_by_key(|l| l.estimate_ore).map_or_else(|| "group".to_owned(), |l| l.level.clone());
    let level = chosen.clone().unwrap_or(best);
    let application = sqlx::query_as(
        "SELECT level, status, associations, members, estimate_ore, submitted_at FROM state_grant_application WHERE group_id = $1 AND year = $2",
    )
    .bind(group_id)
    .bind(year)
    .fetch_optional(&state.db)
    .await?;
    let mut missing = Vec::new();
    if chosen.is_none() {
        missing.push("Kåren har inte valt nivå.".to_owned());
    }
    if taken.is_none() {
        missing.push(format!("Ögonblicksbilden tas 31 december {year}."));
    }
    if let Some(l) = levels.iter().find(|l| l.level == level) {
        for a in l.associations.iter().filter(|a| a.check.ok && a.meeting != "signed") {
            missing.push(format!("{}: årsmötet är inte justerat.", a.name));
        }
        if l.passing == 0 {
            missing.push("Ingen medlemsförening uppfyller reglerna på vald nivå.".into());
        }
    }
    Ok(StateGrant {
        year,
        rules: r,
        level,
        level_chosen: chosen.is_some(),
        levels,
        suggestions,
        snapshot_taken_at: taken,
        application,
        missing,
        can_manage: user.0.can(MANAGE, path),
    })
}

/// Kårens statsbidrag: regelkontroll per medlemsförening, jämförelse mellan nivåerna, förslag,
/// årsmötenas status och ansökan. Ändrar inget. Kräver `state_grant_read`.
#[utoipa::path(get, path = "/v1/bodies/{id}/state-grant", tag = "state_grant",
    params(("id" = String, Path, description = "Kårens id eller nyckel"), YearQuery),
    responses((status = 200, body = StateGrant), (status = 404, body = crate::error::Problem)))]
pub async fn get_state_grant(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(key): Path<String>,
    Query(q): Query<YearQuery>,
) -> ApiResult<Json<StateGrant>> {
    let (group_id, path) = load_group(&state, &user, &key).await?;
    Ok(Json(state_grant(&state, &user, group_id, &path, year_or_current(q.year)).await?))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ChooseLevel {
    pub year: i32,
    /// `group`, `troop` eller `patrol`.
    pub level: String,
}

/// Väljer nivå för medlemsföreningarna. Kräver `state_grant_manage`.
#[utoipa::path(put, path = "/v1/bodies/{id}/state-grant/level", tag = "state_grant",
    params(("id" = String, Path, description = "Kårens id eller nyckel")),
    request_body = ChooseLevel,
    responses((status = 200, body = StateGrant), (status = 403, body = crate::error::Problem), (status = 409, body = crate::error::Problem)))]
pub async fn choose_level(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(key): Path<String>,
    Json(req): Json<ChooseLevel>,
) -> ApiResult<Json<StateGrant>> {
    let (group_id, path) = load_group(&state, &user, &key).await?;
    if !user.0.can(MANAGE, &path) {
        return Err(ApiError::Forbidden);
    }
    if !["group", "troop", "patrol"].contains(&req.level.as_str()) {
        return Err(ApiError::BadRequest("nivån ska vara group, troop eller patrol".into()));
    }
    let submitted: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM state_grant_application WHERE group_id = $1 AND year = $2)")
            .bind(group_id)
            .bind(req.year)
            .fetch_one(&state.db)
            .await?;
    if submitted {
        return Err(ApiError::Conflict("ansökan är redan inskickad".into()));
    }
    sqlx::query(
        "INSERT INTO state_grant_choice (group_id, year, level, chosen_by) VALUES ($1, $2, $3, $4)
         ON CONFLICT (group_id, year) DO UPDATE SET level = EXCLUDED.level, chosen_by = EXCLUDED.chosen_by, chosen_at = now()",
    )
    .bind(group_id)
    .bind(req.year)
    .bind(&req.level)
    .bind(user.0.account_id)
    .execute(&state.db)
    .await?;
    audit(
        &state.db,
        user.0.account_id,
        "state_grant.level",
        "body",
        group_id,
        serde_json::json!({ "year": req.year, "level": req.level }),
    )
    .await;
    Ok(Json(state_grant(&state, &user, group_id, &path, req.year).await?))
}

/// Tar ögonblicksbilden för kåren (normalt ett jobb 31 december). Kan bara tas en gång per år.
pub async fn take_snapshot(db: &sqlx::PgPool, group_id: Uuid, year: i32) -> sqlx::Result<u64> {
    Ok(sqlx::query(
        "INSERT INTO state_grant_snapshot (group_id, year, person_id, birth_year, troop_id, patrol_id, is_leader, confirmed)
         SELECT $1, $2, mc.id, extract(year FROM mc.birth_date)::int, mc.troop_id, mc.patrol_id, mc.is_leader,
                EXISTS (SELECT 1 FROM membership_term t WHERE t.person_id = mc.id AND t.group_id = $1
                        AND t.term_id IN ($2 * 10, $2 * 10 + 1))
         FROM member_current mc WHERE mc.group_id = $1 AND mc.membership_status = 'active'
           AND NOT EXISTS (SELECT 1 FROM state_grant_snapshot s WHERE s.group_id = $1 AND s.year = $2)",
    )
    .bind(group_id)
    .bind(year)
    .execute(db)
    .await?
    .rows_affected())
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct YearBody {
    pub year: i32,
}

/// Tar ögonblicksbilden nu i stället för 31 december (för demon). Kräver `state_grant_manage`.
#[utoipa::path(post, path = "/v1/bodies/{id}/state-grant/snapshot", tag = "state_grant",
    params(("id" = String, Path, description = "Kårens id eller nyckel")),
    request_body = YearBody,
    responses((status = 200, body = StateGrant), (status = 403, body = crate::error::Problem), (status = 409, body = crate::error::Problem)))]
pub async fn snapshot_now(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(key): Path<String>,
    Json(req): Json<YearBody>,
) -> ApiResult<Json<StateGrant>> {
    let (group_id, path) = load_group(&state, &user, &key).await?;
    if !user.0.can(MANAGE, &path) {
        return Err(ApiError::Forbidden);
    }
    if take_snapshot(&state.db, group_id, req.year).await? == 0 {
        return Err(ApiError::Conflict("ögonblicksbilden är redan tagen och kan inte ändras".into()));
    }
    audit(
        &state.db,
        user.0.account_id,
        "state_grant.snapshot",
        "body",
        group_id,
        serde_json::json!({ "year": req.year }),
    )
    .await;
    Ok(Json(state_grant(&state, &user, group_id, &path, req.year).await?))
}

/// Skickar in ansökan. Kräver ögonblicksbild, vald nivå och justerade årsmöten för de föreningar som
/// uppfyller reglerna. Kräver `state_grant_manage` och färsk inloggning.
#[utoipa::path(post, path = "/v1/bodies/{id}/state-grant/submit", tag = "state_grant",
    params(("id" = String, Path, description = "Kårens id eller nyckel")),
    request_body = YearBody,
    responses((status = 200, body = StateGrant), (status = 400, body = crate::error::Problem), (status = 401, body = crate::error::Problem),
        (status = 403, body = crate::error::Problem)))]
pub async fn submit(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(key): Path<String>,
    Json(req): Json<YearBody>,
) -> ApiResult<Json<StateGrant>> {
    let (group_id, path) = load_group(&state, &user, &key).await?;
    if !user.0.can(MANAGE, &path) {
        return Err(ApiError::Forbidden);
    }
    if !user.0.has_recent_auth() {
        return Err(ApiError::StepUpRequired);
    }
    let sg = state_grant(&state, &user, group_id, &path, req.year).await?;
    if sg.application.is_some() {
        return Err(ApiError::Conflict("ansökan är redan inskickad".into()));
    }
    if !sg.missing.is_empty() {
        return Err(ApiError::BadRequest(sg.missing.join(" ")));
    }
    let l = sg.levels.iter().find(|l| l.level == sg.level).ok_or(ApiError::NotFound)?;
    sqlx::query(
        "INSERT INTO state_grant_application (group_id, year, level, associations, members, estimate_ore, submitted_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(group_id)
    .bind(req.year)
    .bind(&sg.level)
    .bind(i32::try_from(l.passing).unwrap_or(i32::MAX))
    .bind(i32::try_from(l.counted_members).unwrap_or(i32::MAX))
    .bind(l.estimate_ore)
    .bind(user.0.account_id)
    .execute(&state.db)
    .await?;
    audit(
        &state.db,
        user.0.account_id,
        "state_grant.submit",
        "body",
        group_id,
        serde_json::json!({ "year": req.year, "level": sg.level }),
    )
    .await;
    Ok(Json(state_grant(&state, &user, group_id, &path, req.year).await?))
}

// ---------------------------------------------------------------------------------------------
// Årsmötet

#[derive(Debug, Clone, Serialize, ToSchema, sqlx::FromRow)]
pub struct PersonRef {
    pub id: Uuid,
    pub name: String,
    pub is_leader: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AnnualMeeting {
    pub id: Option<Uuid>,
    pub body_id: Uuid,
    pub body_name: String,
    pub year: i32,
    pub held_on: NaiveDate,
    /// Föreningens medlemmar (för närvaro och val) och avdelningens ledare.
    pub members: Vec<PersonRef>,
    pub present: Vec<Uuid>,
    pub chair_id: Option<Uuid>,
    pub secretary_id: Option<Uuid>,
    pub adjuster_ids: Vec<Uuid>,
    pub bylaws: String,
    pub bylaws_accepted: bool,
    /// Val: `leader` (patrulledare eller ordförande), `vice` och `auditor`.
    pub elections: HashMap<String, Uuid>,
    pub report: String,
    pub audit: String,
    pub decisions: String,
    /// `none`, `draft` eller `signed`.
    pub status: String,
    pub signatures: Vec<Signature>,
    pub can_edit: bool,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Signature {
    pub name: String,
    pub role: String,
    pub auth_level: String,
    pub signed_at: chrono::DateTime<Utc>,
    /// Protokollets hash (SHA-256, hex) vid justeringen.
    pub hash: String,
}

#[derive(Debug, sqlx::FromRow)]
struct MeetingRow {
    id: Uuid,
    held_on: NaiveDate,
    present: Vec<Uuid>,
    chair_id: Option<Uuid>,
    secretary_id: Option<Uuid>,
    adjuster_ids: Vec<Uuid>,
    bylaws_accepted: bool,
    elections: serde_json::Value,
    report: String,
    audit: String,
    decisions: String,
    status: String,
}

async fn load_unit(state: &AppState, user: &CurrentUser, key: &str) -> ApiResult<(Uuid, String, String, String)> {
    let (id, kind, path) = load_visible_body(state, user, key, READ).await?;
    if !matches!(kind.as_str(), "group" | "troop" | "patrol") {
        return Err(ApiError::BadRequest("årsmöten hålls för kåren, avdelningar och patruller".into()));
    }
    let name: String = sqlx::query_scalar("SELECT name FROM body WHERE id = $1").bind(id).fetch_one(&state.db).await?;
    Ok((id, kind, path, name))
}

async fn unit_members(db: &sqlx::PgPool, path: &str) -> sqlx::Result<Vec<PersonRef>> {
    sqlx::query_as(
        "SELECT p.id, p.first_name || ' ' || p.last_name AS name, bool_or(pl.is_leader) AS is_leader
         FROM placement pl JOIN body b ON b.id = pl.body_id JOIN person p ON p.id = pl.person_id
         WHERE (b.path <@ $1::ltree OR (pl.is_leader AND b.path @> $1::ltree AND b.kind = 'troop')) AND pl.valid @> current_date
         GROUP BY p.id ORDER BY bool_or(pl.is_leader), p.first_name, p.last_name",
    )
    .bind(path)
    .fetch_all(db)
    .await
}

/// Förifylld verksamhetsredovisning från Närvaro (om modulen är på).
async fn report_draft(state: &AppState, unit: Uuid, path: &str, year: i32) -> ApiResult<String> {
    if !modules::is_active(state, attendance::ID, path).await? {
        return Ok(String::new());
    }
    let troop: Option<Uuid> = sqlx::query_scalar(
        "SELECT t.id FROM body t, body u WHERE u.id = $1 AND t.kind = 'troop' AND u.path <@ t.path LIMIT 1",
    )
    .bind(unit)
    .fetch_optional(&state.db)
    .await?;
    let Some(troop) = troop else { return Ok(String::new()) };
    let from = NaiveDate::from_ymd_opt(year, 1, 1).unwrap_or_default();
    let to = NaiveDate::from_ymd_opt(year, 12, 31).unwrap_or_default();
    let meetings = attendance::api::troop_meetings(&state.db, troop, from, to).await?;
    let held: Vec<_> = meetings.iter().filter(|m| m.is_past && m.present > 0).collect();
    let hikes = held.iter().filter(|m| m.kind != "meeting").count();
    let avg = if held.is_empty() {
        0
    } else {
        held.iter().map(|m| m.present).sum::<i64>() / i64::try_from(held.len()).unwrap_or(1)
    };
    Ok(format!(
        "Under {year} har vi haft {} möten och {hikes} hajker eller aktiviteter, med i snitt {avg} scouter på varje.",
        held.len() - hikes
    ))
}

async fn annual_meeting(state: &AppState, user: &CurrentUser, key: &str, year: i32) -> ApiResult<AnnualMeeting> {
    let (unit, _, path, name) = load_unit(state, user, key).await?;
    let members = unit_members(&state.db, &path).await?;
    let row: Option<MeetingRow> = sqlx::query_as(
        "SELECT id, held_on, present, chair_id, secretary_id, adjuster_ids, bylaws_accepted, elections, report, audit, decisions, status
         FROM state_grant_meeting WHERE body_id = $1 AND year = $2",
    )
    .bind(unit)
    .bind(year)
    .fetch_optional(&state.db)
    .await?;
    let signatures = match &row {
        Some(r) => sqlx::query_as(
            "SELECT name, role, auth_level, signed_at, encode(protocol_sha256, 'hex') AS hash FROM state_grant_signature
             WHERE meeting_id = $1 ORDER BY signed_at",
        )
        .bind(r.id)
        .fetch_all(&state.db)
        .await?,
        None => Vec::new(),
    };
    let can_edit = user.0.can(MEETING, &path) && row.as_ref().is_none_or(|r| r.status == "draft");
    Ok(match row {
        Some(r) => AnnualMeeting {
            id: Some(r.id),
            body_id: unit,
            body_name: name,
            year,
            held_on: r.held_on,
            members,
            present: r.present,
            chair_id: r.chair_id,
            secretary_id: r.secretary_id,
            adjuster_ids: r.adjuster_ids,
            bylaws: BYLAWS.into(),
            bylaws_accepted: r.bylaws_accepted,
            elections: serde_json::from_value(r.elections).unwrap_or_default(),
            report: r.report,
            audit: r.audit,
            decisions: r.decisions,
            status: r.status,
            signatures,
            can_edit,
        },
        None => AnnualMeeting {
            id: None,
            body_id: unit,
            body_name: name,
            year,
            held_on: Utc::now().date_naive(),
            present: Vec::new(),
            chair_id: None,
            secretary_id: None,
            adjuster_ids: Vec::new(),
            bylaws: BYLAWS.into(),
            bylaws_accepted: false,
            elections: HashMap::new(),
            report: report_draft(state, unit, &path, year).await?,
            audit: String::new(),
            decisions: String::new(),
            status: "none".into(),
            signatures,
            members,
            can_edit,
        },
    })
}

/// Årsmötet för en avdelning eller patrull: sparat eller ett nytt utkast med förifylld verksamhetsredovisning.
#[utoipa::path(get, path = "/v1/bodies/{id}/annual-meeting", tag = "state_grant",
    params(("id" = String, Path, description = "Avdelningens eller patrullens id eller nyckel"), YearQuery),
    responses((status = 200, body = AnnualMeeting), (status = 404, body = crate::error::Problem)))]
pub async fn get_annual_meeting(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(key): Path<String>,
    Query(q): Query<YearQuery>,
) -> ApiResult<Json<AnnualMeeting>> {
    Ok(Json(annual_meeting(&state, &user, &key, year_or_current(q.year)).await?))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SaveMeeting {
    pub year: i32,
    pub held_on: NaiveDate,
    pub present: Vec<Uuid>,
    pub chair_id: Option<Uuid>,
    pub secretary_id: Option<Uuid>,
    pub adjuster_ids: Vec<Uuid>,
    pub bylaws_accepted: bool,
    pub elections: HashMap<String, Uuid>,
    pub report: String,
    pub audit: String,
    pub decisions: String,
}

/// Sparar årsmötet (stegvis under mötet). Ett justerat protokoll kan inte ändras. Kräver `state_grant_meeting`.
#[utoipa::path(put, path = "/v1/bodies/{id}/annual-meeting", tag = "state_grant",
    params(("id" = String, Path, description = "Avdelningens eller patrullens id eller nyckel")),
    request_body = SaveMeeting,
    responses((status = 200, body = AnnualMeeting), (status = 400, body = crate::error::Problem), (status = 403, body = crate::error::Problem),
        (status = 409, body = crate::error::Problem)))]
pub async fn save_annual_meeting(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(key): Path<String>,
    Json(req): Json<SaveMeeting>,
) -> ApiResult<Json<AnnualMeeting>> {
    let (unit, _, path, _) = load_unit(&state, &user, &key).await?;
    if !user.0.can(MEETING, &path) {
        return Err(ApiError::Forbidden);
    }
    let members: Vec<Uuid> = unit_members(&state.db, &path).await?.into_iter().map(|m| m.id).collect();
    let all_ids = req
        .present
        .iter()
        .chain(&req.adjuster_ids)
        .chain(req.chair_id.iter())
        .chain(req.secretary_id.iter())
        .chain(req.elections.values());
    if let Some(bad) = all_ids.into_iter().find(|id| !members.contains(id)) {
        return Err(ApiError::BadRequest(format!("{bad} hör inte till föreningen")));
    }
    if let Some(k) = req.elections.keys().find(|k| !["leader", "vice", "auditor"].contains(&k.as_str())) {
        return Err(ApiError::BadRequest(format!("okänt val: {k}")));
    }
    let done = sqlx::query(
        "INSERT INTO state_grant_meeting (body_id, year, held_on, present, chair_id, secretary_id, adjuster_ids, bylaws_accepted,
                                          elections, report, audit, decisions, created_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
         ON CONFLICT (body_id, year) DO UPDATE SET held_on = EXCLUDED.held_on, present = EXCLUDED.present, chair_id = EXCLUDED.chair_id,
             secretary_id = EXCLUDED.secretary_id, adjuster_ids = EXCLUDED.adjuster_ids, bylaws_accepted = EXCLUDED.bylaws_accepted,
             elections = EXCLUDED.elections, report = EXCLUDED.report, audit = EXCLUDED.audit, decisions = EXCLUDED.decisions
           WHERE state_grant_meeting.status = 'draft'",
    )
    .bind(unit)
    .bind(req.year)
    .bind(req.held_on)
    .bind(&req.present)
    .bind(req.chair_id)
    .bind(req.secretary_id)
    .bind(&req.adjuster_ids)
    .bind(req.bylaws_accepted)
    .bind(serde_json::to_value(&req.elections).unwrap_or_default())
    .bind(req.report.chars().take(5000).collect::<String>())
    .bind(req.audit.chars().take(2000).collect::<String>())
    .bind(req.decisions.chars().take(5000).collect::<String>())
    .bind(user.0.account_id)
    .execute(&state.db)
    .await?
    .rows_affected();
    if done == 0 {
        return Err(ApiError::Conflict("protokollet är justerat och kan inte ändras".into()));
    }
    Ok(Json(annual_meeting(&state, &user, &key, req.year).await?))
}

/// Protokollets text, som hashas vid justeringen och skrivs i PDF:en.
fn protocol_lines(m: &AnnualMeeting) -> Vec<(bool, String)> {
    let name = |id: &Uuid| m.members.iter().find(|p| p.id == *id).map_or_else(|| "–".to_owned(), |p| p.name.clone());
    let opt = |id: &Option<Uuid>| id.as_ref().map_or_else(|| "–".to_owned(), name);
    let mut out = vec![
        (true, format!("Protokoll från årsmöte {} för {}", m.year, m.body_name)),
        (false, format!("Datum: {}", m.held_on)),
        (true, "1. Närvarande".into()),
        (false, m.present.iter().map(name).collect::<Vec<_>>().join(", ")),
        (true, "2. Mötesfunktionärer".into()),
        (false, format!("Ordförande: {}. Sekreterare: {}.", opt(&m.chair_id), opt(&m.secretary_id))),
        (false, format!("Justerare: {}.", m.adjuster_ids.iter().map(name).collect::<Vec<_>>().join(" och "))),
        (true, "3. Stadgar".into()),
        (
            false,
            if m.bylaws_accepted {
                "Årsmötet antog stadgan (exempel, version 2026).".into()
            } else {
                "Stadgan antogs inte.".into()
            },
        ),
        (true, "4. Val".into()),
    ];
    for (key, label) in [("leader", "Ordförande (patrulledare)"), ("vice", "Vice ordförande"), ("auditor", "Revisor")]
    {
        out.push((false, format!("{label}: {}", m.elections.get(key).map_or_else(|| "–".to_owned(), name))));
    }
    out.extend([
        (true, "5. Verksamhetsredovisning".into()),
        (false, m.report.clone()),
        (true, "6. Revisionsberättelse".into()),
        (false, m.audit.clone()),
        (true, "7. Övriga beslut".into()),
        (false, if m.decisions.trim().is_empty() { "Inga.".into() } else { m.decisions.clone() }),
    ]);
    out
}

fn protocol_hash(m: &AnnualMeeting) -> Vec<u8> {
    let text: String = protocol_lines(m).into_iter().map(|(_, l)| l + "\n").collect();
    Sha256::digest(text.as_bytes()).to_vec()
}

/// Justerar protokollet med ScoutID: ansvarig ledare (och justerarna på ledarens telefon). Kräver
/// färsk inloggning. Protokollets hash sparas, och därefter kan det inte ändras.
#[utoipa::path(post, path = "/v1/bodies/{id}/annual-meeting/sign", tag = "state_grant",
    params(("id" = String, Path, description = "Avdelningens eller patrullens id eller nyckel")),
    request_body = YearBody,
    responses((status = 200, body = AnnualMeeting), (status = 400, body = crate::error::Problem), (status = 401, body = crate::error::Problem)))]
pub async fn sign_annual_meeting(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(key): Path<String>,
    Json(req): Json<YearBody>,
) -> ApiResult<Json<AnnualMeeting>> {
    let m = annual_meeting(&state, &user, &key, req.year).await?;
    let (_, _, path, _) = load_unit(&state, &user, &key).await?;
    if !user.0.can(MEETING, &path) {
        return Err(ApiError::Forbidden);
    }
    if !user.0.has_recent_auth() {
        return Err(ApiError::StepUpRequired);
    }
    let id = m.id.ok_or_else(|| ApiError::BadRequest("spara årsmötet först".into()))?;
    if m.status == "signed" {
        return Err(ApiError::Conflict("protokollet är redan justerat".into()));
    }
    let mut problems = Vec::new();
    if m.present.is_empty() {
        problems.push("närvaro");
    }
    if m.chair_id.is_none() || m.secretary_id.is_none() || m.adjuster_ids.is_empty() {
        problems.push("mötesfunktionärer");
    }
    if !m.bylaws_accepted {
        problems.push("stadgar");
    }
    if !m.elections.contains_key("leader") {
        problems.push("val av ordförande");
    }
    if !problems.is_empty() {
        return Err(ApiError::BadRequest(format!("saknas: {}", problems.join(", "))));
    }
    let hash = protocol_hash(&m);
    let mut tx = state.db.begin().await?;
    sqlx::query("UPDATE state_grant_meeting SET status = 'signed', protocol_sha256 = $2 WHERE id = $1")
        .bind(id)
        .bind(&hash)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO state_grant_signature (meeting_id, account_id, name, role, auth_level, protocol_sha256)
         VALUES ($1, $2, $3, 'Ansvarig ledare (justerarna justerade på ledarens telefon)', $4, $5)",
    )
    .bind(id)
    .bind(user.0.account_id)
    .bind(&user.0.display_name)
    .bind(&user.0.auth_level)
    .bind(&hash)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    audit(
        &state.db,
        user.0.account_id,
        "state_grant.sign",
        "body",
        m.body_id,
        serde_json::json!({ "meeting": id, "hash": hex::encode(&hash) }),
    )
    .await;
    Ok(Json(annual_meeting(&state, &user, &key, req.year).await?))
}

/// Protokollet som PDF.
#[utoipa::path(get, path = "/v1/bodies/{id}/annual-meeting/protocol", tag = "state_grant",
    params(("id" = String, Path, description = "Avdelningens eller patrullens id eller nyckel"), YearQuery),
    responses((status = 200, description = "PDF", content_type = "application/pdf"), (status = 404, body = crate::error::Problem)))]
pub async fn protocol_pdf(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(key): Path<String>,
    Query(q): Query<YearQuery>,
) -> ApiResult<Response> {
    let m = annual_meeting(&state, &user, &key, year_or_current(q.year)).await?;
    if m.id.is_none() {
        return Err(ApiError::NotFound);
    }
    let mut p = Page::default();
    let mut y = 22.0;
    for (bold, line) in protocol_lines(&m) {
        let size = if y < 25.0 {
            14.0
        } else if bold {
            11.0
        } else {
            10.0
        };
        for chunk in wrap(&line, if bold { 80 } else { 95 }) {
            p.text(20.0, y, size, bold, &chunk);
            y += if bold { 7.0 } else { 5.5 };
        }
        if bold {
            y += 0.5;
        } else {
            y += 3.0;
        }
    }
    y += 6.0;
    p.line(20.0, y, 190.0, y);
    y += 6.0;
    if m.signatures.is_empty() {
        p.text(20.0, y, 10.0, true, "Utkast – inte justerat.");
    }
    for s in &m.signatures {
        p.text(
            20.0,
            y,
            10.0,
            true,
            &format!("Justerat med ScoutID {} av {}", s.signed_at.format("%Y-%m-%d %H:%M"), s.name),
        );
        p.text(20.0, y + 5.0, 8.0, false, &format!("{} · inloggningsnivå {}", s.role, s.auth_level));
        p.text(20.0, y + 10.0, 7.0, false, &format!("SHA-256: {}", s.hash));
        y += 16.0;
    }
    let body = p.finish(&format!("Årsmöte {} {}", m.year, m.body_name));
    Ok(([(header::CONTENT_TYPE, HeaderValue::from_static("application/pdf"))], body).into_response())
}

/// Radbrytning på ord.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        if !line.is_empty() && line.chars().count() + word.chars().count() + 1 > width {
            out.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if !line.is_empty() || out.is_empty() {
        out.push(line);
    }
    out
}

/// Schemalagt jobb: ögonblicksbild 31 december för alla kårer där modulen är på.
pub async fn snapshot_job(state: &AppState) -> anyhow::Result<()> {
    let today = Utc::now().date_naive();
    if !(today.month() == 12 && today.day() == 31) {
        return Ok(());
    }
    let groups: Vec<(Uuid, String)> =
        sqlx::query_as("SELECT id, path::text FROM body WHERE kind = 'group' AND status = 'active'")
            .fetch_all(&state.db)
            .await?;
    for (id, path) in groups {
        if modules::is_active(state, super::ID, &path).await? {
            take_snapshot(&state.db, id, today.year()).await?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_on_words() {
        assert_eq!(wrap("ett två tre fyra", 8), vec!["ett två", "tre fyra"]);
        assert_eq!(wrap("", 10), vec![""]);
    }
}
