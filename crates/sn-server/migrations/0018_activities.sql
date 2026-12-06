-- Modul Aktiviteter (docs/moduler/aktiviteter.md), etapp 0: arrangemang med målgrupp, pass,
-- avbokningsregler, anmälan med väntelista och incheckning.

CREATE TABLE activity (
    id                 uuid PRIMARY KEY DEFAULT uuidv7(),
    organizer_id       uuid NOT NULL REFERENCES body (id) ON DELETE CASCADE,
    name               text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 120),
    description        text NOT NULL DEFAULT '' CHECK (char_length(description) <= 5000),
    kind               text NOT NULL CHECK (kind IN ('hike', 'camp', 'course', 'event')),
    starts_at          timestamptz NOT NULL,
    ends_at            timestamptz NOT NULL CHECK (ends_at >= starts_at),
    location           text NOT NULL DEFAULT '',
    closes_at          timestamptz NOT NULL,
    capacity           integer CHECK (capacity > 0),
    fee_ore            integer NOT NULL DEFAULT 0 CHECK (fee_ore >= 0),
    -- Målgrupp. Tomma listor: alla i arrangörens kedja.
    target_troop_types text[] NOT NULL DEFAULT '{}',
    target_roles       text[] NOT NULL DEFAULT '{}',
    min_age            integer,
    max_age            integer,
    -- Avbokningsregler: [{"from": "2026-12-05", "fee_pct": 50}]. Efter datumet tas andelen ut.
    cancellation       jsonb NOT NULL DEFAULT '[]',
    created_by         uuid REFERENCES account (id) ON DELETE SET NULL,
    created_at         timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX activity_organizer_idx ON activity (organizer_id);
CREATE INDEX activity_starts_idx ON activity (starts_at);

-- Pass och programpunkter.
CREATE TABLE activity_session (
    id          uuid PRIMARY KEY DEFAULT uuidv7(),
    activity_id uuid NOT NULL REFERENCES activity (id) ON DELETE CASCADE,
    name        text NOT NULL,
    starts_at   timestamptz NOT NULL,
    ends_at     timestamptz NOT NULL,
    capacity    integer CHECK (capacity > 0),
    leader      text NOT NULL DEFAULT ''
);
CREATE INDEX activity_session_activity_idx ON activity_session (activity_id);

CREATE TABLE registration (
    id            uuid PRIMARY KEY DEFAULT uuidv7(),
    activity_id   uuid NOT NULL REFERENCES activity (id) ON DELETE CASCADE,
    person_id     uuid NOT NULL REFERENCES person (id) ON DELETE CASCADE,
    registered_by uuid REFERENCES account (id) ON DELETE SET NULL,
    -- `registered`, `waitlist` eller `cancelled`.
    status        text NOT NULL CHECK (status IN ('registered', 'waitlist', 'cancelled')),
    food          text NOT NULL DEFAULT '' CHECK (char_length(food) <= 300),
    session_ids   uuid[] NOT NULL DEFAULT '{}',
    -- Avgift efter avbokningsregeln vid avanmälan (öre).
    cancel_fee_ore integer,
    created_at    timestamptz NOT NULL DEFAULT now(),
    cancelled_at  timestamptz,
    checked_in_at timestamptz,
    UNIQUE (activity_id, person_id)
);
CREATE INDEX registration_person_idx ON registration (person_id);
