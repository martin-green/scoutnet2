//! Kärnans tjänster för moduler (docs/06-moduler.md, avsnitt 6): moduler ändrar kärnans data
//! här, aldrig direkt i tabellerna. Varje tjänst skriver i den transaktion som modulen använder och
//! skickar en händelse, så att andra moduler och integrationer får veta det.

use chrono::NaiveDate;
use sqlx::PgConnection;
use uuid::Uuid;

use crate::events::{self, NewEvent};

/// Händelser från tjänsterna.
pub mod kind {
    /// En adress är markerad som felaktig. Data: `address_id`, `reason`.
    pub const ADDRESS_INVALIDATED: &str = "address.invalidated";
    /// Markeringen är borttagen. Data: `address_id`.
    pub const ADDRESS_RESTORED: &str = "address.restored";
    /// Medlemskapet är bekräftat för en termin. Data: `term_id`, `source`.
    pub const MEMBERSHIP_CONFIRMED: &str = "membership.confirmed";
}

/// Personens kår (för händelsens enhet).
async fn group_of(conn: &mut PgConnection, person: Uuid) -> sqlx::Result<Option<Uuid>> {
    sqlx::query_scalar("SELECT group_id FROM member_current WHERE id = $1").bind(person).fetch_optional(conn).await
}

/// Markerar en adress som felaktig, t.ex. efter returpost. Svarar med personen om adressen finns.
pub async fn mark_address_invalid(
    conn: &mut PgConnection,
    address_id: Uuid,
    reason: &str,
    on: NaiveDate,
    actor: Option<Uuid>,
) -> sqlx::Result<Option<Uuid>> {
    let person: Option<Uuid> = sqlx::query_scalar(
        "UPDATE person_address SET invalid_since = coalesce(invalid_since, $2), invalid_reason = $3 WHERE id = $1 RETURNING person_id",
    )
    .bind(address_id)
    .bind(on)
    .bind(reason)
    .fetch_optional(&mut *conn)
    .await?;
    if let Some(p) = person
        && let Some(group) = group_of(conn, p).await?
    {
        events::publish(
            conn,
            NewEvent {
                kind: kind::ADDRESS_INVALIDATED,
                subject_type: "person",
                subject_id: p,
                body_id: group,
                data: serde_json::json!({ "address_id": address_id, "reason": reason }),
                actor,
            },
        )
        .await?;
    }
    Ok(person)
}

/// Tar bort markeringen, t.ex. när en returpost ångras eller adressen rättas.
pub async fn restore_address(conn: &mut PgConnection, address_id: Uuid, actor: Option<Uuid>) -> sqlx::Result<()> {
    let person: Option<Uuid> = sqlx::query_scalar(
        "UPDATE person_address SET invalid_since = NULL, invalid_reason = NULL
         WHERE id = $1 AND invalid_since IS NOT NULL RETURNING person_id",
    )
    .bind(address_id)
    .fetch_optional(&mut *conn)
    .await?;
    if let Some(p) = person
        && let Some(group) = group_of(conn, p).await?
    {
        events::publish(
            conn,
            NewEvent {
                kind: kind::ADDRESS_RESTORED,
                subject_type: "person",
                subject_id: p,
                body_id: group,
                data: serde_json::json!({ "address_id": address_id }),
                actor,
            },
        )
        .await?;
    }
    Ok(())
}

/// En terminsavgift som en modul (Fakturering) har debiterat. Visas i medlemslistan och personkortet.
#[derive(Debug)]
pub struct TermFee<'a> {
    pub person: Uuid,
    pub group: Uuid,
    pub term_id: i32,
    pub amount_ore: i32,
    pub fee_group: Option<&'a str>,
    pub due_date: NaiveDate,
    /// Betalningsreferens (OCR).
    pub reference: &'a str,
}

/// Sparar terminsavgiften i kärnan, så att medlemslistans filter och personkortet visar den.
pub async fn record_term_fee(conn: &mut PgConnection, fee: &TermFee<'_>) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO term_fee (person_id, group_id, term_id, amount_ore, fee_group, due_date, kid)
         VALUES ($1, $2, $3, $4, $5, $6, $7)
         ON CONFLICT (person_id, group_id, term_id) DO UPDATE
           SET amount_ore = EXCLUDED.amount_ore, fee_group = EXCLUDED.fee_group, due_date = EXCLUDED.due_date, kid = EXCLUDED.kid",
    )
    .bind(fee.person)
    .bind(fee.group)
    .bind(fee.term_id)
    .bind(fee.amount_ore)
    .bind(fee.fee_group)
    .bind(fee.due_date)
    .bind(fee.reference)
    .execute(conn)
    .await?;
    Ok(())
}

/// Bekräftar medlemskapet för en termin (t.ex. betald avgift) och skickar `membership.confirmed`.
/// Terminsavgiften i kärnan blir betald samma dag. Tål att köras flera gånger.
pub async fn confirm_term(
    conn: &mut PgConnection,
    person: Uuid,
    group: Uuid,
    term_id: i32,
    source: &str,
    on: NaiveDate,
    actor: Option<Uuid>,
) -> sqlx::Result<()> {
    let inserted = sqlx::query(
        "INSERT INTO membership_term (person_id, group_id, term_id, confirmed_on, source) VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT DO NOTHING",
    )
    .bind(person)
    .bind(group)
    .bind(term_id)
    .bind(on)
    .bind(source)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    sqlx::query(
        "UPDATE term_fee SET paid_on = coalesce(paid_on, $4) WHERE person_id = $1 AND group_id = $2 AND term_id = $3",
    )
    .bind(person)
    .bind(group)
    .bind(term_id)
    .bind(on)
    .execute(&mut *conn)
    .await?;
    if inserted > 0 {
        events::publish(
            conn,
            NewEvent {
                kind: kind::MEMBERSHIP_CONFIRMED,
                subject_type: "person",
                subject_id: person,
                body_id: group,
                data: serde_json::json!({ "term_id": term_id, "source": source }),
                actor,
            },
        )
        .await?;
    }
    Ok(())
}
