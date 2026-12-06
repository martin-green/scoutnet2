-- Modul Integrationer: webhooks till kårens egna system (planen 6.3). Händelser från outboxen
-- (0011) skickas som signerade POST-anrop enligt Standard Webhooks, med återförsök i jobbkön.

CREATE TABLE webhook_endpoint (
    id          uuid PRIMARY KEY DEFAULT uuidv7(),
    body_id     uuid NOT NULL REFERENCES body (id) ON DELETE CASCADE,
    url         text NOT NULL CHECK (char_length(url) <= 500),
    description text NOT NULL DEFAULT '' CHECK (char_length(description) <= 80),
    -- Händelsetyper som skickas. Tom lista: alla.
    events      text[] NOT NULL DEFAULT '{}',
    -- Nyckeln som anropen signeras med (`whsec_…`). Mottagaren behöver den för att kontrollera
    -- signaturen, så den kan inte hashas. I produktion krypteras den med en nyckel i Key Vault (planen 7.4).
    secret      text NOT NULL,
    created_by  uuid REFERENCES account (id) ON DELETE SET NULL,
    created_at  timestamptz NOT NULL DEFAULT now(),
    revoked_at  timestamptz
);
CREATE INDEX webhook_endpoint_body_idx ON webhook_endpoint (body_id) WHERE revoked_at IS NULL;

-- En leverans per mottagare och händelse. Gallras efter 30 dagar (schemalagt jobb i modulen).
CREATE TABLE webhook_delivery (
    id              bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    endpoint_id     uuid NOT NULL REFERENCES webhook_endpoint (id) ON DELETE CASCADE,
    event_id        bigint NOT NULL REFERENCES event (id) ON DELETE CASCADE,
    status          text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'delivered', 'failed', 'cancelled')),
    attempts        integer NOT NULL DEFAULT 0,
    response_status integer,
    duration_ms     integer,
    last_error      text,
    created_at      timestamptz NOT NULL DEFAULT now(),
    finished_at     timestamptz,
    UNIQUE (endpoint_id, event_id)
);
CREATE INDEX webhook_delivery_created_idx ON webhook_delivery (created_at);
