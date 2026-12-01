//! Modul Fakturering (docs/moduler/fakturering.md), etapp 0: avgifter som data, en ordinarie omgång
//! per kår med förhandsgranskning, fakturor som PDF med betal-QR och returkod, returpost som markerar
//! adressen som felaktig och inbetalningar från BgMax, där Fritidskortet kan betala en del.
//!
//! Använder kärnans utbyggnadspunkter: egna behörigheter, fliken Fakturor, kärnans tjänster för
//! adressens status och bekräftat medlemskap per termin, och händelser (`invoice.paid`).

pub mod bgmax;
pub mod codes;
pub mod payments;
pub mod pdf;
pub mod runs;

use axum::routing::{delete, get, post};
use sqlx::PgConnection;
use utoipa::OpenApi;

use super::{Availability, Manifest, Module, NavEntry, PersonTab};
use crate::{
    AppState,
    authz::{Permission, PermissionDef},
};

pub const ID: &str = "billing";

/// Se kårens avgifter, fakturor och betalningar.
pub const READ: Permission = Permission::new("billing_read");
/// Sätta avgifter för sin nivå (förbund, distrikt eller kår).
pub const FEES: Permission = Permission::new("billing_fees");
/// Kansliet: skapa omgångar, läsa in betalningar och registrera returpost.
pub const RUNS: Permission = Permission::new("billing_runs");

static MANIFEST: Manifest = Manifest {
    id: ID,
    name: "Fakturering",
    description: "Terminsavgifter som data per förbund, distrikt och kår. Kansliet förhandsgranskar och skapar omgången, \
                  och fakturorna får betal-QR och en returkod i kuvertets fönster. Returpost skannas in och markerar \
                  adressen som felaktig. Inbetalningar läses in från Bankgirot, och Fritidskortet kan betala hela eller \
                  delar av avgiften. Plan: docs/moduler/fakturering.md.",
    icon: "💳",
    availability: Availability::Available,
    default_enabled: true,
    depends_on: &[],
    nav: &[NavEntry {
        segment: "fakturering",
        label: "Fakturering",
        icon: "💳",
        kinds: &["organisation", "group"],
        permission: READ,
    }],
    permissions: &[
        PermissionDef {
            permission: READ,
            label: "Se fakturor",
            description: "Se avgifter, fakturor och betalningar.",
            default_roles: &["forbundsadmin", "karordforande", "kassor", "medlemsregistrerare"],
        },
        PermissionDef {
            permission: FEES,
            label: "Sätta avgifter",
            description: "Sätta avgifter för sin nivå: förbundet, distriktet eller kåren.",
            default_roles: &["forbundsadmin", "karordforande", "kassor"],
        },
        PermissionDef {
            permission: RUNS,
            label: "Fakturera (kansliet)",
            description: "Skapa omgångar, läsa in betalningar och registrera returpost.",
            default_roles: &["forbundsadmin"],
        },
    ],
    person_tabs: &[PersonTab { key: "fakturor", label: "Fakturor", permission: READ, visible_to_self: true }],
    ..Manifest::EMPTY
};

#[derive(Debug, OpenApi)]
#[openapi(
    paths(
        runs::get_fees,
        runs::put_fee,
        runs::preview,
        runs::create_run,
        runs::list_runs,
        runs::list_invoices,
        runs::person_invoices,
        runs::invoice_pdf,
        payments::import_bgmax,
        payments::demo_bgmax,
        payments::scan_return,
        payments::undo_return,
        payments::list_returns,
    ),
    tags((name = "billing", description = "Modul Fakturering: avgifter, omgångar, fakturor, betalningar och returpost"))
)]
struct Api;

#[derive(Debug)]
pub struct Billing;

impl Module for Billing {
    fn manifest(&self) -> &'static Manifest {
        &MANIFEST
    }

    fn router(&self) -> axum::Router<AppState> {
        axum::Router::new()
            .route("/v1/bodies/{id}/billing/fees", get(runs::get_fees).put(runs::put_fee))
            .route("/v1/bodies/{id}/billing/preview", get(runs::preview))
            .route("/v1/bodies/{id}/billing/runs", get(runs::list_runs).post(runs::create_run))
            .route("/v1/bodies/{id}/billing/invoices", get(runs::list_invoices))
            .route("/v1/bodies/{id}/billing/demo-bgmax", post(payments::demo_bgmax))
            .route("/v1/people/{id}/invoices", get(runs::person_invoices))
            .route("/v1/billing/invoices/{id}/pdf", get(runs::invoice_pdf))
            .route("/v1/billing/bgmax", post(payments::import_bgmax))
            .route("/v1/billing/return-mail", get(payments::list_returns).post(payments::scan_return))
            .route("/v1/billing/return-mail/{id}", delete(payments::undo_return))
    }

    fn openapi(&self) -> utoipa::openapi::OpenApi {
        Api::openapi()
    }
}

/// Avgifter i demodatan för innevarande och nästa termin: förbundet, varje distrikt och varje kår.
/// Ledare är avgiftsfria, och syskon får rabatt på kåravgiften.
pub async fn seed(tx: &mut PgConnection, terms: &[i32]) -> sqlx::Result<()> {
    for &term in terms {
        sqlx::query(
            "INSERT INTO billing_fee (body_id, term_id, label, fee_group, amount_ore)
             SELECT b.id, $1, f.label, f.fee_group, f.amount
             FROM body b
             JOIN (VALUES ('organisation', 'Förbundsavgift', NULL, 30000), ('organisation', 'Förbundsavgift', 'Ledare', 0),
                          ('district', 'Distriktsavgift', NULL, 5000), ('district', 'Distriktsavgift', 'Ledare', 0),
                          ('group', 'Kåravgift', NULL, 30000), ('group', 'Kåravgift', 'Syskonrabatt', 15000),
                          ('group', 'Kåravgift', 'Ledare', 0)) AS f(kind, label, fee_group, amount)
               ON f.kind = b.kind
             WHERE b.status = 'active'",
        )
        .bind(term)
        .execute(&mut *tx)
        .await?;
    }
    Ok(())
}
