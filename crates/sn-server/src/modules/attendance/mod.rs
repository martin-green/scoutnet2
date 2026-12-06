//! Modul Närvaro: terminsplanering, närvaroregistrering och kalenderprenumeration.
//!
//! Andra moduler (t.ex. Bidrag) använder terminshjälparna som exporteras här.

pub mod api;
pub mod calendar;
pub mod meetings;
pub mod person;

pub use meetings::{TermQuery, parse_term};
use utoipa::OpenApi;

use super::{Availability, Manifest, Module, NavEntry, PersonTab};
use crate::{
    AppState,
    authz::{Permission, PermissionDef},
};

pub const ID: &str = "attendance";

/// Se möten och närvaro. Modulens egen behörighet (docs/06-moduler.md, avsnitt 4.2).
pub const READ: Permission = Permission::new("attendance_read");
/// Planera möten och registrera närvaro.
pub const WRITE: Permission = Permission::new("attendance_write");

/// Händelse när närvaron för ett möte har registrerats eller ändrats. Data: `meeting_id`, `present`, `total`.
pub const EVENT_RECORDED: &str = "attendance.recorded";

static MANIFEST: Manifest = Manifest {
    id: ID,
    name: "Närvaro",
    description: "Planera terminens möten, registrera närvaro i mobilen och prenumerera på mötena i kalendern. \
                  Ger närvaro per person i medlemslistan och underlag för bidrag.",
    icon: "✅",
    availability: Availability::Available,
    default_enabled: true,
    depends_on: &[],
    nav: &[NavEntry {
        segment: "narvaro",
        label: "Närvaro",
        icon: "✅",
        kinds: &["organisation", "region", "district", "group", "troop"],
        permission: READ,
    }],
    permissions: &[
        PermissionDef {
            permission: READ,
            label: "Se närvaro",
            description: "Se terminens möten och vilka som var där.",
            default_roles: &["forbundsadmin", "karordforande", "medlemsregistrerare", "avdelningsledare", "ledare"],
        },
        PermissionDef {
            permission: WRITE,
            label: "Registrera närvaro",
            description: "Planera, ändra och ta bort möten och registrera närvaro.",
            default_roles: &["avdelningsledare", "ledare", "assisterande_ledare"],
        },
    ],
    person_tabs: &[PersonTab { key: "narvaro", label: "Närvaro", permission: READ, visible_to_self: true }],
    ..Manifest::EMPTY
};

#[derive(Debug, OpenApi)]
#[openapi(
    paths(
        meetings::attendance_summary,
        meetings::attendance_matrix,
        meetings::create_meetings,
        meetings::get_meeting,
        meetings::update_meeting,
        meetings::delete_meeting,
        meetings::put_attendance,
        calendar::create_calendar,
        calendar::delete_calendar,
        person::person_attendance,
    ),
    tags((name = "attendance", description = "Modul Närvaro: möten, närvaro och kalenderprenumeration"))
)]
struct Api;

#[derive(Debug)]
pub struct Attendance;

impl Module for Attendance {
    fn manifest(&self) -> &'static Manifest {
        &MANIFEST
    }

    fn router(&self) -> axum::Router<AppState> {
        meetings::router().merge(calendar::router()).merge(person::router())
    }

    fn openapi(&self) -> utoipa::openapi::OpenApi {
        Api::openapi()
    }
}
