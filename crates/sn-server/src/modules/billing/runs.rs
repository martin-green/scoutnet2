//! Avgifter som data, förhandsgranskning och omgångar, fakturor och fakturans PDF
//! (docs/moduler/fakturering.md, avsnitt 5–7).

use std::collections::BTreeMap;

use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use chrono::{Datelike, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use sn_domain::{Half, Term};
use utoipa::ToSchema;
use uuid::Uuid;

use super::{FEES, READ, RUNS, codes};
use crate::{
    AppState,
    auth::CurrentUser,
    authz::Permission,
    error::{ApiError, ApiResult},
    modules::attendance::{TermQuery, parse_term},
    pdf::Page,
    routes::{audit, bodies::load_visible_body},
    services::{self, TermFee},
};

/// Betalningsmottagaren på fakturan (påhittade uppgifter i prototypen).
pub const PAYEE: &str = "Scouterna";
pub const PAYEE_ORG_NO: &str = "802000-0000";
pub const PAYEE_BANKGIRO: &str = "123-4567";

/// Förfallodag för terminens ordinarie omgång: 28 februari och 30 september.
pub fn default_due_date(term: Term) -> NaiveDate {
    match term.half() {
        Half::Spring => NaiveDate::from_ymd_opt(term.year(), 2, 28),
        Half::Autumn => NaiveDate::from_ymd_opt(term.year(), 9, 30),
    }
    .unwrap_or_else(|| term.end())
}

pub async fn load_group(
    state: &AppState,
    user: &CurrentUser,
    key: &str,
    perm: Permission,
) -> ApiResult<(Uuid, String)> {
    let (id, kind, path) = load_visible_body(state, user, key, Permission::BODY_READ).await?;
    if kind != "group" {
        return Err(ApiError::BadRequest("fakturering görs per kår".into()));
    }
    if !user.0.can(perm, &path) {
        return Err(ApiError::Forbidden);
    }
    Ok((id, path))
}

// ---------------------------------------------------------------------------------------------
// Avgifter

#[derive(Debug, Clone, Serialize, ToSchema, sqlx::FromRow)]
pub struct Fee {
    pub id: Uuid,
    pub body_id: Uuid,
    pub owner_name: String,
    /// `organisation`, `district` eller `group`.
    pub owner_kind: String,
    pub label: String,
    /// Avgiftsgrupp, t.ex. `Ledare`. Saknas: alla grupper som inte har en egen rad.
    pub fee_group: Option<String>,
    pub amount_ore: i32,
    #[serde(skip)]
    pub level: i32,
    #[serde(skip)]
    pub owner_path: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct FeeRow {
    #[serde(flatten)]
    pub fee: Fee,
    pub can_edit: bool,
}

async fn fees_for(db: &sqlx::PgPool, group_path: &str, term: i32) -> sqlx::Result<Vec<Fee>> {
    sqlx::query_as(
        "SELECT f.id, f.body_id, b.name AS owner_name, b.kind AS owner_kind, f.label, f.fee_group, f.amount_ore,
                nlevel(b.path) AS level, b.path::text AS owner_path
         FROM billing_fee f JOIN body b ON b.id = f.body_id
         WHERE f.term_id = $2 AND b.path @> $1::ltree ORDER BY nlevel(b.path), f.label, f.fee_group NULLS FIRST",
    )
    .bind(group_path)
    .bind(term)
    .fetch_all(db)
    .await
}

/// Avgiftsraderna för en person: per nivå och benämning gäller raden för personens avgiftsgrupp,
/// annars raden utan grupp. Rader på 0 kr tas inte med.
pub fn lines_for<'a>(fees: &'a [Fee], fee_group: Option<&str>) -> Vec<&'a Fee> {
    let mut chosen: BTreeMap<(i32, Uuid, &str), &Fee> = BTreeMap::new();
    for f in fees {
        let k = (f.level, f.body_id, f.label.as_str());
        match (&f.fee_group, fee_group) {
            (Some(g), Some(pg)) if g == pg => {
                chosen.insert(k, f);
            }
            (None, _) => {
                chosen.entry(k).or_insert(f);
            }
            _ => {}
        }
    }
    chosen.into_values().filter(|f| f.amount_ore > 0).collect()
}

/// Avgifterna som gäller kåren en termin (förbundets, distriktets och kårens). Kräver `billing_read`.
#[utoipa::path(get, path = "/v1/bodies/{id}/billing/fees", tag = "billing",
    params(("id" = String, Path, description = "Kårens id eller nyckel"), TermQuery),
    responses((status = 200, body = [FeeRow]), (status = 403, body = crate::error::Problem)))]
