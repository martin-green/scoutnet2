-- Modul Statsbidrag (docs/moduler/statsbidrag.md), etapp 0. Reglerna per bidragsår finns i
-- src/modules/state_grant/rules.rs (förra årets belopp, påhittade i prototypen).

-- Kårens val av nivå för medlemsföreningarna.
CREATE TABLE state_grant_choice (
    group_id   uuid NOT NULL REFERENCES body (id) ON DELETE CASCADE,
    year       integer NOT NULL,
    level      text NOT NULL CHECK (level IN ('group', 'troop', 'patrol')),
    chosen_by  uuid REFERENCES account (id) ON DELETE SET NULL,
    chosen_at  timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (group_id, year)
);

-- Låst ögonblicksbild per kår och år (31 december). Kan inte ändras.
CREATE TABLE state_grant_snapshot (
    group_id   uuid NOT NULL REFERENCES body (id) ON DELETE CASCADE,
    year       integer NOT NULL,
    person_id  uuid NOT NULL REFERENCES person (id) ON DELETE CASCADE,
    birth_year integer NOT NULL,
    troop_id   uuid,
    patrol_id  uuid,
    is_leader  boolean NOT NULL,
    confirmed  boolean NOT NULL,
    taken_at   timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (group_id, year, person_id)
);

-- Årsmöte för en medlemsförening (kår, avdelning eller patrull).
CREATE TABLE state_grant_meeting (
    id              uuid PRIMARY KEY DEFAULT uuidv7(),
    body_id         uuid NOT NULL REFERENCES body (id) ON DELETE CASCADE,
    year            integer NOT NULL,
    held_on         date NOT NULL DEFAULT current_date,
    present         uuid[] NOT NULL DEFAULT '{}',
    chair_id        uuid REFERENCES person (id) ON DELETE SET NULL,
    secretary_id    uuid REFERENCES person (id) ON DELETE SET NULL,
    adjuster_ids    uuid[] NOT NULL DEFAULT '{}',
    bylaws_accepted boolean NOT NULL DEFAULT false,
    -- Val: patrulledare, vice, revisor (person-id).
    elections       jsonb NOT NULL DEFAULT '{}',
    report          text NOT NULL DEFAULT '' CHECK (char_length(report) <= 5000),
    audit           text NOT NULL DEFAULT '' CHECK (char_length(audit) <= 2000),
    decisions       text NOT NULL DEFAULT '' CHECK (char_length(decisions) <= 5000),
    status          text NOT NULL DEFAULT 'draft' CHECK (status IN ('draft', 'signed')),
    -- Hash av protokollet när det justerades. Ändras protokollet krävs ny justering.
    protocol_sha256 bytea,
    created_by      uuid REFERENCES account (id) ON DELETE SET NULL,
    created_at      timestamptz NOT NULL DEFAULT now(),
    UNIQUE (body_id, year)
);

-- Underskrift med ScoutID: vem, när, inloggningsnivå och protokollets hash.
CREATE TABLE state_grant_signature (
    meeting_id      uuid NOT NULL REFERENCES state_grant_meeting (id) ON DELETE CASCADE,
    account_id      uuid NOT NULL REFERENCES account (id) ON DELETE CASCADE,
    name            text NOT NULL,
    role            text NOT NULL,
    auth_level      text NOT NULL,
    protocol_sha256 bytea NOT NULL,
    signed_at       timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (meeting_id, account_id)
);

CREATE TABLE state_grant_application (
    group_id     uuid NOT NULL REFERENCES body (id) ON DELETE CASCADE,
    year         integer NOT NULL,
    level        text NOT NULL,
    status       text NOT NULL DEFAULT 'submitted' CHECK (status IN ('submitted', 'approved')),
    associations integer NOT NULL,
    members      integer NOT NULL,
    estimate_ore bigint NOT NULL,
    submitted_by uuid REFERENCES account (id) ON DELETE SET NULL,
    submitted_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (group_id, year)
);
