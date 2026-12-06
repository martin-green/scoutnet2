//! Betalningar från BgMax och returpost (docs/moduler/fakturering.md, avsnitt 9 och 10).

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use chrono::{NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use utoipa::ToSchema;
use uuid::Uuid;

use super::{RUNS, bgmax, codes, runs::load_group};
use crate::{
    AppState,
    auth::CurrentUser,
    error::{ApiError, ApiResult},
    events::{self, NewEvent},
    routes::audit,
    services,
};

/// Händelse när en faktura är betald. Data: `term_id`, `amount_ore`.
pub const EVENT_INVOICE_PAID: &str = "invoice.paid";

/// Kräver att den inloggade får hantera omgångar någonstans (kansliet).
fn require_runs(user: &CurrentUser) -> ApiResult<Vec<String>> {
    let roots = user.0.roots_for(RUNS);
    if roots.is_empty() { Err(ApiError::Forbidden) } else { Ok(roots) }
}

// ---------------------------------------------------------------------------------------------
// BgMax

#[derive(Debug, Deserialize, ToSchema)]
pub struct ImportBgMax {
    pub filename: String,
    /// Filens innehåll som text.
    pub content: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ImportedPayment {
    pub reference: String,
    pub amount_ore: i64,
    pub payer: String,
    /// `bankgiro` eller `fritidskortet`.
    pub source: String,
    /// `matched` eller `deviation`.
    pub status: String,
    pub member: Option<String>,
    /// T.ex. "Delbetalning, 50 kr kvar" eller "Okänd OCR".
    pub note: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ImportResult {
    pub file_id: Uuid,
    pub payments: usize,
    pub matched: usize,
    pub deviations: usize,
    /// Fakturor som blev helt betalda.
    pub paid_invoices: usize,
    pub total_ore: i64,
    pub rows: Vec<ImportedPayment>,
}

#[derive(Debug, sqlx::FromRow)]
struct Target {
    id: Uuid,
    person_id: Uuid,
    group_id: Uuid,
    group_path: String,
    term_id: i32,
    amount_ore: i32,
    paid_ore: i32,
    status: String,
    member: String,
}

/// Läser in en BgMax-fil: betalningar med känd OCR knyts till fakturan (delbetalningar summeras),
/// och fakturan blir betald när summan räcker. Övriga blir avvikelser. Kräver `billing_runs`.
#[expect(clippy::too_many_lines, reason = "matchningen i en transaktion, linjär kod")]
#[utoipa::path(post, path = "/v1/billing/bgmax", tag = "billing",
    request_body = ImportBgMax,
    responses((status = 201, body = ImportResult), (status = 400, body = crate::error::Problem), (status = 403, body = crate::error::Problem),
        (status = 409, description = "Filen är redan inläst", body = crate::error::Problem)))]
pub async fn import_bgmax(
    State(state): State<AppState>,
    user: CurrentUser,
    Json(req): Json<ImportBgMax>,
) -> ApiResult<(StatusCode, Json<ImportResult>)> {
    require_runs(&user)?;
    let file = bgmax::parse(&req.content).map_err(ApiError::BadRequest)?;
    let hash = Sha256::digest(req.content.as_bytes()).to_vec();
    let actor = Some(user.0.account_id);
    let mut tx = state.db.begin().await?;
    let total: i64 = file.payments.iter().map(|p| p.amount_ore).sum();
    let file_id: Uuid = sqlx::query_scalar(
        "INSERT INTO bgmax_file (filename, sha256, imported_by, payments, matched, deviations, total_ore)
         VALUES ($1, $2, $3, $4, 0, 0, $5) ON CONFLICT (sha256) DO NOTHING RETURNING id",
    )
    .bind(req.filename.chars().take(120).collect::<String>())
    .bind(&hash)
    .bind(user.0.account_id)
    .bind(i32::try_from(file.payments.len()).unwrap_or(i32::MAX))
    .bind(total)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| ApiError::Conflict("filen är redan inläst".into()))?;
    let mut rows = Vec::new();
    let mut paid_invoices = 0;
    for p in &file.payments {
        let source = if p.is_fritidskortet() { "fritidskortet" } else { "bankgiro" };
        let target: Option<Target> = sqlx::query_as(
            "SELECT i.id, i.person_id, i.group_id, g.path::text AS group_path, i.term_id, i.amount_ore, i.paid_ore, i.status,
                    pe.first_name || ' ' || pe.last_name AS member
             FROM invoice i JOIN body g ON g.id = i.group_id JOIN person pe ON pe.id = i.person_id
             WHERE i.ocr = $1 FOR UPDATE OF i",
        )
        .bind(&p.reference)
        .fetch_optional(&mut *tx)
        .await?;
        let target = target.filter(|t| user.0.can(RUNS, &t.group_path) && t.status != "credited");
        let (status, note, member) = match &target {
            None => (
                "deviation",
                Some(if codes::ocr_valid(&p.reference) { "Okänd OCR" } else { "Felaktig OCR" }.to_owned()),
                None,
            ),
            Some(t) => {
                let paid = i64::from(t.paid_ore) + p.amount_ore;
                let note = if t.status == "paid" {
                    Some("Fakturan var redan betald: överbetalning".to_owned())
                } else if paid < i64::from(t.amount_ore) {
                    Some(format!("Delbetalning, {} kr kvar", (i64::from(t.amount_ore) - paid) / 100))
                } else if paid > i64::from(t.amount_ore) {
                    Some(format!("Överbetalning med {} kr", (paid - i64::from(t.amount_ore)) / 100))
                } else {
                    None
                };
                ("matched", note, Some(t.member.clone()))
            }
        };
        sqlx::query(
            "INSERT INTO payment (invoice_id, reference, amount_ore, paid_on, source, payer, bgmax_file_id, serial, status, note)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
        )
        .bind(target.as_ref().map(|t| t.id))
        .bind(&p.reference)
        .bind(p.amount_ore)
        .bind(p.paid_on)
        .bind(source)
        .bind(&p.payer)
        .bind(file_id)
        .bind(&p.serial)
        .bind(status)
        .bind(&note)
        .execute(&mut *tx)
        .await?;
        if let Some(t) = &target {
            let became_paid: Option<NaiveDate> = sqlx::query_scalar(
                "UPDATE invoice SET paid_ore = paid_ore + $2,
                        status = CASE WHEN status = 'open' AND paid_ore + $2 >= amount_ore THEN 'paid' ELSE status END,
                        paid_on = CASE WHEN status = 'open' AND paid_ore + $2 >= amount_ore THEN $3 ELSE paid_on END
                 WHERE id = $1 RETURNING CASE WHEN status = 'paid' AND paid_on = $3 AND $4 = 'open' THEN paid_on END",
            )
            .bind(t.id)
            .bind(i32::try_from(p.amount_ore).unwrap_or(i32::MAX))
            .bind(p.paid_on)
            .bind(&t.status)
            .fetch_one(&mut *tx)
            .await?;
            if let Some(on) = became_paid {
                paid_invoices += 1;
                services::confirm_term(&mut tx, t.person_id, t.group_id, t.term_id, "payment", on, actor).await?;
                events::publish(
                    &mut tx,
                    NewEvent {
                        kind: EVENT_INVOICE_PAID,
                        subject_type: "person",
                        subject_id: t.person_id,
                        body_id: t.group_id,
                        data: serde_json::json!({ "term_id": t.term_id, "amount_ore": t.amount_ore }),
                        actor,
                    },
                )
                .await?;
            }
        }
        rows.push(ImportedPayment {
            reference: p.reference.clone(),
            amount_ore: p.amount_ore,
            payer: p.payer.clone(),
            source: source.into(),
            status: status.into(),
            member,
            note,
        });
    }
    let matched = rows.iter().filter(|r| r.status == "matched").count();
    let deviations = rows.len() - matched;
    sqlx::query("UPDATE bgmax_file SET matched = $2, deviations = $3 WHERE id = $1")
        .bind(file_id)
        .bind(i32::try_from(matched).unwrap_or(i32::MAX))
        .bind(i32::try_from(deviations).unwrap_or(i32::MAX))
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    audit(
        &state.db,
        user.0.account_id,
        "billing.bgmax",
        "bgmax_file",
        file_id,
        serde_json::json!({ "payments": rows.len(), "matched": matched, "deviations": deviations }),
    )
    .await;
    Ok((
        StatusCode::CREATED,
        Json(ImportResult {
            file_id,
            payments: rows.len(),
            matched,
            deviations,
            paid_invoices,
            total_ore: total,
            rows,
        }),
    ))
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DemoFile {
    pub filename: String,
    pub content: String,
}

/// En BgMax-exempelfil för kårens öppna fakturor (för demon): de flesta betalar hela beloppet, en
/// vårdnadshavare betalar 550 kr med Fritidskortet och resten själv, och en betalning har okänd OCR.
#[utoipa::path(post, path = "/v1/bodies/{id}/billing/demo-bgmax", tag = "billing",
    params(("id" = String, Path, description = "Kårens id eller nyckel")),
    responses((status = 200, body = DemoFile), (status = 403, body = crate::error::Problem)))]