pub async fn get_fees(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(key): Path<String>,
    Query(q): Query<TermQuery>,
) -> ApiResult<Json<Vec<FeeRow>>> {
    let (_, path) = load_group(&state, &user, &key, READ).await?;
    let term = term_or_next(q.term.as_deref())?;
    Ok(Json(
        fees_for(&state.db, &path, term.id())
            .await?
            .into_iter()
            .map(|f| FeeRow { can_edit: user.0.can(FEES, &f.owner_path), fee: f })
            .collect(),
    ))
}

/// Standard: nästa termin, som omgången normalt gäller.
fn term_or_next(term: Option<&str>) -> ApiResult<Term> {
    if term.is_some_and(|t| !t.trim().is_empty()) {
        parse_term(term)
    } else {
        Ok(Term::containing(Utc::now().date_naive()).next())
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SetFee {
    /// Termin, t.ex. `VT2027`.
    pub term: String,
    pub label: String,
    pub fee_group: Option<String>,
    pub amount_ore: i32,
}

/// Lägger till eller ändrar en avgift för enheten (förbund, distrikt eller kår). Kräver `billing_fees`.
/// Avgifterna kan inte ändras för en termin där kåren redan har en omgång.
#[utoipa::path(put, path = "/v1/bodies/{id}/billing/fees", tag = "billing",
    params(("id" = String, Path, description = "Enhetens id eller nyckel")),
    request_body = SetFee,
    responses((status = 200, body = Fee), (status = 400, body = crate::error::Problem), (status = 403, body = crate::error::Problem), (status = 409, body = crate::error::Problem)))]
pub async fn put_fee(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(key): Path<String>,
    Json(req): Json<SetFee>,
) -> ApiResult<Json<Fee>> {
    let (id, kind, path) = load_visible_body(&state, &user, &key, Permission::BODY_READ).await?;
    if !matches!(kind.as_str(), "organisation" | "district" | "group") {
        return Err(ApiError::BadRequest("avgifter sätts av förbundet, distrikt och kårer".into()));
    }
    if !user.0.can(FEES, &path) {
        return Err(ApiError::Forbidden);
    }
    let term = parse_term(Some(&req.term))?;
    let label = req.label.trim();
    if label.is_empty() || label.chars().count() > 60 || !(0..=1_000_000).contains(&req.amount_ore) {
        return Err(ApiError::BadRequest("benämning (1–60 tecken) och belopp 0–10 000 kr".into()));
    }
    let locked: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM billing_run r JOIN body g ON g.id = r.group_id WHERE r.term_id = $1 AND g.path <@ $2::ltree)",
    )
    .bind(term.id())
    .bind(&path)
    .fetch_one(&state.db)
    .await?;
    if locked {
        return Err(ApiError::Conflict(format!("det finns redan fakturor för {term}, så avgifterna är låsta")));
    }
    let fee_group = req.fee_group.as_deref().map(str::trim).filter(|g| !g.is_empty());
    let fee_id: Uuid = sqlx::query_scalar(
        "INSERT INTO billing_fee (body_id, term_id, label, fee_group, amount_ore) VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (body_id, term_id, label, fee_group) DO UPDATE SET amount_ore = EXCLUDED.amount_ore RETURNING id",
    )
    .bind(id)
    .bind(term.id())
    .bind(label)
    .bind(fee_group)
    .bind(req.amount_ore)
    .fetch_one(&state.db)
    .await?;
    audit(
        &state.db,
        user.0.account_id,
        "billing.fee",
        "body",
        id,
        serde_json::json!({ "term": term.id(), "label": label, "fee_group": fee_group, "amount_ore": req.amount_ore }),
    )
    .await;
    let fee = sqlx::query_as(
        "SELECT f.id, f.body_id, b.name AS owner_name, b.kind AS owner_kind, f.label, f.fee_group, f.amount_ore,
                nlevel(b.path) AS level, b.path::text AS owner_path
         FROM billing_fee f JOIN body b ON b.id = f.body_id WHERE f.id = $1",
    )
    .bind(fee_id)
    .fetch_one(&state.db)
    .await?;
    Ok(Json(fee))
}

// ---------------------------------------------------------------------------------------------
// Förhandsgranskning och omgång

#[derive(Debug, sqlx::FromRow)]
#[expect(clippy::struct_excessive_bools, reason = "rad från databasen med oberoende flaggor")]
struct Candidate {
    person_id: Uuid,
    first_name: String,
    last_name: String,
    fee_group: Option<String>,
    is_minor: bool,
    email: Option<String>,
    protected_identity: bool,
    delivery: Option<String>,
    guardian_name: Option<String>,
    guardian_email: Option<String>,
    address_id: Option<Uuid>,
    care_of: Option<String>,
    line1: Option<String>,
    postcode: Option<String>,
    city: Option<String>,
    address_invalid: bool,
    already_confirmed: bool,
}

