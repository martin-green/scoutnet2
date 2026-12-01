//! Jobbkö i PostgreSQL (planen 4.2: `SELECT … FOR UPDATE SKIP LOCKED`, inga extra system).
//!
//! Tre sorters jobb, alla med en modul som ägare:
//! - **Händelser** (`kind = 'event'`): köas av [`crate::events::publish`] för varje modul som prenumererar.
//!   Händelser för en enhet där modulen är av hoppas över (`skipped`).
//! - **Schemalagda jobb** från modulernas manifest ([`crate::modules::Manifest::schedules`]).
//! - **Egna jobb** som en modul köar med [`enqueue`], t.ex. ett webhook-anrop per mottagare.
//!
//! Flera instanser kan köra kön samtidigt: varje jobb låses av den instans som tar det. Ett jobb
//! som misslyckas försöks igen med ökande väntetid. Ett jobb vars instans dör (låset går ut) tas
//! av en annan instans. Hanterarna ska därför tåla att köras mer än en gång.

use std::time::{Duration, Instant};

use serde::Serialize;
use sqlx::{PgConnection, postgres::PgListener};
use tokio::task::JoinSet;

use crate::{AppState, events, modules};

const CHANNEL: &str = "sn_jobs";
/// Antal jobb som en instans tar åt gången.
const BATCH: i64 = 10;
/// Längsta tid för ett jobb. Låset i databasen är längre, så att ett jobb aldrig körs två gånger samtidigt.
const JOB_TIMEOUT: Duration = Duration::from_secs(60);
/// Hur ofta kön kontrolleras om ingen `NOTIFY` kommer (schemalagda jobb och återförsök).
const POLL: Duration = Duration::from_secs(5);
/// Hur länge klara jobb och händelser sparas.
const KEEP_JOBS_DAYS: i32 = 7;
const KEEP_EVENTS_DAYS: i32 = 90;

/// Ett jobb som en modul kör.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Job {
    pub id: i64,
    pub module_id: String,
    /// `event` för en händelse, annars jobbets namn i modulen.
    pub kind: String,
    pub event_id: Option<i64>,
    pub payload: serde_json::Value,
    /// Vilket försök det här är (1 första gången).
    pub attempts: i32,
    pub max_attempts: i32,
}

impl Job {
    /// Sant om ett fel nu gör att jobbet ges upp.
    pub fn is_last_attempt(&self) -> bool {
        self.attempts >= self.max_attempts
    }
}

/// Väcker köns arbetare när transaktionen sparas.
pub async fn notify(conn: &mut PgConnection) -> sqlx::Result<()> {
    sqlx::query("SELECT pg_notify($1, '')").bind(CHANNEL).execute(conn).await?;
    Ok(())
}

/// Köar ett jobb för en modul. Körs i den transaktion som jobbet hör till.
pub async fn enqueue(
    conn: &mut PgConnection,
    module: &str,
    kind: &str,
    payload: serde_json::Value,
) -> sqlx::Result<i64> {
    let id = sqlx::query_scalar("INSERT INTO job (module_id, kind, payload) VALUES ($1, $2, $3) RETURNING id")
        .bind(module)
        .bind(kind)
        .bind(payload)
        .fetch_one(&mut *conn)
        .await?;
    notify(conn).await?;
    Ok(id)
}

/// Startar köns arbetare i bakgrunden.
pub fn spawn(state: AppState) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            if let Err(e) = run(&state).await {
                tracing::error!(error = ?e, "jobbkön stannade, startar om om 5 s");
            }
            tokio::time::sleep(POLL).await;
        }
    })
}

async fn run(state: &AppState) -> anyhow::Result<()> {
    register_schedules(state).await?;
    let mut listener = PgListener::connect_with(&state.db).await?;
    listener.listen(CHANNEL).await?;
    tracing::info!("jobbkön är igång");
    let mut last_cleanup: Option<Instant> = None;
    loop {
        if let Err(e) = enqueue_due(state).await {
            tracing::warn!(error = %e, "kunde inte köa schemalagda jobb");
        }
        while run_batch(state).await? == BATCH {}
        if last_cleanup.is_none_or(|t| t.elapsed() > Duration::from_secs(3600)) {
            cleanup(state).await?;
            last_cleanup = Some(Instant::now());
        }
        // Vänta på en ny händelse eller nästa kontroll. Ett tappat lyssnande återansluts vid nästa anrop.
        tokio::select! {
            r = listener.recv() => if let Err(e) = r {
                tracing::warn!(error = %e, "LISTEN avbröts");
                tokio::time::sleep(POLL).await;
            },
            () = tokio::time::sleep(POLL) => {}
        }
    }
}

/// Lägger in modulernas schemalagda jobb som inte finns ännu. De körs första gången direkt.
async fn register_schedules(state: &AppState) -> sqlx::Result<()> {
    for m in modules::MODULES {
        for s in m.manifest().schedules {
            sqlx::query(
                "INSERT INTO job_schedule (module_id, name, next_run_at) VALUES ($1, $2, now()) ON CONFLICT DO NOTHING",
            )
            .bind(m.manifest().id)
            .bind(s.name)
            .execute(&state.db)
            .await?;
        }
    }
    Ok(())
}

/// Köar schemalagda jobb som är på tur. Bara en instans får varje körning, eftersom raden
/// uppdateras villkorligt.
async fn enqueue_due(state: &AppState) -> sqlx::Result<()> {
    for m in modules::MODULES {
        for s in m.manifest().schedules {
            sqlx::query(
                "WITH due AS (
                     UPDATE job_schedule SET last_run_at = now(), next_run_at = now() + make_interval(secs => $3)
                     WHERE module_id = $1 AND name = $2 AND next_run_at <= now() RETURNING module_id, name)
                 INSERT INTO job (module_id, kind) SELECT module_id, name FROM due",
            )
            .bind(m.manifest().id)
            .bind(s.name)
            .bind(s.every.as_secs_f64())
            .execute(&state.db)
            .await?;
        }
    }
    Ok(())
}