pub async fn demo_bgmax(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(key): Path<String>,
) -> ApiResult<Json<DemoFile>> {
    let (group_id, _) = load_group(&state, &user, &key, RUNS).await?;
    let open: Vec<(String, i32, i32, String, bool)> = sqlx::query_as(
        "SELECT i.ocr, i.amount_ore, i.paid_ore, i.payer_name, p.birth_date > current_date - interval '17 years' AS child
         FROM invoice i JOIN person p ON p.id = i.person_id
         WHERE i.group_id = $1 AND i.status = 'open' ORDER BY i.ocr",
    )
    .bind(group_id)
    .fetch_all(&state.db)
    .await?;
    if open.is_empty() {
        return Err(ApiError::BadRequest("kåren har inga obetalda fakturor".into()));
    }
    let mut payments = Vec::new();
    let mut fritid_done = false;
    for (i, (ocr, amount, paid, payer, child)) in open.iter().enumerate() {
        let left = i64::from(amount - paid);
        if !fritid_done && *child && left > 55_000 {
            payments.push((
                ocr.clone(),
                55_000,
                bgmax::FRITIDSKORTET_NAME.to_owned(),
                bgmax::FRITIDSKORTET_BANKGIRO.to_owned(),
            ));
            payments.push((ocr.clone(), left - 55_000, payer.clone(), "0005550001".to_owned()));
            fritid_done = true;
        } else if i % 5 != 3 {
            payments.push((ocr.clone(), left, payer.clone(), "0005550001".to_owned()));
        }
    }
    payments.push((codes::ocr(20270, 999_999), 30_000, "Okänd betalare".into(), "0005550002".into()));
    let today = Utc::now().date_naive();
    Ok(Json(DemoFile {
        filename: format!("BGMAX-{}.txt", today.format("%Y%m%d")),
        content: bgmax::generate("1234567", today, &payments),
    }))
}