/// En faktura som omgången skulle skapa.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct DraftInvoice {
    pub person_id: Uuid,
    pub name: String,
    pub fee_group: Option<String>,
    pub payer_name: String,
    /// `post`, `email`, `efaktura` eller `kivra`.
    pub channel: String,
    pub address_text: String,
    pub lines: Vec<DraftLine>,
    pub total_ore: i32,
    pub warnings: Vec<String>,
    #[serde(skip)]
    pub address_id: Option<Uuid>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct DraftLine {
    pub owner_id: Uuid,
    pub owner_name: String,
    pub label: String,
    pub amount_ore: i32,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct OwnerTotal {
    pub owner_name: String,
    pub owner_kind: String,
    pub total_ore: i64,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct RunInfo {
    pub id: Uuid,
    pub term_id: i32,
    pub cutoff: NaiveDate,
    pub due_date: NaiveDate,
    pub created_at: chrono::DateTime<Utc>,
    pub invoice_count: i32,
    pub total_ore: i64,
    pub paid: i64,
    pub paid_ore: i64,
    pub returned: i64,
    pub group_name: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RunPreview {
    pub term: String,
    pub cutoff: NaiveDate,
    pub due_date: NaiveDate,
    pub invoices: Vec<DraftInvoice>,
    pub total_ore: i64,
    /// Belopp per nivå: förbundet, distriktet och kåren.
    pub by_owner: Vec<OwnerTotal>,
    /// Antal fakturor per kanal.
    pub by_channel: BTreeMap<String, usize>,
    /// Avgiftsfria (0 kr) som inte får någon faktura.
    pub free: usize,
    /// Redan bekräftade för terminen (t.ex. betalt), som inte får någon faktura.
    pub already_paid: usize,
    /// Omgången, om den redan är skapad.
    pub run: Option<RunInfo>,
}

fn address_text(c: &Candidate) -> String {
    match (&c.line1, &c.postcode, &c.city) {
        (Some(l1), pc, city) => {
            let co = c.care_of.as_ref().map(|co| format!("c/o {co}, ")).unwrap_or_default();
            format!("{co}{l1}, {} {}", pc.as_deref().unwrap_or(""), city.as_deref().unwrap_or("")).trim().to_owned()
        }
        _ => String::new(),
    }
}

async fn drafts(
    state: &AppState,
    group_id: Uuid,
    group_path: &str,
    term: Term,
) -> ApiResult<(Vec<DraftInvoice>, usize, usize)> {
    let fees = fees_for(&state.db, group_path, term.id()).await?;
    let candidates: Vec<Candidate> = sqlx::query_as(
        "SELECT mc.id AS person_id, mc.first_name, mc.last_name, mc.fee_group,
                mc.birth_date > current_date - interval '18 years' AS is_minor, mc.email, mc.protected_identity,
                mc.invoice_delivery_membership AS delivery, g.name AS guardian_name, g.email AS guardian_email,
                a.id AS address_id, a.care_of, a.line1, a.postcode, a.city, a.invalid_since IS NOT NULL AS address_invalid,
                EXISTS (SELECT 1 FROM membership_term t WHERE t.person_id = mc.id AND t.group_id = mc.group_id AND t.term_id = $2)
                    AS already_confirmed
         FROM member_current mc
         LEFT JOIN LATERAL (SELECT name, email FROM guardian WHERE child_id = mc.id ORDER BY position LIMIT 1) g ON true
         LEFT JOIN LATERAL (
             SELECT * FROM person_address pa WHERE pa.person_id = mc.id AND (NOT mc.protected_identity OR pa.address_type = 'postal')
             ORDER BY pa.address_type = 'invoice' DESC, pa.is_primary DESC LIMIT 1) a ON true
         WHERE mc.group_id = $1 AND mc.membership_status = 'active'
         ORDER BY mc.last_name, mc.first_name",
    )
    .bind(group_id)
    .bind(term.id())
    .fetch_all(&state.db)
    .await?;
    let (mut free, mut already) = (0, 0);
    let mut out = Vec::new();
    for c in candidates {
        if c.already_confirmed {
            already += 1;
            continue;
        }
        let lines: Vec<DraftLine> = lines_for(&fees, c.fee_group.as_deref())
            .into_iter()
            .map(|f| DraftLine {
                owner_id: f.body_id,
                owner_name: f.owner_name.clone(),
                label: f.label.clone(),
                amount_ore: f.amount_ore,
            })
            .collect();
        let total: i32 = lines.iter().map(|l| l.amount_ore).sum();
        if total == 0 {
            free += 1;
            continue;
        }
        let mut warnings = Vec::new();
        let (payer_name, email) = if c.is_minor {
            if c.guardian_name.is_none() {
                warnings.push("Barn utan vårdnadshavare. Fakturan ställs till barnet.".to_owned());
            }
            (
                c.guardian_name.clone().unwrap_or_else(|| format!("{} {}", c.first_name, c.last_name)),
                c.guardian_email.clone(),
            )
        } else {
            (format!("{} {}", c.first_name, c.last_name), c.email.clone())
        };
        let addr = address_text(&c);
        let wants = c.delivery.as_deref().unwrap_or("email");
        let mut channel = match wants {
            "efaktura" | "kivra" => wants.to_owned(),
            "post" => "post".to_owned(),
            _ if email.is_some() => "email".to_owned(),
            _ => "post".to_owned(),
        };
        if channel == "post" && (addr.is_empty() || c.address_invalid) {
            if email.is_some() {
                channel = "email".into();
                warnings.push("Adressen är felaktig (returpost). Fakturan skickas med e-post.".into());
            } else {
                warnings.push("Adress saknas eller är felaktig, och e-post saknas.".into());
            }
        }
        if c.protected_identity {
            warnings.push("Skyddad identitet: förmedlingsadressen används.".into());
        }
        out.push(DraftInvoice {
            person_id: c.person_id,
            name: format!("{} {}", c.first_name, c.last_name),
            fee_group: c.fee_group,
            payer_name,
            channel,
            address_text: addr,
            lines,
            total_ore: total,
            warnings,
            address_id: c.address_id,
        });
    }
    Ok((out, free, already))
}

const RUN_SELECT: &str = "SELECT r.id, r.term_id, r.cutoff, r.due_date, r.created_at, r.invoice_count, r.total_ore,
        count(i.id) FILTER (WHERE i.status = 'paid') AS paid, coalesce(sum(i.paid_ore), 0)::int8 AS paid_ore,
        count(i.id) FILTER (WHERE i.returned_at IS NOT NULL) AS returned, g.name AS group_name
 FROM billing_run r JOIN body g ON g.id = r.group_id LEFT JOIN invoice i ON i.run_id = r.id";

async fn run_for(db: &sqlx::PgPool, group_id: Uuid, term: i32) -> sqlx::Result<Option<RunInfo>> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{RUN_SELECT} WHERE r.group_id = $1 AND r.term_id = $2 AND r.kind = 'ordinary' GROUP BY r.id, g.name"
    )))
    .bind(group_id)
    .bind(term)
    .fetch_optional(db)
    .await
}

