//! Modul Statsbidrag (docs/moduler/statsbidrag.md), etapp 0: regelkontroll och jämförelse mellan
//! nivåerna (kår, avdelning, patrull), låst ögonblicksbild, årsmötesguiden med protokoll som PDF och
//! justering med ScoutID, och en förifylld ansökan.
//!
//! Använder kärnans bekräftade medlemskap per termin (som Fakturering skriver), Närvaro för
//! verksamhetsredovisningen (valfritt beroende) och kärnans PDF-skrivare.

pub mod routes;
pub mod rules;

use axum::routing::{get, post, put};
use utoipa::OpenApi;

use super::{Availability, BoxFuture, Manifest, Module, NavEntry, Schedule};
use crate::{
    AppState,
    authz::{Permission, PermissionDef},
    jobs::Job,
};

pub const ID: &str = "state_grant";

/// Se kontrollen, årsmötena och ansökan.
pub const READ: Permission = Permission::new("state_grant_read");
/// Välja nivå, ta ögonblicksbild och skicka in ansökan (kårordförande).
pub const MANAGE: Permission = Permission::new("state_grant_manage");
/// Hålla och justera årsmöten (ledare).
pub const MEETING: Permission = Permission::new("state_grant_meeting");

static MANIFEST: Manifest = Manifest {
    id: ID,
    name: "Statsbidrag",
    description: "Kårens årliga ansökan om statsbidrag (MUCF) på kår-, avdelnings- eller patrullnivå: kontroll av reglerna \
                  och jämförelse mellan nivåerna under hösten, låst ögonblicksbild 31 december, årsmöten som hålls i mobilen \
                  med protokoll som justeras med ScoutID, och en ansökan som fyller i sig själv. Plan: docs/moduler/statsbidrag.md.",
    icon: "🏛️",
    availability: Availability::Available,
    default_enabled: true,
    depends_on: &[],
    nav: &[NavEntry {
        segment: "statsbidrag",
        label: "Statsbidrag",
        icon: "🏛️",
        kinds: &["group", "troop", "patrol"],
        permission: READ,
    }],
    permissions: &[
        PermissionDef {
            permission: READ,
            label: "Se statsbidraget",
            description: "Se regelkontrollen, årsmötena och ansökan.",
            default_roles: &["forbundsadmin", "karordforande", "medlemsregistrerare", "avdelningsledare", "ledare"],
        },
        PermissionDef {
            permission: MANAGE,
            label: "Söka statsbidrag",
            description: "Välja nivå, ta ögonblicksbilden och skicka in kårens ansökan.",
            default_roles: &["forbundsadmin", "karordforande"],
        },
        PermissionDef {
            permission: MEETING,
            label: "Hålla årsmöten",
            description: "Föra protokoll vid avdelningens och patrullernas årsmöten och justera dem.",
            default_roles: &["karordforande", "avdelningsledare", "ledare"],
        },
    ],
    schedules: &[Schedule {
        name: "snapshot",
        description: "Tar ögonblicksbilden 31 december för kårer där modulen är på.",
        every: std::time::Duration::from_hours(6),
    }],
    ..Manifest::EMPTY
};

#[derive(Debug, OpenApi)]
#[openapi(
    paths(
        routes::get_state_grant,
        routes::choose_level,
        routes::snapshot_now,
        routes::submit,
        routes::get_annual_meeting,
        routes::save_annual_meeting,
        routes::sign_annual_meeting,
        routes::protocol_pdf,
    ),
    tags((name = "state_grant", description = "Modul Statsbidrag: regelkontroll, ögonblicksbild, årsmöten och ansökan"))
)]
struct Api;

#[derive(Debug)]
pub struct StateGrant;

impl Module for StateGrant {
    fn manifest(&self) -> &'static Manifest {
        &MANIFEST
    }

    fn router(&self) -> axum::Router<AppState> {
        axum::Router::new()
            .route("/v1/bodies/{id}/state-grant", get(routes::get_state_grant))
            .route("/v1/bodies/{id}/state-grant/level", put(routes::choose_level))
            .route("/v1/bodies/{id}/state-grant/snapshot", post(routes::snapshot_now))
            .route("/v1/bodies/{id}/state-grant/submit", post(routes::submit))
            .route("/v1/bodies/{id}/annual-meeting", get(routes::get_annual_meeting).put(routes::save_annual_meeting))
            .route("/v1/bodies/{id}/annual-meeting/sign", post(routes::sign_annual_meeting))
            .route("/v1/bodies/{id}/annual-meeting/protocol", get(routes::protocol_pdf))
    }

    fn openapi(&self) -> utoipa::openapi::OpenApi {
        Api::openapi()
    }

    fn run_job<'a>(&'a self, state: &'a AppState, job: &'a Job) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(async move {
            match job.kind.as_str() {
                "snapshot" => routes::snapshot_job(state).await,
                other => anyhow::bail!("okänt jobb {other}"),
            }
        })
    }
}
