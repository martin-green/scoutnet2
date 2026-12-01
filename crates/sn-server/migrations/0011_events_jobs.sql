-- Händelser (transaktionell outbox) och jobbkö, utbyggnadspunkter i kärnan för moduler
-- (docs/06-moduler.md, avsnitt 4.2 och 7). Se src/events.rs och src/jobs.rs.

-- En händelse sparas i samma transaktion som ändringen. Den innehåller id:n och namn på ändrade
-- fält, aldrig känsliga värden (planen 6.3). Gallras efter 90 dagar.
CREATE TABLE event (
    id               bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    -- `område.händelse`, t.ex. `placement.changed`. Modulernas börjar med modulens id.
    kind             text NOT NULL CHECK (kind ~ '^[a-z][a-z_]*\.[a-z][a-z_.]*$'),
    subject_type     text NOT NULL,
    subject_id       uuid NOT NULL,
    -- Enheten som händelsen gäller. Styr vilka moduler som får den och vem som får se den.
    body_id          uuid REFERENCES body (id) ON DELETE SET NULL,
    body_path        ltree,
    data             jsonb NOT NULL DEFAULT '{}',
    actor_account_id uuid REFERENCES account (id) ON DELETE SET NULL,
    occurred_at      timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX event_body_path_idx ON event USING gist (body_path);
CREATE INDEX event_occurred_idx ON event (occurred_at);

-- Jobbkön. Hämtas med FOR UPDATE SKIP LOCKED, så att flera instanser kan dela på den.
CREATE TABLE job (
    id           bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    module_id    text NOT NULL CHECK (module_id ~ '^[a-z][a-z_]{1,39}$'),
    -- `event` för en händelse, annars jobbets namn i modulen.
    kind         text NOT NULL,
    event_id     bigint REFERENCES event (id) ON DELETE CASCADE,
    payload      jsonb NOT NULL DEFAULT '{}',
    status       text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'running', 'done', 'skipped', 'failed')),
    attempts     integer NOT NULL DEFAULT 0,
    max_attempts integer NOT NULL DEFAULT 8,
    run_at       timestamptz NOT NULL DEFAULT now(),
    locked_until timestamptz,
    last_error   text,
    created_at   timestamptz NOT NULL DEFAULT now(),
    finished_at  timestamptz,
    CHECK ((kind = 'event') = (event_id IS NOT NULL))
);
CREATE INDEX job_due_idx ON job (run_at, id) WHERE status = 'pending';
CREATE INDEX job_running_idx ON job (locked_until) WHERE status = 'running';
CREATE INDEX job_event_idx ON job (event_id);

-- Modulernas schemalagda jobb. Raden uppdateras villkorligt, så bara en instans köar varje körning.
CREATE TABLE job_schedule (
    module_id   text NOT NULL,
    name        text NOT NULL,
    next_run_at timestamptz NOT NULL,
    last_run_at timestamptz,
    PRIMARY KEY (module_id, name)
);
