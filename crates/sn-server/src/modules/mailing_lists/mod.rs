//! Modul E-postlistor (docs/moduler/epostlistor.md), etapp 0: standardlistor per kår och avdelning
//! med adresser som går att komma ihåg, egna listor från ett urval i medlemslistan, utskick med
//! formatering och bilagor till en lokal testserver, och arkivet på Min profil.
//!
//! Använder kärnans utbyggnadspunkter: egna behörigheter, filterspråket som tjänst, jobbkön för
//! leveransen och fliken Utskick i personkortet och på Min profil.

pub mod lists;
pub mod mail;
pub mod render;
pub mod routes;

use utoipa::OpenApi;

use super::{Availability, BoxFuture, Manifest, Module, NavEntry, PersonTab};
use crate::{
    AppState,
    authz::{Permission, PermissionDef},
    jobs::Job,
};

pub const ID: &str = "mailing_lists";

/// Skicka utskick till enhetens listor.
pub const SEND: Permission = Permission::new("mailing_lists_send");
/// Skapa och ta bort egna listor.
pub const MANAGE: Permission = Permission::new("mailing_lists_manage");

/// Jobbet som levererar ett utskick.
pub const JOB_SEND: &str = "send";

static MANIFEST: Manifest = Manifest {
    id: ID,
    name: "E-postlistor",
    description: "Listor som skapas av sig själva för varje kår och avdelning och följer placeringar och vårdnadshavare, \
                  med adresser som går att komma ihåg (ledare@<kår>.lists.scouterna.se). Egna listor från ett urval i \
                  medlemslistan, utskick med formatering, fält per mottagare och bilagor, och ett arkiv för mottagarna \
                  på Min profil. Plan: docs/moduler/epostlistor.md.",
    icon: "✉️",
    availability: Availability::Available,
    default_enabled: true,
    depends_on: &[],
    nav: &[NavEntry {
        segment: "epost", label: "E-post", icon: "✉️", kinds: &["group", "troop"], permission: SEND
    }],
    permissions: &[
        PermissionDef {
            permission: SEND,
            label: "Skicka e-post",
            description: "Skicka utskick till enhetens listor och se enhetens utskick.",
            default_roles: &["forbundsadmin", "karordforande", "medlemsregistrerare", "avdelningsledare", "ledare"],
        },
        PermissionDef {
            permission: MANAGE,
            label: "Hantera e-postlistor",
            description: "Skapa egna listor från ett urval i medlemslistan, och ta bort dem.",
            default_roles: &["forbundsadmin", "karordforande", "medlemsregistrerare", "avdelningsledare"],
        },
    ],
    person_tabs: &[PersonTab { key: "utskick", label: "Utskick", permission: SEND, visible_to_self: true }],
    ..Manifest::EMPTY
};

#[derive(Debug, OpenApi)]
#[openapi(
    paths(
        routes::get_lists,
        routes::create_list,
        routes::delete_list,
        routes::preview,
        routes::send_message,
        routes::list_messages,
        routes::get_message,
        routes::get_attachment,
        routes::person_archive,
    ),
    tags((name = "mailing_lists", description = "Modul E-postlistor: listor, utskick och arkiv"))
)]
struct Api;

#[derive(Debug)]
pub struct MailingLists;

impl Module for MailingLists {
    fn manifest(&self) -> &'static Manifest {
        &MANIFEST
    }

    fn router(&self) -> axum::Router<AppState> {
        routes::router()
    }

    fn openapi(&self) -> utoipa::openapi::OpenApi {
        Api::openapi()
    }

    fn run_job<'a>(&'a self, state: &'a AppState, job: &'a Job) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(async move {
            match job.kind.as_str() {
                JOB_SEND => routes::deliver(state, job).await,
                other => anyhow::bail!("okänt jobb {other}"),
            }
        })
    }
}
