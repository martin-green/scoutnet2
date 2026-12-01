-- Utbyggnadspunkter i kärnan för modulerna (docs/06-moduler.md, avsnitt 13):
-- kontaktuppgifters status och bekräftat medlemskap per termin. Modulerna skriver via kärnans
-- tjänster i src/services.rs, aldrig direkt i tabellerna.

-- En adress som inte fungerar (returpost). Markeringen tas bort när adressen rättas.
ALTER TABLE person_address
    ADD COLUMN invalid_since  date,
    ADD COLUMN invalid_reason text;

-- Bekräftat medlemskap per termin: betald avgift (Fakturering) eller avgiftsbefriad och bekräftad
-- (Statsbidrag). Statsbidrag och Statistik läser det.
CREATE TABLE membership_term (
    person_id    uuid NOT NULL REFERENCES person (id) ON DELETE CASCADE,
    group_id     uuid NOT NULL REFERENCES body (id) ON DELETE CASCADE,
    term_id      integer NOT NULL,
    confirmed_on date NOT NULL,
    -- `payment`, `exempt` eller `manual`.
    source       text NOT NULL CHECK (source IN ('payment', 'exempt', 'manual')),
    PRIMARY KEY (person_id, group_id, term_id)
);
CREATE INDEX membership_term_group_idx ON membership_term (group_id, term_id);
