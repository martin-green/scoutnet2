-- Modul E-postlistor (docs/moduler/epostlistor.md). Standardlistorna räknas fram när de används.
-- Här finns egna listor, utskick, bilagor och mottagare (arkivet som syns på Min profil).

CREATE TABLE mail_list (
    id          uuid PRIMARY KEY DEFAULT uuidv7(),
    body_id     uuid NOT NULL REFERENCES body (id) ON DELETE CASCADE,
    name        text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 80),
    -- Urval i medlemslistans filterspråk, t.ex. `status=active&troop_type=sparare`.
    query       text NOT NULL CHECK (char_length(query) <= 2000),
    audience    text NOT NULL CHECK (audience IN ('member', 'guardians', 'both')),
    created_by  uuid REFERENCES account (id) ON DELETE SET NULL,
    created_at  timestamptz NOT NULL DEFAULT now(),
    archived_at timestamptz
);
CREATE INDEX mail_list_body_idx ON mail_list (body_id) WHERE archived_at IS NULL;

CREATE TABLE mail_message (
    id                uuid PRIMARY KEY DEFAULT uuidv7(),
    body_id           uuid NOT NULL REFERENCES body (id) ON DELETE CASCADE,
    sender_account_id uuid REFERENCES account (id) ON DELETE SET NULL,
    sender_name       text NOT NULL,
    sender_email      text,
    from_name         text NOT NULL,
    from_address      text NOT NULL,
    list_keys         text[] NOT NULL,
    list_names        text[] NOT NULL,
    -- `information`, `kallelse` eller `nyhetsbrev` (avgör i målbilden om mottagaren kan välja bort).
    category          text NOT NULL CHECK (category IN ('information', 'kallelse', 'nyhetsbrev')),
    subject           text NOT NULL CHECK (char_length(subject) BETWEEN 1 AND 200),
    body_text         text NOT NULL CHECK (char_length(body_text) <= 50000),
    -- Testutskick till avsändaren själv. Syns inte i arkivet.
    is_test           boolean NOT NULL DEFAULT false,
    recipient_count   integer NOT NULL,
    created_at        timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX mail_message_body_idx ON mail_message (body_id, created_at DESC);

CREATE TABLE mail_attachment (
    id           uuid PRIMARY KEY DEFAULT uuidv7(),
    message_id   uuid NOT NULL REFERENCES mail_message (id) ON DELETE CASCADE,
    filename     text NOT NULL CHECK (char_length(filename) BETWEEN 1 AND 120),
    content_type text NOT NULL,
    size         integer NOT NULL,
    -- I prototypen i databasen. I målbilden i modulens fillagring efter virussökning.
    data         bytea NOT NULL
);
CREATE INDEX mail_attachment_message_idx ON mail_attachment (message_id);

CREATE TABLE mail_recipient (
    id                 bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    message_id         uuid NOT NULL REFERENCES mail_message (id) ON DELETE CASCADE,
    person_id          uuid REFERENCES person (id) ON DELETE SET NULL,
    guardian_person_id uuid REFERENCES person (id) ON DELETE SET NULL,
    child_id           uuid REFERENCES person (id) ON DELETE SET NULL,
    name               text NOT NULL,
    email              text NOT NULL,
    reasons            text[] NOT NULL,
    -- Fält som fylls i per mottagare.
    first_name         text NOT NULL DEFAULT '',
    child_name         text NOT NULL DEFAULT '',
    troop              text NOT NULL DEFAULT '',
    status             text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'sent', 'failed')),
    last_error         text,
    sent_at            timestamptz,
    UNIQUE (message_id, email)
);
CREATE INDEX mail_recipient_person_idx ON mail_recipient (person_id);
CREATE INDEX mail_recipient_guardian_idx ON mail_recipient (guardian_person_id);
CREATE INDEX mail_recipient_child_idx ON mail_recipient (child_id);
