//! Fliken Närvaro i personkortet och på Min profil (utbyggnadspunkt i kärnan: flikar i personkortet).
//!
//! Kärnan visar fliken när modulen är på för personens enhet och den inloggade har [`super::READ`]
//! där, eller är personen själv. Anropet spärras av kärnan när modulen är av.

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    routing::get,
};
use chrono::NaiveDate;
use serde::Serialize;
use utoipa::ToSchema;
use uuid::Uuid;

use super::{TermQuery, parse_term};
use crate::{
    AppState,
    auth::CurrentUser,
    authz::Permission,
    error::{ApiError, ApiResult},
    modules::person_path,
    routes::BodyRef,
};

#[derive(Debug, Serialize, ToSchema)]
pub struct PersonAttendance {
    /// Terminen, t.ex. `HT 2026`.
    pub term: String,
    /// Termins-id för föregående och nästa termin (för bläddring).
    pub previous_term: i32,
    pub next_term: i32,
    /// Möten där personen var närvarande.
    pub present: i64,
    /// Möten där närvaron är registrerad för personen.
    pub recorded: i64,
    pub meetings: Vec<PersonMeeting>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PersonMeeting {
    pub id: Uuid,
    pub date: NaiveDate,
    /// Lokal starttid `HH:MM`.
    pub time: String,
    pub name: String,
    /// `meeting`, `hike`, `camp`, `activity`.
    pub kind: String,
    pub troop: BodyRef,
    /// `present`, `absent`, `excused` eller `null` (inte registrerad).
    pub status: Option<String>,
    pub is_past: bool,
}

#[derive(Debug, sqlx::FromRow)]
struct Row {
    id: Uuid,
    date: NaiveDate,
    time: String,
    name: String,
    kind: String,
    troop_id: Uuid,
    troop_name: String,
    troop_kind: String,
    troop_number: i32,
    troop_path: String,
    status: Option<String>,
    is_past: bool,
}

/// Personens möten under terminen: i de avdelningar där personen var placerad vid mötet, och
/// möten där närvaron är registrerad för personen. Andra än personen själv ser bara möten i
/// avdelningar där de har behörigheten `attendance_read`.
#[utoipa::path(get, path = "/v1/people/{id}/attendance", tag = "attendance",
    params(("id" = Uuid, Path, description = "Personens id"), TermQuery),
    responses((status = 200, body = PersonAttendance), (status = 403, body = crate::error::Problem), (status = 404, body = crate::error::Problem)))]
pub async fn person_attendance(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
    Query(q): Query<TermQuery>,
) -> ApiResult<Json<PersonAttendance>> {
    let term = parse_term(q.term.as_deref())?;
    let path = person_path(&state.db, id).await?.ok_or(ApiError::NotFound)?;
    let is_self = user.0.person_id == id;
    if !is_self && !user.0.can(Permission::MEMBERS_READ, &path) {
        return Err(ApiError::NotFound);
    }
    if !is_self && !user.0.can(super::READ, &path) {
        return Err(ApiError::Forbidden);
    }
    let rows = sqlx::query_as::<_, Row>(
        "WITH placed AS (
             SELECT DISTINCT t.id AS troop_id, pl.valid
             FROM placement pl JOIN body pb ON pb.id = pl.body_id
             JOIN body t ON t.kind = 'troop' AND pb.path <@ t.path
             WHERE pl.person_id = $1),
         ms AS (
             SELECT m.id FROM meeting m JOIN placed p ON p.troop_id = m.troop_id
             WHERE p.valid @> (m.starts_at AT TIME ZONE 'Europe/Stockholm')::date
             UNION
             SELECT meeting_id FROM attendance WHERE person_id = $1)
         SELECT m.id, (m.starts_at AT TIME ZONE 'Europe/Stockholm')::date AS date,
                to_char(m.starts_at AT TIME ZONE 'Europe/Stockholm', 'HH24:MI') AS time, m.name, m.kind,
                b.id AS troop_id, b.name AS troop_name, b.kind AS troop_kind, b.number AS troop_number,
                b.path::text AS troop_path, a.status, m.starts_at < now() AS is_past
         FROM ms JOIN meeting m ON m.id = ms.id JOIN body b ON b.id = m.troop_id
         LEFT JOIN attendance a ON a.meeting_id = m.id AND a.person_id = $1
         WHERE (m.starts_at AT TIME ZONE 'Europe/Stockholm')::date BETWEEN $2 AND $3
         ORDER BY m.starts_at",
    )
    .bind(id)
    .bind(term.start())
    .bind(term.end())
    .fetch_all(&state.db)
    .await?;

    let meetings: Vec<PersonMeeting> = rows
        .into_iter()
        .filter(|r| is_self || user.0.can(super::READ, &r.troop_path))
        .map(|r| PersonMeeting {
            id: r.id,
            date: r.date,
            time: r.time,
            name: r.name,
            kind: r.kind,
            troop: BodyRef { id: r.troop_id, name: r.troop_name, kind: r.troop_kind, number: r.troop_number },
            status: r.status,
            is_past: r.is_past,
        })
        .collect();
    let count = |f: fn(&PersonMeeting) -> bool| i64::try_from(meetings.iter().filter(|m| f(m)).count()).unwrap_or(0);
    Ok(Json(PersonAttendance {
        term: term.to_string(),
        previous_term: term.previous().id(),
        next_term: term.next().id(),
        present: count(|m| m.status.as_deref() == Some("present")),
        recorded: count(|m| m.status.is_some()),
        meetings,
    }))
}

pub fn router() -> Router<AppState> {
    Router::new().route("/v1/people/{id}/attendance", get(person_attendance))
}