// ---------------------------------------------------------------------------------------------
// Returpost

#[derive(Debug, Deserialize, ToSchema)]
pub struct ScanReturn {
    /// Returkoden (`SN2R:…`), betal-QR:ens innehåll eller OCR-numret.
    pub code: String,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct ReturnScan {
    pub id: Uuid,
    pub invoice_id: Uuid,
    pub member: String,
    pub payer_name: String,
    pub group_name: String,
    pub address_text: String,
    pub scanned_at: chrono::DateTime<Utc>,
    /// Brevet var redan registrerat som returpost.
    #[sqlx(default)]
    pub already: bool,
}

const SCAN_SELECT: &str = "SELECT r.id, r.invoice_id, p.first_name || ' ' || p.last_name AS member, i.payer_name, g.name AS group_name,
        i.address_text, r.scanned_at, false AS already
 FROM return_mail r JOIN invoice i ON i.id = r.invoice_id JOIN person p ON p.id = i.person_id JOIN body g ON g.id = i.group_id";

/// Registrerar returpost: fakturan markeras som returnerad och adressen som felaktig i kärnan.
/// Kräver `billing_runs`.
#[utoipa::path(post, path = "/v1/billing/return-mail", tag = "billing",
    request_body = ScanReturn,
    responses((status = 201, body = ReturnScan), (status = 200, description = "Redan registrerad", body = ReturnScan),
        (status = 400, body = crate::error::Problem), (status = 404, body = crate::error::Problem)))]