/// Förhandsgranskning av terminens ordinarie omgång för kåren: fakturor, belopp per nivå och kanal,
/// och varningar. Ändrar inget. Kräver `billing_read`.
#[utoipa::path(get, path = "/v1/bodies/{id}/billing/preview", tag = "billing",
    params(("id" = String, Path, description = "Kårens id eller nyckel"), TermQuery),
    responses((status = 200, body = RunPreview), (status = 403, body = crate::error::Problem)))]
pub async fn preview(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(key): Path<String>,
    Query(q): Query<TermQuery>,
) -> ApiResult<Json<RunPreview>> {
    let (group_id, path) = load_group(&state, &user, &key, READ).await?;
    let term = term_or_next(q.term.as_deref())?;
    let (invoices, free, already_paid) = drafts(&state, group_id, &path, term).await?;
    let mut by_owner: BTreeMap<(String, String), i64> = BTreeMap::new();
    let mut by_channel: BTreeMap<String, usize> = BTreeMap::new();
    for i in &invoices {
        *by_channel.entry(i.channel.clone()).or_default() += 1;
        for l in &i.lines {
            *by_owner.entry((l.owner_name.clone(), String::new())).or_default() += i64::from(l.amount_ore);
        }
    }
    let fees = fees_for(&state.db, &path, term.id()).await?;
    let kind_of =
        |name: &str| fees.iter().find(|f| f.owner_name == name).map(|f| f.owner_kind.clone()).unwrap_or_default();
    Ok(Json(RunPreview {
        term: term.to_string(),
        cutoff: Utc::now().date_naive(),
        due_date: default_due_date(term),
        total_ore: invoices.iter().map(|i| i64::from(i.total_ore)).sum(),
        by_owner: by_owner
            .into_iter()
            .map(|((owner_name, _), total_ore)| OwnerTotal { owner_kind: kind_of(&owner_name), owner_name, total_ore })
            .collect(),
        by_channel,
        free,
        already_paid,
        run: run_for(&state.db, group_id, term.id()).await?,
        invoices,
    }))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateRun {
    /// Termin, t.ex. `VT2027`.
    pub term: String,
}

/// Skapar terminens ordinarie omgång för kåren: fakturor med OCR och returkod, och terminsavgiften
/// i kärnan. Kan bara göras en gång per kår och termin. Kräver `billing_runs` och färsk inloggning.
#[utoipa::path(post, path = "/v1/bodies/{id}/billing/runs", tag = "billing",
    params(("id" = String, Path, description = "Kårens id eller nyckel")),
    request_body = CreateRun,
    responses((status = 201, body = RunInfo), (status = 401, description = "Kräver färsk inloggning", body = crate::error::Problem),
        (status = 403, body = crate::error::Problem), (status = 409, body = crate::error::Problem)))]
