//! Modul Märken och programmet (docs/moduler/marken.md): programmets kartor, steg och märken som
//! data, möten som genomför steg, avprickning från närvaron och scoutens karta på Min profil.
//!
//! Använder kärnans utbyggnadspunkter: egna behörigheter, fliken Märken i personkortet, kort på
//! översikten och händelsen `attendance.recorded` från Närvaro (valfritt beroende).

pub mod demo;
pub mod routes;
pub mod rules;
pub mod store;

use utoipa::OpenApi;

use super::{Availability, BoxFuture, Manifest, Module, NavEntry, PersonTab};
use crate::{
    AppState,
    authz::{Permission, PermissionDef},
    events::Event,
};

pub const ID: &str = "program";

/// Se scouternas framsteg.
pub const READ: Permission = Permission::new("program_read");
/// Koppla steg till möten, pricka av, godkänna och ångra.
pub const WRITE: Permission = Permission::new("program_write");

/// Ett steg är klart för en scout. Data: `step_id`.
pub const EVENT_STEP_COMPLETED: &str = "program.step_completed";
/// En scout har tagit ett märke. Data: `badge_id`.
pub const EVENT_BADGE_EARNED: &str = "program.badge_earned";

const LEADERS: &[&str] = &["avdelningsledare", "ledare", "assisterande_ledare"];

static MANIFEST: Manifest = Manifest {
    id: ID,
    name: "Märken",
    description: "Programmets märken och kartor som data. Möten kopplas till programsteg, och närvaron prickar av \
                  stegen. Ledaren godkänner där det krävs. Scouten ser sin karta med pjäsen och nästa möjliga steg på \
                  Min profil och kan själv anmäla steg. Plan: docs/moduler/marken.md.",
    icon: "🧭",
    availability: Availability::Available,
    default_enabled: true,
    depends_on: &[],
    nav: &[NavEntry { segment: "marken", label: "Märken", icon: "🧭", kinds: &["troop"], permission: READ }],
    permissions: &[
        PermissionDef {
            permission: READ,
            label: "Se märken och framsteg",
            description: "Se scouternas karta, avklarade steg och märken.",
            default_roles: &[
                "forbundsadmin",
                "karordforande",
                "medlemsregistrerare",
                "avdelningsledare",
                "ledare",
                "assisterande_ledare",
            ],
        },
        PermissionDef {
            permission: WRITE,
            label: "Pricka av märken",
            description: "Koppla programsteg till möten, pricka av, godkänna och ångra steg.",
            default_roles: LEADERS,
        },
    ],
    person_tabs: &[PersonTab { key: "marken", label: "Märken", permission: READ, visible_to_self: true }],
    subscribes: &[super::attendance::EVENT_RECORDED],
    ..Manifest::EMPTY
};

#[derive(Debug, OpenApi)]
#[openapi(
    paths(
        routes::get_troop_program,
        routes::post_progress,
        routes::put_meeting_steps,
        routes::get_person_program,
        routes::report_step,
        routes::withdraw_report,
    ),
    tags((name = "program", description = "Modul Märken: kartor, steg, avprickning och märken"))
)]
struct Api;

#[derive(Debug)]
pub struct Program;

impl Module for Program {
    fn manifest(&self) -> &'static Manifest {
        &MANIFEST
    }

    fn router(&self) -> axum::Router<AppState> {
        routes::router()
    }

    fn openapi(&self) -> utoipa::openapi::OpenApi {
        Api::openapi()
    }

    /// Närvaron för ett möte är registrerad: pricka av mötets steg för de närvarande.
    fn handle_event<'a>(&'a self, state: &'a AppState, event: &'a Event) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(async move {
            if event.kind == super::attendance::EVENT_RECORDED {
                store::sync_meeting(state, event.subject_id).await?;
            }
            Ok(())
        })
    }
}