pub async fn scan_return(
    State(state): State<AppState>,
    user: CurrentUser,
    Json(req): Json<ScanReturn>,
) -> ApiResult<(StatusCode, Json<ReturnScan>)> {
    require_runs(&user)?;
    let scan = codes::parse_scan(&req.code).ok_or_else(|| ApiError::BadRequest("koden känns inte igen".into()))?;
    let (column, value) = match scan {
        codes::Scan::ReturnRef(r) => ("return_ref", r),
        codes::Scan::Ocr(o) => ("ocr", o),
    };
    let found: Option<(Uuid, Option<Uuid>, String)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT i.id, i.address_id, g.path::text FROM invoice i JOIN body g ON g.id = i.group_id WHERE i.{column} = $1"
    )))
    .bind(&value)
    .fetch_optional(&state.db)
    .await?;
    let Some((invoice_id, address_id, _)) = found.filter(|(_, _, path)| user.0.can(RUNS, path)) else {
        return Err(ApiError::NotFound);
    };
    let existing: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM return_mail WHERE invoice_id = $1 AND undone_at IS NULL")
            .bind(invoice_id)
            .fetch_optional(&state.db)
            .await?;
    if let Some(id) = existing {
        let mut row: ReturnScan = sqlx::query_as(sqlx::AssertSqlSafe(format!("{SCAN_SELECT} WHERE r.id = $1")))
            .bind(id)
            .fetch_one(&state.db)
            .await?;
        row.already = true;
        return Ok((StatusCode::OK, Json(row)));
    }
    let mut tx = state.db.begin().await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO return_mail (invoice_id, address_id, scanned_by) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(invoice_id)
    .bind(address_id)
    .bind(user.0.account_id)
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query("UPDATE invoice SET returned_at = now() WHERE id = $1").bind(invoice_id).execute(&mut *tx).await?;
    if let Some(address) = address_id {
        services::mark_address_invalid(&mut tx, address, "returpost", Utc::now().date_naive(), Some(user.0.account_id))
            .await?;
    }
    tx.commit().await?;
    audit(
        &state.db,
        user.0.account_id,
        "billing.return_mail",
        "invoice",
        invoice_id,
        serde_json::json!({ "scan": id }),
    )
    .await;
    let row = sqlx::query_as(sqlx::AssertSqlSafe(format!("{SCAN_SELECT} WHERE r.id = $1")))
        .bind(id)
        .fetch_one(&state.db)
        .await?;
    Ok((StatusCode::CREATED, Json(row)))
}

/// Ångrar en skanning (fel brev). Adressen blir giltig igen om ingen annan returpost gäller den.
#[utoipa::path(delete, path = "/v1/billing/return-mail/{id}", tag = "billing",
    params(("id" = Uuid, Path, description = "Skanningens id")),
    responses((status = 204), (status = 404, body = crate::error::Problem)))]
pub async fn undo_return(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let row: Option<(Uuid, Option<Uuid>, String)> = sqlx::query_as(
        "SELECT r.invoice_id, r.address_id, g.path::text FROM return_mail r JOIN invoice i ON i.id = r.invoice_id
         JOIN body g ON g.id = i.group_id WHERE r.id = $1 AND r.undone_at IS NULL",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await?;
    let Some((invoice_id, address_id, _)) = row.filter(|(_, _, p)| user.0.can(RUNS, p)) else {
        return Err(ApiError::NotFound);
    };
    let mut tx = state.db.begin().await?;
    sqlx::query("UPDATE return_mail SET undone_at = now() WHERE id = $1").bind(id).execute(&mut *tx).await?;
    sqlx::query("UPDATE invoice SET returned_at = NULL WHERE id = $1").bind(invoice_id).execute(&mut *tx).await?;
    if let Some(address) = address_id {
        let others: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM return_mail WHERE address_id = $1 AND undone_at IS NULL)")
                .bind(address)
                .fetch_one(&mut *tx)
                .await?;
        if !others {
            services::restore_address(&mut tx, address, Some(user.0.account_id)).await?;
        }
    }
    tx.commit().await?;
    audit(
        &state.db,
        user.0.account_id,
        "billing.return_mail.undo",
        "invoice",
        invoice_id,
        serde_json::json!({ "scan": id }),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

/// De senaste skanningarna av returpost som den inloggade får se.
#[utoipa::path(get, path = "/v1/billing/return-mail", tag = "billing",
    responses((status = 200, body = [ReturnScan]), (status = 403, body = crate::error::Problem)))]
pub async fn list_returns(State(state): State<AppState>, user: CurrentUser) -> ApiResult<Json<Vec<ReturnScan>>> {
    let roots = require_runs(&user)?;
    Ok(Json(
        sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "{SCAN_SELECT} WHERE r.undone_at IS NULL AND g.path <@ ANY($1::text[]::ltree[]) ORDER BY r.scanned_at DESC LIMIT 30"
        )))
        .bind(&roots)
        .fetch_all(&state.db)
        .await?,
    ))
}