pub async fn create_run(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(key): Path<String>,
    Json(req): Json<CreateRun>,
) -> ApiResult<(StatusCode, Json<RunInfo>)> {
    let (group_id, path) = load_group(&state, &user, &key, RUNS).await?;
    if !user.0.has_recent_auth() {
        return Err(ApiError::StepUpRequired);
    }
    let term = parse_term(Some(&req.term))?;
    if run_for(&state.db, group_id, term.id()).await?.is_some() {
        return Err(ApiError::Conflict(format!("omgången för {term} är redan skapad")));
    }
    let (invoices, ..) = drafts(&state, group_id, &path, term).await?;
    if invoices.is_empty() {
        return Err(ApiError::BadRequest("omgången skulle inte ge några fakturor".into()));
    }
    let due = default_due_date(term);
    let today = Utc::now().date_naive();
    let total: i64 = invoices.iter().map(|i| i64::from(i.total_ore)).sum();
    let mut tx = state.db.begin().await?;
    let run_id: Uuid = sqlx::query_scalar(
        "INSERT INTO billing_run (group_id, term_id, cutoff, due_date, created_by, invoice_count, total_ore)
         VALUES ($1, $2, $3, $4, $5, $6, $7) ON CONFLICT (group_id, term_id, kind) DO NOTHING RETURNING id",
    )
    .bind(group_id)
    .bind(term.id())
    .bind(today)
    .bind(due)
    .bind(user.0.account_id)
    .bind(i32::try_from(invoices.len()).unwrap_or(i32::MAX))
    .bind(total)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| ApiError::Conflict("omgången skapades samtidigt av någon annan".into()))?;
    for inv in &invoices {
        let serial: i64 = sqlx::query_scalar("SELECT nextval('invoice_serial_seq')").fetch_one(&mut *tx).await?;
        let ocr = codes::ocr(term.id(), serial);
        let return_ref = codes::return_ref()?;
        let invoice_id: Uuid = sqlx::query_scalar(
            "INSERT INTO invoice (run_id, person_id, group_id, term_id, fee_group, payer_name, address_id, address_text, channel,
                                  amount_ore, due_date, ocr, return_ref)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13) RETURNING id",
        )
        .bind(run_id)
        .bind(inv.person_id)
        .bind(group_id)
        .bind(term.id())
        .bind(&inv.fee_group)
        .bind(&inv.payer_name)
        .bind(inv.address_id)
        .bind(&inv.address_text)
        .bind(&inv.channel)
        .bind(inv.total_ore)
        .bind(due)
        .bind(&ocr)
        .bind(&return_ref)
        .fetch_one(&mut *tx)
        .await?;
        for (pos, l) in inv.lines.iter().enumerate() {
            sqlx::query(
                "INSERT INTO invoice_line (invoice_id, position, owner_body_id, owner_name, label, amount_ore) VALUES ($1, $2, $3, $4, $5, $6)",
            )
            .bind(invoice_id)
            .bind(i32::try_from(pos).unwrap_or(0))
            .bind(l.owner_id)
            .bind(&l.owner_name)
            .bind(&l.label)
            .bind(l.amount_ore)
            .execute(&mut *tx)
            .await?;
        }
        services::record_term_fee(
            &mut tx,
            &TermFee {
                person: inv.person_id,
                group: group_id,
                term_id: term.id(),
                amount_ore: inv.total_ore,
                fee_group: inv.fee_group.as_deref(),
                due_date: due,
                reference: &ocr,
            },
        )
        .await?;
    }
    tx.commit().await?;
    audit(
        &state.db,
        user.0.account_id,
        "billing.run",
        "body",
        group_id,
        serde_json::json!({ "run": run_id, "term": term.id(), "invoices": invoices.len(), "total_ore": total }),
    )
    .await;
    let run = run_for(&state.db, group_id, term.id()).await?.ok_or(ApiError::NotFound)?;
    Ok((StatusCode::CREATED, Json(run)))
}

