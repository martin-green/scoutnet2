//! Kartor, avprickningar och märken i databasen.

use std::collections::HashSet;

use sqlx::PgConnection;
use uuid::Uuid;

use super::rules::{Badge, PathDto, ProgramMap, Step};
use crate::{
    AppState,
    events::{self, NewEvent},
    modules::attendance,
};

#[derive(Debug, sqlx::FromRow)]
struct MapRow {
    id: Uuid,
    key: String,
    name: String,
    description: String,
    troop_types: Vec<String>,
    width: i32,
    height: i32,
    background_svg: String,
}

async fn load(db: &sqlx::PgPool, row: MapRow) -> sqlx::Result<ProgramMap> {
    let (badges, steps, paths) = tokio::try_join!(
        sqlx::query_as::<_, Badge>(
            "SELECT b.id, b.key, b.name, b.description, b.color,
                    coalesce(b.required, (SELECT count(*) FROM program_step s WHERE s.badge_id = b.id))::int AS required,
                    (SELECT count(*) FROM program_step s WHERE s.badge_id = b.id)::int AS step_count
             FROM program_badge b WHERE b.map_id = $1 ORDER BY b.key",
        )
        .bind(row.id)
        .fetch_all(db),
        sqlx::query_as::<_, Step>(
            "SELECT id, key, name, description, badge_id, x, y, completion FROM program_step WHERE map_id = $1 ORDER BY key",
        )
        .bind(row.id)
        .fetch_all(db),
        sqlx::query_as::<_, PathDto>(
            "SELECT p.from_step AS \"from\", p.to_step AS \"to\" FROM program_path p JOIN program_step s ON s.id = p.from_step
             WHERE s.map_id = $1",
        )
        .bind(row.id)
        .fetch_all(db),
    )?;
    Ok(ProgramMap {
        id: row.id,
        key: row.key,
        name: row.name,
        description: row.description,
        troop_types: row.troop_types,
        width: row.width,
        height: row.height,
        background_svg: row.background_svg,
        badges,
        steps,
        paths,
    })
}

const MAP_SELECT: &str =
    "SELECT id, key, name, description, troop_types, width, height, background_svg FROM program_map";

/// Kartan för en gren (avdelningstyp), om det finns en.
pub async fn map_for_troop_type(db: &sqlx::PgPool, troop_type: Option<&str>) -> sqlx::Result<Option<ProgramMap>> {
    let Some(tt) = troop_type else { return Ok(None) };
    let row = sqlx::query_as::<_, MapRow>(sqlx::AssertSqlSafe(format!(
        "{MAP_SELECT} WHERE $1 = ANY(troop_types) ORDER BY key LIMIT 1"
    )))
    .bind(tt)
    .fetch_optional(db)
    .await?;
    match row {
        Some(row) => Ok(Some(load(db, row).await?)),
        None => Ok(None),
    }
}

/// Kartan för en avdelning (efter dess gren).
pub async fn map_for_troop(db: &sqlx::PgPool, troop_id: Uuid) -> sqlx::Result<Option<ProgramMap>> {
    let tt: Option<String> = sqlx::query_scalar("SELECT troop_type FROM body WHERE id = $1")
        .bind(troop_id)
        .fetch_optional(db)
        .await?
        .flatten();
    map_for_troop_type(db, tt.as_deref()).await
}

/// En avprickning för en person.
#[derive(Debug, Clone, serde::Serialize, utoipa::ToSchema, sqlx::FromRow)]
pub struct Progress {
    pub person_id: Uuid,
    pub step_id: Uuid,
    /// `done` eller `pending`.
    pub status: String,
    /// `attendance`, `leader` eller `scout`.
    pub source: String,
    pub meeting_id: Option<Uuid>,
    pub recorded_at: chrono::DateTime<chrono::Utc>,
}

/// Avprickningar på kartan för personerna, i tidsordning.
pub async fn progress(db: &sqlx::PgPool, map: &ProgramMap, persons: &[Uuid]) -> sqlx::Result<Vec<Progress>> {
    let steps: Vec<Uuid> = map.steps.iter().map(|s| s.id).collect();
    sqlx::query_as::<_, Progress>(
        "SELECT person_id, step_id, status, source, meeting_id, recorded_at FROM program_progress
         WHERE person_id = ANY($1) AND step_id = ANY($2) ORDER BY coalesce(approved_at, recorded_at), step_id",
    )
    .bind(persons)
    .bind(&steps)
    .fetch_all(db)
    .await
}

pub fn done_set(progress: &[Progress], person: Uuid) -> HashSet<Uuid> {
    progress.iter().filter(|p| p.person_id == person && p.status == "done").map(|p| p.step_id).collect()
}

