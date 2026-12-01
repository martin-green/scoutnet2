//! Modul Aktiviteter (docs/moduler/aktiviteter.md), etapp 0: arrangemang med listan Mina, För dig och
//! Alla, anmälan och avanmälan med väntelista och avbokningsregler, pass, och arrangörens
//! deltagarlista med specialkost och incheckning.

pub mod routes;
pub mod rules;

use axum::routing::{delete, get, post, put};
use sqlx::PgConnection;
use utoipa::OpenApi;

use super::{Availability, Manifest, Module, NavEntry, PersonTab};
use crate::{
    AppState,
    authz::{Permission, PermissionDef},
};

pub const ID: &str = "activities";

/// Ordna arrangemang för enheten: skapa, se deltagare och specialkost, checka in.
pub const MANAGE: Permission = Permission::new("activities_manage");

pub const EVENT_REGISTERED: &str = "activities.registered";
pub const EVENT_CANCELLED: &str = "activities.cancelled";
/// Platsen gick till den som stod först på väntelistan.
pub const EVENT_PROMOTED: &str = "activities.promoted";

static MANIFEST: Manifest = Manifest {
    id: ID,
    name: "Aktiviteter",
    description: "Arrangemang, läger och kurser i en lista med flikarna Mina, För dig och Alla och status på varje rad. \
                  Anmälan för sig själv och sina barn, pass att välja, väntelista och avanmälan med avbokningsregler. \
                  Arrangören ser deltagare och specialkost och checkar in på plats. Plan: docs/moduler/aktiviteter.md.",
    icon: "🏕️",
    availability: Availability::Available,
    default_enabled: true,
    depends_on: &[],
    nav: &[NavEntry {
        segment: "arrangemang",
        label: "Arrangemang",
        icon: "🏕️",
        kinds: &["organisation", "district", "group", "troop"],
        permission: MANAGE,
    }],
    permissions: &[PermissionDef {
        permission: MANAGE,
        label: "Ordna arrangemang",
        description: "Skapa arrangemang för enheten, se deltagare och specialkost och checka in.",
        default_roles: &["forbundsadmin", "distriktsordforande", "karordforande", "avdelningsledare"],
    }],
    person_tabs: &[PersonTab { key: "arrangemang", label: "Arrangemang", permission: MANAGE, visible_to_self: true }],
    ..Manifest::EMPTY
};

#[derive(Debug, OpenApi)]
#[openapi(
    paths(
        routes::list,
        routes::get_activity,
        routes::register,
        routes::cancel,
        routes::create,
        routes::organized,
        routes::participants_list,
        routes::check_in,
        routes::person_activities,
    ),
    tags((name = "activities", description = "Modul Aktiviteter: arrangemang, anmälan, väntelista och deltagare"))
)]
struct Api;

#[derive(Debug)]
pub struct Activities;

impl Module for Activities {
    fn manifest(&self) -> &'static Manifest {
        &MANIFEST
    }

    fn router(&self) -> axum::Router<AppState> {
        axum::Router::new()
            .route("/v1/activities", get(routes::list))
            .route("/v1/activities/{id}", get(routes::get_activity))
            .route("/v1/activities/{id}/registrations", post(routes::register))
            .route("/v1/activities/{id}/registrations/{person}", delete(routes::cancel))
            .route("/v1/activities/{id}/participants", get(routes::participants_list))
            .route("/v1/activities/{id}/participants/{person}/check-in", put(routes::check_in))
            .route("/v1/bodies/{id}/activities", get(routes::organized).post(routes::create))
            .route("/v1/people/{id}/activities", get(routes::person_activities))
    }

    fn openapi(&self) -> utoipa::openapi::OpenApi {
        Api::openapi()
    }
}