/// Omgångar under enheten (för kansliet: alla kårer). Kräver `billing_read`.
#[utoipa::path(get, path = "/v1/bodies/{id}/billing/runs", tag = "billing",
    params(("id" = String, Path, description = "Enhetens id eller nyckel")),
    responses((status = 200, body = [RunInfo]), (status = 403, body = crate::error::Problem)))]
pub async fn list_runs(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(key): Path<String>,
) -> ApiResult<Json<Vec<RunInfo>>> {
    let (_, _, path) = load_visible_body(&state, &user, &key, Permission::BODY_READ).await?;
    if !user.0.can(READ, &path) {
        return Err(ApiError::Forbidden);
    }
    Ok(Json(
        sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "{RUN_SELECT} WHERE g.path <@ $1::ltree GROUP BY r.id, g.name ORDER BY r.created_at DESC LIMIT 100"
        )))
        .bind(&path)
        .fetch_all(&state.db)
        .await?,
    ))
}

// ---------------------------------------------------------------------------------------------
// Fakturor

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct InvoiceRow {
    pub id: Uuid,
    pub person_id: Uuid,
    pub name: String,
    pub payer_name: String,
    pub term_id: i32,
    pub channel: String,
    pub amount_ore: i32,
    pub paid_ore: i32,
    /// `open`, `paid` eller `credited`.
    pub status: String,
    pub due_date: NaiveDate,
    pub paid_on: Option<NaiveDate>,
    pub ocr: String,
    pub returned_at: Option<chrono::DateTime<Utc>>,
    /// Betalningar, t.ex. "550 kr Fritidskortet 2027-02-10". Bara med ekonomibehörighet eller för personen själv.
    pub payments: Vec<String>,
}

const INVOICE_SELECT: &str = "SELECT i.id, i.person_id, p.first_name || ' ' || p.last_name AS name, i.payer_name, i.term_id,
        i.channel, i.amount_ore, i.paid_ore, i.status, i.due_date, i.paid_on, i.ocr, i.returned_at,
        coalesce((SELECT array_agg((y.amount_ore / 100) || ' kr ' ||
                     CASE y.source WHEN 'fritidskortet' THEN 'Fritidskortet' WHEN 'bankgiro' THEN coalesce(nullif(y.payer, ''), 'bankgiro') ELSE 'manuellt' END
                     || ' ' || y.paid_on ORDER BY y.paid_on, y.created_at)
                  FROM payment y WHERE y.invoice_id = i.id), '{}') AS payments
 FROM invoice i JOIN person p ON p.id = i.person_id";

/// Kårens fakturor för en termin. Kräver `billing_read`.
#[utoipa::path(get, path = "/v1/bodies/{id}/billing/invoices", tag = "billing",
    params(("id" = String, Path, description = "Kårens id eller nyckel"), TermQuery),
    responses((status = 200, body = [InvoiceRow]), (status = 403, body = crate::error::Problem)))]
pub async fn list_invoices(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(key): Path<String>,
    Query(q): Query<TermQuery>,
) -> ApiResult<Json<Vec<InvoiceRow>>> {
    let (group_id, _) = load_group(&state, &user, &key, READ).await?;
    let term = term_or_next(q.term.as_deref())?;
    Ok(Json(
        sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "{INVOICE_SELECT} WHERE i.group_id = $1 AND i.term_id = $2 ORDER BY p.last_name, p.first_name"
        )))
        .bind(group_id)
        .bind(term.id())
        .fetch_all(&state.db)
        .await?,
    ))
}

/// Personens fakturor (fliken Fakturor i personkortet och på Min profil).
#[utoipa::path(get, path = "/v1/people/{id}/invoices", tag = "billing",
    params(("id" = Uuid, Path, description = "Personens id")),
    responses((status = 200, body = [InvoiceRow]), (status = 403, body = crate::error::Problem), (status = 404, body = crate::error::Problem)))]
