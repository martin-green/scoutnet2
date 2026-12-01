-- Modul Fakturering (docs/moduler/fakturering.md), etapp 0: avgifter som data, en omgång per kår
-- och termin, fakturor med OCR och returkod, returpost och betalningar från BgMax.

-- Avgiftskomponenter per nivå (förbund, distrikt, kår), termin och avgiftsgrupp. En rad med
-- avgiftsgrupp gäller före raden utan (NULL = alla grupper) för samma nivå och benämning.
CREATE TABLE billing_fee (
    id         uuid PRIMARY KEY DEFAULT uuidv7(),
    body_id    uuid NOT NULL REFERENCES body (id) ON DELETE CASCADE,
    term_id    integer NOT NULL,
    label      text NOT NULL CHECK (char_length(label) BETWEEN 1 AND 60),
    fee_group  text,
    amount_ore integer NOT NULL CHECK (amount_ore BETWEEN 0 AND 1000000),
    UNIQUE NULLS NOT DISTINCT (body_id, term_id, label, fee_group)
);
CREATE INDEX billing_fee_term_idx ON billing_fee (term_id);

-- En omgång per kår, termin och typ. Den unika nyckeln gör att en omgång inte kan skapas två gånger.
CREATE TABLE billing_run (
    id            uuid PRIMARY KEY DEFAULT uuidv7(),
    group_id      uuid NOT NULL REFERENCES body (id) ON DELETE CASCADE,
    term_id       integer NOT NULL,
    kind          text NOT NULL DEFAULT 'ordinary' CHECK (kind IN ('ordinary')),
    cutoff        date NOT NULL,
    due_date      date NOT NULL,
    created_by    uuid REFERENCES account (id) ON DELETE SET NULL,
    created_at    timestamptz NOT NULL DEFAULT now(),
    invoice_count integer NOT NULL,
    total_ore     bigint NOT NULL,
    UNIQUE (group_id, term_id, kind)
);

CREATE SEQUENCE invoice_serial_seq;

CREATE TABLE invoice (
    id           uuid PRIMARY KEY DEFAULT uuidv7(),
    run_id       uuid NOT NULL REFERENCES billing_run (id) ON DELETE CASCADE,
    person_id    uuid NOT NULL REFERENCES person (id) ON DELETE CASCADE,
    group_id     uuid NOT NULL REFERENCES body (id) ON DELETE CASCADE,
    term_id      integer NOT NULL,
    fee_group    text,
    -- Betalaren: medlemmen eller vårdnadshavare 1. Inget personnummer.
    payer_name   text NOT NULL,
    -- Adressen som användes, så att returpost kan knytas till den.
    address_id   uuid REFERENCES person_address (id) ON DELETE SET NULL,
    address_text text NOT NULL DEFAULT '',
    -- `post`, `email`, `efaktura` eller `kivra` (mottagarens val).
    channel      text NOT NULL,
    amount_ore   integer NOT NULL CHECK (amount_ore > 0),
    paid_ore     integer NOT NULL DEFAULT 0,
    due_date     date NOT NULL,
    ocr          text NOT NULL UNIQUE,
    return_ref   text NOT NULL UNIQUE,
    status       text NOT NULL DEFAULT 'open' CHECK (status IN ('open', 'paid', 'credited')),
    paid_on      date,
    returned_at  timestamptz,
    created_at   timestamptz NOT NULL DEFAULT now(),
    UNIQUE (run_id, person_id)
);
CREATE INDEX invoice_person_idx ON invoice (person_id);
CREATE INDEX invoice_group_idx ON invoice (group_id, term_id);

CREATE TABLE invoice_line (
    invoice_id    uuid NOT NULL REFERENCES invoice (id) ON DELETE CASCADE,
    position      integer NOT NULL,
    owner_body_id uuid REFERENCES body (id) ON DELETE SET NULL,
    owner_name    text NOT NULL,
    label         text NOT NULL,
    amount_ore    integer NOT NULL,
    PRIMARY KEY (invoice_id, position)
);

-- Inlästa BgMax-filer. Samma fil kan inte läsas in två gånger.
CREATE TABLE bgmax_file (
    id          uuid PRIMARY KEY DEFAULT uuidv7(),
    filename    text NOT NULL,
    sha256      bytea NOT NULL UNIQUE,
    imported_by uuid REFERENCES account (id) ON DELETE SET NULL,
    imported_at timestamptz NOT NULL DEFAULT now(),
    payments    integer NOT NULL,
    matched     integer NOT NULL,
    deviations  integer NOT NULL,
    total_ore   bigint NOT NULL
);

CREATE TABLE payment (
    id            uuid PRIMARY KEY DEFAULT uuidv7(),
    invoice_id    uuid REFERENCES invoice (id) ON DELETE SET NULL,
    reference     text NOT NULL,
    amount_ore    bigint NOT NULL,
    paid_on       date NOT NULL,
    -- `bankgiro`, `fritidskortet` eller `manual`.
    source        text NOT NULL CHECK (source IN ('bankgiro', 'fritidskortet', 'manual')),
    payer         text NOT NULL DEFAULT '',
    bgmax_file_id uuid REFERENCES bgmax_file (id) ON DELETE SET NULL,
    serial        text NOT NULL DEFAULT '',
    -- `matched` (knuten till en faktura) eller `deviation` (avvikelse som kansliet hanterar).
    status        text NOT NULL CHECK (status IN ('matched', 'deviation')),
    note          text,
    created_at    timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX payment_invoice_idx ON payment (invoice_id);

CREATE TABLE return_mail (
    id         uuid PRIMARY KEY DEFAULT uuidv7(),
    invoice_id uuid NOT NULL REFERENCES invoice (id) ON DELETE CASCADE,
    address_id uuid REFERENCES person_address (id) ON DELETE SET NULL,
    scanned_by uuid REFERENCES account (id) ON DELETE SET NULL,
    scanned_at timestamptz NOT NULL DEFAULT now(),
    undone_at  timestamptz
);
CREATE INDEX return_mail_invoice_idx ON return_mail (invoice_id);
