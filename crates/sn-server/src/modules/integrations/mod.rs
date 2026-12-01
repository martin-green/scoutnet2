//! Modul Integrationer: API-nycklar per kår, Scoutnet-kompatibelt API för befintliga
//! integrationer (t.ex. Skojjt) och webhooks med kärnans händelser.

pub mod compat;
pub mod webhooks;

use utoipa::OpenApi;

use super::{Availability, BoxFuture, Manifest, Module, NavEntry, Schedule};
use crate::{AppState, authz::Permission, events::Event, jobs::Job};

pub const ID: &str = "integrations";

static MANIFEST: Manifest = Manifest {
    id: ID,
    name: "Integrationer",
    description: "API-nycklar för kårens egna system, med behörigheter för kontaktuppgifter och personnummer var för sig. \
                  Medlemslistan finns i samma format som dagens Scoutnet, så att t.ex. Skojjt kan flytta utan omskrivning.",
    icon: "🔌",
    availability: Availability::Available,
    default_enabled: true,
    depends_on: &[],
    nav: &[NavEntry {
        segment: "integrationer",
        label: "Integrationer",
        icon: "🔌",
        kinds: &["group"],
        permission: Permission::MEMBERS_MANAGE,
    }],
    subscribes: webhooks::EVENTS,
    schedules: &[Schedule {
        name: webhooks::JOB_CLEANUP,
        description: "Gallrar webhook-leveranser äldre än 30 dagar.",
        every: std::time::Duration::from_hours(24),
    }],
    ..Manifest::EMPTY
};

#[derive(Debug, OpenApi)]
#[openapi(
    paths(
        compat::list_keys,
        compat::create_key,
        compat::revoke_key,
        compat::memberlist,
        webhooks::list_webhooks,
        webhooks::create_webhook,
        webhooks::revoke_webhook,
        webhooks::ping_webhook,
    ),
    tags((name = "integrations", description = "Modul Integrationer: API-nycklar, Scoutnet-kompatibelt API och webhooks"))
)]
struct Api;

#[derive(Debug)]
pub struct Integrations;

impl Module for Integrations {
    fn manifest(&self) -> &'static Manifest {
        &MANIFEST
    }

    fn router(&self) -> axum::Router<AppState> {
        compat::router().merge(webhooks::router())
    }

    fn openapi(&self) -> utoipa::openapi::OpenApi {
        Api::openapi()
    }

    fn handle_event<'a>(&'a self, state: &'a AppState, event: &'a Event) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(webhooks::handle_event(state, event))
    }

    fn run_job<'a>(&'a self, state: &'a AppState, job: &'a Job) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(async move {
            match job.kind.as_str() {
                webhooks::JOB_DELIVER => webhooks::deliver(state, job).await,
                webhooks::JOB_CLEANUP => webhooks::cleanup(state).await,
                other => anyhow::bail!("okänt jobb {other}"),
            }
        })
    }
}