pub async fn person_invoices(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<InvoiceRow>>> {
    if user.0.person_id != id {
        let path = crate::modules::person_path(&state.db, id).await?.ok_or(ApiError::NotFound)?;
        if !user.0.can(Permission::MEMBERS_READ, &path) {
            return Err(ApiError::NotFound);
        }
        if !user.0.can(READ, &path) {
            return Err(ApiError::Forbidden);
        }
    }
    Ok(Json(
        sqlx::query_as(sqlx::AssertSqlSafe(format!("{INVOICE_SELECT} WHERE i.person_id = $1 ORDER BY i.term_id DESC")))
            .bind(id)
            .fetch_all(&state.db)
            .await?,
    ))
}

#[derive(Debug, sqlx::FromRow)]
struct InvoicePdfRow {
    person_id: Uuid,
    path: String,
    group_name: String,
    member_name: String,
    member_no: i32,
    payer_name: String,
    address_text: String,
    term_id: i32,
    amount_ore: i32,
    paid_ore: i32,
    due_date: NaiveDate,
    created_at: chrono::DateTime<Utc>,
    ocr: String,
    return_ref: String,
    channel: String,
}

fn kr(ore: i64) -> String {
    let s = (ore / 100).to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(c);
    }
    format!("{out},{:02} kr", ore % 100)
}

/// Betalningsdelen: bankgiro, OCR, betal-QR och Fritidskortet, eller "Betald" när inget är kvar.
fn payment_block(p: &mut Page, y: f64, r: &InvoicePdfRow, invoice_date: NaiveDate) -> anyhow::Result<()> {
    let left = i64::from(r.amount_ore - r.paid_ore);
    if left <= 0 {
        p.text(20.0, y, 14.0, true, "Betald – tack!");
        return Ok(());
    }
    p.text(20.0, y, 10.0, true, "Betala till bankgiro");
    p.text(20.0, y + 6.0, 14.0, true, PAYEE_BANKGIRO);
    p.text(20.0, y + 14.0, 10.0, true, "OCR-nummer");
    p.text(20.0, y + 20.0, 14.0, true, &r.ocr);
    p.text(
        20.0,
        y + 28.0,
        9.0,
        false,
        "Skanna QR-koden med bankappen, så fylls bankgiro, OCR, belopp och förfallodag i.",
    );
    let qr = codes::PaymentQr {
        payee: PAYEE,
        org_no: PAYEE_ORG_NO,
        bankgiro: PAYEE_BANKGIRO,
        ocr: &r.ocr,
        invoice_date,
        due_date: r.due_date,
        amount_ore: left,
    };
    p.qr(150.0, y - 6.0, 40.0, &qr.json())?;
    let y = y + 46.0;
    p.rect_fill(15.0, y - 6.0, 180.0, 26.0, 0.95);
    p.text(20.0, y, 10.0, true, "Betala med Fritidskortet");
    p.text(
        20.0,
        y + 6.0,
        9.0,
        false,
        "Barn 7–16 år kan betala hela eller delar av avgiften med Fritidskortet på fritidskortet.se.",
    );
    p.text(
        20.0,
        y + 11.0,
        9.0,
        false,
        "Välj Scouterna, ange OCR-numret ovan och beloppet. Resten betalas som vanligt med samma OCR.",
    );
    // Fritidskortet gäller ett kalenderår: det år då avgiften förfaller.
    let year = r.due_date.year();
    p.text(20.0, y + 16.0, 9.0, false, &format!("Fritidskortet för {year} gäller till och med 30 november {year}."));
    Ok(())
}

/// Fakturan som PDF med betal-QR (UsingQR) och returkod. Inget personnummer.
#[utoipa::path(get, path = "/v1/billing/invoices/{id}/pdf", tag = "billing",
    params(("id" = Uuid, Path, description = "Fakturans id")),
    responses((status = 200, description = "PDF", content_type = "application/pdf"), (status = 404, body = crate::error::Problem)))]
