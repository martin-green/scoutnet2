//! Närvaros publika gränssnitt för andra moduler (docs/06-moduler.md, avsnitt 6): andra moduler
//! läser möten och närvaro här, inte direkt i Närvaros tabeller.

use chrono::NaiveDate;
use serde::Serialize;
use utoipa::ToSchema;
use uuid::Uuid;

/// Ett möte, så som andra moduler ser det.
#[derive(Debug, Clone, Serialize, ToSchema, sqlx::FromRow)]
pub struct MeetingBrief {
    pub id: Uuid,
    pub troop_id: Uuid,
    /// Lokalt datum (Europe/Stockholm).
    pub date: NaiveDate,
    /// Lokal starttid `HH:MM`.
    pub time: String,
    pub name: String,
    /// `meeting`, `hike`, `camp`, `activity`.
    pub kind: String,
    pub is_past: bool,
    /// Antal närvarande scouter (inte ledare).
    pub present: i64,
}

const SELECT: &str = "SELECT m.id, m.troop_id, (m.starts_at AT TIME ZONE 'Europe/Stockholm')::date AS date,
        to_char(m.starts_at AT TIME ZONE 'Europe/Stockholm', 'HH24:MI') AS time, m.name, m.kind,
        m.starts_at < now() AS is_past,
        (SELECT count(*) FROM attendance a WHERE a.meeting_id = m.id AND a.status = 'present' AND NOT a.is_leader) AS present
 FROM meeting m";

/// Ett möte med avdelningens sökväg i trädet.
pub async fn meeting(db: &sqlx::PgPool, id: Uuid) -> sqlx::Result<Option<(MeetingBrief, String)>> {
    let Some(info) = sqlx::query_as::<_, MeetingBrief>(sqlx::AssertSqlSafe(format!("{SELECT} WHERE m.id = $1")))
        .bind(id)
        .fetch_optional(db)
        .await?
    else {
        return Ok(None);
    };
    let path: String =
        sqlx::query_scalar("SELECT path::text FROM body WHERE id = $1").bind(info.troop_id).fetch_one(db).await?;
    Ok(Some((info, path)))
}

/// Avdelningens möten mellan två datum (lokal tid), i tidsordning.
pub async fn troop_meetings(
    db: &sqlx::PgPool,
    troop_id: Uuid,
    from: NaiveDate,
    to: NaiveDate,
) -> sqlx::Result<Vec<MeetingBrief>> {
    sqlx::query_as::<_, MeetingBrief>(sqlx::AssertSqlSafe(format!(
        "{SELECT} WHERE m.troop_id = $1 AND (m.starts_at AT TIME ZONE 'Europe/Stockholm')::date BETWEEN $2 AND $3
         ORDER BY m.starts_at"
    )))
    .bind(troop_id)
    .bind(from)
    .bind(to)
    .fetch_all(db)
    .await
}

/// Scouter (inte ledare) som var närvarande på mötet.
pub async fn present_scouts(db: &sqlx::PgPool, meeting_id: Uuid) -> sqlx::Result<Vec<Uuid>> {
    sqlx::query_scalar(
        "SELECT person_id FROM attendance WHERE meeting_id = $1 AND status = 'present' AND NOT is_leader",
    )
    .bind(meeting_id)
    .fetch_all(db)
    .await
}