/// Räknar om tagna märken för personerna och skickar `program.badge_earned` för nya.
/// Ett märke som inte längre uppfylls (efter ångra) tas bort.
pub async fn refresh_badges(
    tx: &mut PgConnection,
    persons: &[Uuid],
    body_id: Uuid,
    actor: Option<Uuid>,
) -> sqlx::Result<()> {
    const COUNTS: &str = "WITH counts AS (
             SELECT p.person_id, s.badge_id, count(*) AS n FROM program_progress p JOIN program_step s ON s.id = p.step_id
             WHERE p.person_id = ANY($1) AND p.status = 'done' AND s.badge_id IS NOT NULL GROUP BY 1, 2),
         need AS (
             SELECT b.id, coalesce(b.required, (SELECT count(*) FROM program_step s WHERE s.badge_id = b.id)) AS req
             FROM program_badge b)";
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "{COUNTS}
         DELETE FROM program_badge_earned e WHERE e.person_id = ANY($1) AND NOT EXISTS (
             SELECT 1 FROM counts c JOIN need ON need.id = c.badge_id
             WHERE c.person_id = e.person_id AND c.badge_id = e.badge_id AND c.n >= need.req)"
    )))
    .bind(persons)
    .execute(&mut *tx)
    .await?;
    let earned: Vec<(Uuid, Uuid)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{COUNTS}
         INSERT INTO program_badge_earned (person_id, badge_id)
         SELECT c.person_id, c.badge_id FROM counts c JOIN need ON need.id = c.badge_id WHERE c.n >= need.req
         ON CONFLICT DO NOTHING RETURNING person_id, badge_id"
    )))
    .bind(persons)
    .fetch_all(&mut *tx)
    .await?;
    for (person, badge) in earned {
        events::publish(
            tx,
            NewEvent {
                kind: super::EVENT_BADGE_EARNED,
                subject_type: "person",
                subject_id: person,
                body_id,
                data: serde_json::json!({ "badge_id": badge }),
                actor,
            },
        )
        .await?;
    }
    Ok(())
}

/// Skickar `program.step_completed` för steg som just blev klara.
pub async fn publish_completed(
    tx: &mut PgConnection,
    completed: &[(Uuid, Uuid)],
    body_id: Uuid,
    actor: Option<Uuid>,
) -> sqlx::Result<()> {
    for (person, step) in completed {
        events::publish(
            tx,
            NewEvent {
                kind: super::EVENT_STEP_COMPLETED,
                subject_type: "person",
                subject_id: *person,
                body_id,
                data: serde_json::json!({ "step_id": step }),
                actor,
            },
        )
        .await?;
    }
    Ok(())
}

/// Stämmer av avprickningarna från ett möte mot närvaron: närvarande scouter får mötets steg
/// (klart eller väntar, efter stegets regel), och avprickningar från mötet för den som inte längre
/// är närvarande tas bort om ingen ledare har godkänt dem. Tål att köras flera gånger.
pub async fn sync_meeting(state: &AppState, meeting_id: Uuid) -> anyhow::Result<()> {
    let Some((meeting, _)) = attendance::api::meeting(&state.db, meeting_id).await? else { return Ok(()) };
    let present = attendance::api::present_scouts(&state.db, meeting_id).await?;
    let mut tx = state.db.begin().await?;
    let removed: Vec<Uuid> = sqlx::query_scalar(
        "DELETE FROM program_progress
         WHERE meeting_id = $1 AND source = 'attendance' AND approved_by IS NULL
           AND (NOT (person_id = ANY($2))
                OR step_id NOT IN (SELECT step_id FROM program_meeting_step WHERE meeting_id = $1))
         RETURNING person_id",
    )
    .bind(meeting_id)
    .bind(&present)
    .fetch_all(&mut *tx)
    .await?;
    let added: Vec<(Uuid, Uuid, String)> = sqlx::query_as(
        "INSERT INTO program_progress (person_id, step_id, status, source, meeting_id, recorded_at)
         SELECT p, ms.step_id, CASE s.completion WHEN 'attendance' THEN 'done' ELSE 'pending' END, 'attendance', $1, now()
         FROM unnest($2::uuid[]) AS p
         CROSS JOIN program_meeting_step ms JOIN program_step s ON s.id = ms.step_id
         WHERE ms.meeting_id = $1
         ON CONFLICT (person_id, step_id) DO NOTHING
         RETURNING person_id, step_id, status",
    )
    .bind(meeting_id)
    .bind(&present)
    .fetch_all(&mut *tx)
    .await?;
    let completed: Vec<(Uuid, Uuid)> =
        added.iter().filter(|(_, _, st)| st == "done").map(|(p, s, _)| (*p, *s)).collect();
    publish_completed(&mut tx, &completed, meeting.troop_id, None).await?;
    let mut touched: Vec<Uuid> = removed.into_iter().chain(added.into_iter().map(|a| a.0)).collect();
    touched.sort_unstable();
    touched.dedup();
    if !touched.is_empty() {
        refresh_badges(&mut tx, &touched, meeting.troop_id, None).await?;
    }
    tx.commit().await?;
    Ok(())
}