pub async fn invoice_pdf(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Response> {
    let r: InvoicePdfRow = sqlx::query_as(
        "SELECT i.person_id, g.path::text AS path, g.name AS group_name, p.first_name || ' ' || p.last_name AS member_name,
                p.member_no, i.payer_name, i.address_text, i.term_id, i.amount_ore, i.paid_ore, i.due_date, i.created_at, i.ocr,
                i.return_ref, i.channel
         FROM invoice i JOIN body g ON g.id = i.group_id JOIN person p ON p.id = i.person_id WHERE i.id = $1",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await?
    .ok_or(ApiError::NotFound)?;
    if r.person_id != user.0.person_id && !user.0.can(READ, &r.path) {
        return Err(ApiError::NotFound);
    }
    let lines: Vec<(String, String, i32)> = sqlx::query_as(
        "SELECT owner_name, label, amount_ore FROM invoice_line WHERE invoice_id = $1 ORDER BY position",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await?;
    let term = Term::from_id(r.term_id);
    let mut p = Page::default();
    p.rect_fill(0.0, 0.0, 210.0, 28.0, 0.88);
    p.text(20.0, 16.0, 18.0, true, "Scouterna");
    p.text(20.0, 23.0, 10.0, false, &format!("Medlemsavgift {term} – {}", r.group_name));
    p.text_right(190.0, 16.0, 16.0, true, "FAKTURA");
    // Adressfältet syns i kuvertets fönster, med returkoden bredvid.
    p.text(20.0, 50.0, 11.0, true, &r.payer_name);
    let mut line_y = 56.0;
    for part in r.address_text.split(", ") {
        p.text(20.0, line_y, 11.0, false, part);
        line_y += 5.5;
    }
    if r.channel == "post" {
        p.qr(95.0, 40.0, 22.0, &r.return_ref)?;
        p.text(95.0, 64.0, 6.0, false, &r.return_ref);
    }
    let invoice_date = r.created_at.date_naive();
    p.text(130.0, 46.0, 9.0, false, &format!("Fakturadatum: {invoice_date}"));
    p.text(130.0, 52.0, 9.0, true, &format!("Förfallodag: {}", r.due_date));
    p.text(130.0, 58.0, 9.0, false, &format!("Medlem: {} ({})", r.member_name, r.member_no));
    p.line(20.0, 80.0, 190.0, 80.0);
    p.text(20.0, 87.0, 10.0, true, "Avgift");
    p.text_right(190.0, 87.0, 10.0, true, "Belopp");
    let mut y = 95.0;
    for (owner, label, amount) in &lines {
        p.text(20.0, y, 10.0, false, &format!("{label} ({owner})"));
        p.text_right(190.0, y, 10.0, false, &kr(i64::from(*amount)));
        y += 6.5;
    }
    p.line(20.0, y, 190.0, y);
    y += 7.0;
    p.text(20.0, y, 11.0, true, "Att betala");
    p.text_right(190.0, y, 11.0, true, &kr(i64::from(r.amount_ore - r.paid_ore)));
    if r.paid_ore > 0 {
        y += 6.0;
        p.text(20.0, y, 9.0, false, &format!("Redan betalt: {}", kr(i64::from(r.paid_ore))));
    }
    payment_block(&mut p, y + 16.0, &r, invoice_date)?;
    p.text(
        20.0,
        285.0,
        7.0,
        false,
        &format!("{PAYEE} · org.nr {PAYEE_ORG_NO} (påhittat i prototypen) · Fakturan innehåller inga personnummer."),
    );
    let body = p.finish(&format!("Faktura {}", r.ocr));
    Ok((
        [
            (header::CONTENT_TYPE, HeaderValue::from_static("application/pdf")),
            (
                header::CONTENT_DISPOSITION,
                HeaderValue::from_str(&format!("inline; filename=\"faktura-{}.pdf\"", r.ocr))
                    .unwrap_or(HeaderValue::from_static("inline")),
            ),
        ],
        body,
    )
        .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fee(level: i32, body: u128, label: &str, group: Option<&str>, amount: i32) -> Fee {
        Fee {
            id: Uuid::nil(),
            body_id: Uuid::from_u128(body),
            owner_name: String::new(),
            owner_kind: String::new(),
            label: label.into(),
            fee_group: group.map(Into::into),
            amount_ore: amount,
            level,
            owner_path: String::new(),
        }
    }

    #[test]
    fn group_specific_fee_wins_and_zero_is_dropped() {
        let fees = [
            fee(1, 1, "Förbundsavgift", None, 30_000),
            fee(1, 1, "Förbundsavgift", Some("Ledare"), 0),
            fee(3, 3, "Kåravgift", None, 30_000),
            fee(3, 3, "Kåravgift", Some("Syskonrabatt"), 15_000),
        ];
        let ordinary: i32 = lines_for(&fees, Some("Ordinarie")).iter().map(|f| f.amount_ore).sum();
        let sibling: i32 = lines_for(&fees, Some("Syskonrabatt")).iter().map(|f| f.amount_ore).sum();
        let leader = lines_for(&fees, Some("Ledare"));
        assert_eq!(ordinary, 60_000);
        assert_eq!(sibling, 45_000);
        assert_eq!(leader.len(), 1, "förbundsavgiften är 0 för ledare, kåravgiften gäller");
    }

    #[test]
    fn amounts_in_swedish_format() {
        assert_eq!(kr(123_456_700), "1 234 567,00 kr");
        assert_eq!(kr(55_050), "550,50 kr");
    }

    #[test]
    fn due_dates() {
        assert_eq!(default_due_date(Term::from_id(20270)), NaiveDate::from_ymd_opt(2027, 2, 28).expect("datum"));
        assert_eq!(default_due_date(Term::from_id(20261)), NaiveDate::from_ymd_opt(2026, 9, 30).expect("datum"));
    }
}