enum Outcome {
    Done,
    Skipped,
    Failed(String),
}

/// Tar upp till [`BATCH`] jobb och kör dem samtidigt. Svarar med antalet jobb.
async fn run_batch(state: &AppState) -> sqlx::Result<i64> {
    let jobs: Vec<Job> = sqlx::query_as(
        "UPDATE job SET status = 'running', attempts = attempts + 1, locked_until = now() + interval '5 minutes'
         WHERE id IN (
             SELECT id FROM job
             WHERE (status = 'pending' AND run_at <= now()) OR (status = 'running' AND locked_until < now())
             ORDER BY run_at, id LIMIT $1 FOR UPDATE SKIP LOCKED)
         RETURNING id, module_id, kind, event_id, payload, attempts, max_attempts",
    )
    .bind(BATCH)
    .fetch_all(&state.db)
    .await?;
    let n = i64::try_from(jobs.len()).unwrap_or(BATCH);
    let mut set = JoinSet::new();
    for job in jobs {
        let state = state.clone();
        set.spawn(async move {
            let outcome = match tokio::time::timeout(JOB_TIMEOUT, execute(&state, &job)).await {
                Ok(outcome) => outcome,
                Err(_) => Outcome::Failed(format!("tog längre tid än {} s", JOB_TIMEOUT.as_secs())),
            };
            if let Err(e) = finish(&state, &job, outcome).await {
                tracing::error!(error = %e, job = job.id, "kunde inte spara jobbets resultat");
            }
        });
    }
    while set.join_next().await.is_some() {}
    Ok(n)
}

async fn execute(state: &AppState, job: &Job) -> Outcome {
    let Some(module) = modules::module(&job.module_id) else {
        return Outcome::Failed(format!("okänd modul {}", job.module_id));
    };
    let result = if job.kind == "event" {
        let event = match job.event_id {
            Some(id) => events::load(&state.db, id).await,
            None => Ok(None),
        };
        let event = match event {
            Ok(Some(e)) => e,
            Ok(None) => return Outcome::Skipped,
            Err(e) => return Outcome::Failed(e.to_string()),
        };
        // Händelser för en enhet där modulen är av når inte modulen.
        if let Some(path) = &event.body_path {
            match modules::is_active(state, &job.module_id, path).await {
                Ok(true) => {}
                Ok(false) => return Outcome::Skipped,
                Err(e) => return Outcome::Failed(e.to_string()),
            }
        }
        module.handle_event(state, &event).await
    } else {
        module.run_job(state, job).await
    };
    match result {
        Ok(()) => Outcome::Done,
        Err(e) => Outcome::Failed(format!("{e:#}")),
    }
}

/// Väntetid före nästa försök: 5 s, 10 s, 20 s … högst en timme.
fn backoff(attempts: i32) -> Duration {
    let exp = u32::try_from(attempts.saturating_sub(1)).unwrap_or(0).min(10);
    Duration::from_secs(5 * 2u64.pow(exp)).min(Duration::from_secs(3600))
}

async fn finish(state: &AppState, job: &Job, outcome: Outcome) -> sqlx::Result<()> {
    match outcome {
        Outcome::Done | Outcome::Skipped => {
            let status = if matches!(outcome, Outcome::Done) { "done" } else { "skipped" };
            sqlx::query("UPDATE job SET status = $2, finished_at = now(), locked_until = NULL WHERE id = $1")
                .bind(job.id)
                .bind(status)
                .execute(&state.db)
                .await?;
        }
        Outcome::Failed(error) => {
            let give_up = job.is_last_attempt();
            if give_up {
                tracing::error!(job = job.id, module = %job.module_id, kind = %job.kind, %error, "jobbet gavs upp");
            } else {
                tracing::warn!(job = job.id, module = %job.module_id, kind = %job.kind, %error, "jobbet försöks igen");
            }
            sqlx::query(
                "UPDATE job SET status = $2, last_error = $3, locked_until = NULL,
                        run_at = now() + make_interval(secs => $4), finished_at = CASE WHEN $2 = 'failed' THEN now() END
                 WHERE id = $1",
            )
            .bind(job.id)
            .bind(if give_up { "failed" } else { "pending" })
            .bind(error.chars().take(2000).collect::<String>())
            .bind(backoff(job.attempts).as_secs_f64())
            .execute(&state.db)
            .await?;
        }
    }
    Ok(())
}

/// Gallring: klara jobb efter en vecka och händelser efter 90 dagar. Misslyckade jobb sparas
/// lika länge som händelserna, så att de går att felsöka.
async fn cleanup(state: &AppState) -> sqlx::Result<()> {
    sqlx::query(
        "DELETE FROM job WHERE status IN ('done', 'skipped') AND finished_at < now() - make_interval(days => $1)",
    )
    .bind(KEEP_JOBS_DAYS)
    .execute(&state.db)
    .await?;
    sqlx::query("DELETE FROM event WHERE occurred_at < now() - make_interval(days => $1)")
        .bind(KEEP_EVENTS_DAYS)
        .execute(&state.db)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_grows_and_is_capped() {
        assert_eq!(backoff(1), Duration::from_secs(5));
        assert_eq!(backoff(2), Duration::from_secs(10));
        assert_eq!(backoff(4), Duration::from_secs(40));
        assert_eq!(backoff(30), Duration::from_secs(3600));
    }
}
