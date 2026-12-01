//! Händelser via en transaktionell outbox (docs/06-moduler.md, avsnitt 7, och planen 6.3).
//!
//! En ändring och dess händelse sparas i samma transaktion: antingen blir båda av eller ingen.
//! Samtidigt köas ett jobb per modul som prenumererar på händelsen ([`crate::modules::Manifest::subscribes`]).
//! Jobbkön ([`crate::jobs`]) lämnar sedan över händelsen till modulen, med återförsök vid fel.
//!
//! En händelse innehåller id:n och namn på det som ändrats, aldrig känsliga värden. Den som tar
//! emot händelsen hämtar uppgifterna med sina egna behörigheter.

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::PgConnection;
use uuid::Uuid;

use crate::modules::MODULES;

/// Kärnans händelser. Modulernas egna händelser börjar med modulens id, t.ex. `attendance.recorded`.
pub mod kind {
    /// Någon blir medlem eller tas in från väntelistan. Data: `troop_id`, `patrol_id`.
    pub const MEMBER_JOINED: &str = "member.joined";
    /// Medlemskapet avslutas.
    pub const MEMBER_LEFT: &str = "member.left";
    /// Personen byter avdelning eller patrull. Data: `from_troop_id`, `troop_id`, `patrol_id`.
    pub const PLACEMENT_CHANGED: &str = "placement.changed";
}

/// En händelse som ska skickas.
#[derive(Debug)]
pub struct NewEvent<'a> {
    pub kind: &'a str,
    pub subject_type: &'a str,
    pub subject_id: Uuid,
    /// Enheten som händelsen gäller, t.ex. kåren. Styr vilka moduler som får händelsen och vem som får se den.
    pub body_id: Uuid,
    pub data: serde_json::Value,
    pub actor: Option<Uuid>,
}

/// En sparad händelse, som moduler tar emot.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Event {
    pub id: i64,
    pub kind: String,
    pub subject_type: String,
    pub subject_id: Uuid,
    pub body_id: Option<Uuid>,
    pub body_path: Option<String>,
    pub data: serde_json::Value,
    pub occurred_at: DateTime<Utc>,
}

/// Om en modul prenumererar på händelsen. `member.*` matchar alla händelser som börjar med `member.`.
pub fn matches(pattern: &str, kind: &str) -> bool {
    pattern.strip_suffix('*').map_or(pattern == kind, |prefix| kind.starts_with(prefix))
}

/// Moduler som tar emot händelsen.
pub fn subscribers(kind: &str) -> Vec<&'static str> {
    MODULES
        .iter()
        .map(|m| m.manifest())
        .filter(|m| m.subscribes.iter().any(|p| matches(p, kind)))
        .map(|m| m.id)
        .collect()
}

/// Sparar händelsen och köar ett jobb per modul som prenumererar på den. Körs i samma transaktion
/// som ändringen. Jobben väcks när transaktionen har sparats (`NOTIFY` levereras vid commit).
pub async fn publish(tx: &mut PgConnection, event: NewEvent<'_>) -> sqlx::Result<i64> {
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO event (kind, subject_type, subject_id, body_id, body_path, data, actor_account_id)
         SELECT $1, $2, $3, b.id, b.path, $5, $6 FROM body b WHERE b.id = $4
         RETURNING id",
    )
    .bind(event.kind)
    .bind(event.subject_type)
    .bind(event.subject_id)
    .bind(event.body_id)
    .bind(&event.data)
    .bind(event.actor)
    .fetch_one(&mut *tx)
    .await?;
    let modules = subscribers(event.kind);
    if !modules.is_empty() {
        sqlx::query("INSERT INTO job (module_id, kind, event_id) SELECT m, 'event', $2 FROM unnest($1::text[]) AS m")
            .bind(&modules)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        crate::jobs::notify(tx).await?;
    }
    Ok(id)
}

/// Samma händelse för flera personer, t.ex. vid en massåtgärd.
pub async fn publish_each(
    tx: &mut PgConnection,
    kind: &str,
    persons: &[Uuid],
    body_id: Uuid,
    data: &serde_json::Value,
    actor: Option<Uuid>,
) -> sqlx::Result<()> {
    for &person in persons {
        publish(tx, NewEvent { kind, subject_type: "person", subject_id: person, body_id, data: data.clone(), actor })
            .await?;
    }
    Ok(())
}

pub async fn load(db: &sqlx::PgPool, id: i64) -> sqlx::Result<Option<Event>> {
    sqlx::query_as::<_, Event>(
        "SELECT id, kind, subject_type, subject_id, body_id, body_path::text AS body_path, data, occurred_at
         FROM event WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(db)
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns() {
        assert!(matches("member.joined", "member.joined"));
        assert!(!matches("member.joined", "member.left"));
        assert!(matches("member.*", "member.left"));
        assert!(!matches("member.*", "placement.changed"));
    }

    #[test]
    fn subscriptions_name_area_and_event() {
        for m in MODULES {
            let m = m.manifest();
            for p in m.subscribes {
                assert!(p.contains('.'), "{}: {p} ska ha formen område.händelse", m.id);
            }
        }
    }
}