/// Exempelarrangemang för demokåren (den första kåren), dess distrikt och förbundet, och några
/// anmälningar: ett fullt läger med väntelista och scouten anmäld till julavslutningen.
pub async fn seed(tx: &mut PgConnection) -> sqlx::Result<()> {
    sqlx::query(
        "WITH g AS (SELECT id, path FROM body WHERE kind = 'group' ORDER BY number LIMIT 1),
              d AS (SELECT b.id FROM body b, g WHERE b.kind = 'district' AND g.path <@ b.path),
              o AS (SELECT id FROM body WHERE kind = 'organisation' ORDER BY number LIMIT 1),
              t AS (SELECT b.id FROM body b, g WHERE b.kind = 'troop' AND b.path <@ g.path AND b.troop_type = 'sparare' ORDER BY b.number LIMIT 1)
         INSERT INTO activity (organizer_id, name, description, kind, starts_at, ends_at, location, closes_at, capacity, fee_ore,
                               target_troop_types, target_roles, min_age, max_age, cancellation)
         SELECT g.id, 'Kårens julavslutning', 'Vi avslutar terminen med fackeltåg, glögg och märkesutdelning. Alla är välkomna, även syskon och föräldrar.',
                'event', date_trunc('day', now()) + interval '14 days 17 hours', date_trunc('day', now()) + interval '14 days 20 hours',
                'Scoutstugan', now() + interval '10 days', NULL::int, 0, '{}'::text[], '{}'::text[], NULL::int, NULL::int, '[]'::jsonb FROM g
         UNION ALL
         SELECT d.id, 'Vintervandring i fjällen', 'Fyra dagar med skidor och pulka för äventyrare och utmanare. Utrustningslista kommer i januari.',
                'camp', date_trunc('day', now()) + interval '70 days', date_trunc('day', now()) + interval '73 days', 'Grövelsjön',
                now() + interval '3 days', 3, 180000, '{aventyrare,utmanare}', '{}', 11, 18,
                jsonb_build_array(jsonb_build_object('from', (current_date + 20)::text, 'fee_pct', 50),
                                  jsonb_build_object('from', (current_date + 50)::text, 'fee_pct', 100)) FROM d
         UNION ALL
         SELECT o.id, 'Trygga möten för ledare', 'Scouternas utbildning om att förebygga kränkningar och övergrepp. Obligatorisk för ledare.',
                'course', date_trunc('day', now()) + interval '30 days 9 hours', date_trunc('day', now()) + interval '30 days 16 hours',
                'Digitalt', now() + interval '25 days', 40, 0, '{}', '{avdelningsledare,ledare,assisterande_ledare}', 18, NULL, '[]'::jsonb FROM o
         UNION ALL
         SELECT t.id, 'Spårarhajk med övernattning', 'En natt i vindskydd. Vi lagar mat på stormkök och letar spår i skogen.',
                'hike', date_trunc('day', now()) + interval '9 days 10 hours', date_trunc('day', now()) + interval '10 days 14 hours',
                'Vindskyddet vid sjön', now() + interval '6 days', 20, 15000, '{sparare}', '{}', NULL, NULL,
                jsonb_build_array(jsonb_build_object('from', (current_date + 7)::text, 'fee_pct', 100)) FROM t
         UNION ALL
         SELECT g.id, 'Höstlägret', 'Kårens hösthajk.', 'camp', date_trunc('day', now()) - interval '60 days',
                date_trunc('day', now()) - interval '58 days', 'Lägergården', now() - interval '70 days', NULL, 30000, '{}', '{}', NULL, NULL, '[]'::jsonb FROM g",
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO activity_session (activity_id, name, starts_at, ends_at, capacity, leader)
         SELECT a.id, s.name, a.starts_at + s.off, a.starts_at + s.off + interval '90 minutes', s.cap, s.leader
         FROM activity a, (VALUES ('Pass 1: Bemötande', interval '0 hours', 20, 'Kursledare A'),
                                  ('Pass 2: Att agera vid oro', interval '2 hours', 20, 'Kursledare B'),
                                  ('Pass 3: Rutiner i kåren', interval '4 hours', NULL::int, 'Kursledare A')) AS s(name, off, cap, leader)
         WHERE a.name = 'Trygga möten för ledare'",
    )
    .execute(&mut *tx)
    .await?;
    // Fullt läger: tre äventyrare eller utmanare anmälda och två på väntelistan. Alla aktiva i kåren
    // fick vara med på höstlägret.
    sqlx::query(
        "WITH a AS (SELECT id FROM activity WHERE name = 'Vintervandring i fjällen'),
              g AS (SELECT id FROM body WHERE kind = 'group' ORDER BY number LIMIT 1),
              p AS (SELECT mc.id, row_number() OVER (ORDER BY mc.birth_date DESC, mc.id) AS n FROM member_current mc, g
                    WHERE mc.group_id = g.id AND mc.troop_type IN ('aventyrare', 'utmanare') AND NOT mc.is_leader
                      AND NOT EXISTS (SELECT 1 FROM account x WHERE x.person_id = mc.id AND x.dev_persona IS NOT NULL))
         INSERT INTO registration (activity_id, person_id, status, food, created_at)
         SELECT a.id, p.id, CASE WHEN p.n <= 3 THEN 'registered' ELSE 'waitlist' END,
                CASE p.n WHEN 1 THEN 'Vegetarisk' WHEN 2 THEN 'Laktosfri' ELSE '' END, now() - (10 - p.n) * interval '1 hour'
         FROM a, p WHERE p.n <= 5",
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO registration (activity_id, person_id, status, created_at, checked_in_at)
         SELECT a.id, mc.id, 'registered', a.starts_at - interval '20 days', a.starts_at
         FROM activity a JOIN body g ON g.id = a.organizer_id JOIN member_current mc ON mc.group_id = g.id
         WHERE a.name = 'Höstlägret' AND mc.membership_status = 'active' AND (hashtext(mc.id::text) % 3) = 0
         ON CONFLICT DO NOTHING",
    )
    .execute(&mut *tx)
    .await?;
    Ok(())
}
