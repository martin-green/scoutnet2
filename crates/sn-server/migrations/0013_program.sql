-- Modul Märken och programmet (docs/moduler/marken.md). Programmet är data: kartor, steg, vägar
-- och märken läggs in av förbundet. Spelreglerna finns i src/modules/program/.

CREATE TABLE program_map (
    id             uuid PRIMARY KEY DEFAULT uuidv7(),
    key            text NOT NULL UNIQUE CHECK (key ~ '^[a-z0-9][a-z0-9-]{1,59}$'),
    name           text NOT NULL,
    description    text NOT NULL DEFAULT '',
    -- Grenar (avdelningstyper) som använder kartan.
    troop_types    text[] NOT NULL,
    -- Koordinatsystem för stegens positioner.
    width          integer NOT NULL CHECK (width BETWEEN 100 AND 4000),
    height         integer NOT NULL CHECK (height BETWEEN 100 AND 4000),
    -- Bakgrunden som SVG. Visas som bild (<image>), så att skript i den aldrig körs.
    background_svg text NOT NULL DEFAULT '' CHECK (octet_length(background_svg) <= 200000)
);

CREATE TABLE program_badge (
    id          uuid PRIMARY KEY DEFAULT uuidv7(),
    map_id      uuid NOT NULL REFERENCES program_map (id) ON DELETE CASCADE,
    key         text NOT NULL,
    name        text NOT NULL,
    description text NOT NULL DEFAULT '',
    color       text NOT NULL CHECK (color ~ '^#[0-9a-fA-F]{6}$'),
    -- Antal klara steg som krävs. NULL: alla märkets steg.
    required    integer CHECK (required > 0),
    UNIQUE (map_id, key)
);

CREATE TABLE program_step (
    id          uuid PRIMARY KEY DEFAULT uuidv7(),
    map_id      uuid NOT NULL REFERENCES program_map (id) ON DELETE CASCADE,
    key         text NOT NULL,
    name        text NOT NULL,
    description text NOT NULL DEFAULT '',
    badge_id    uuid REFERENCES program_badge (id) ON DELETE SET NULL,
    x           integer NOT NULL,
    y           integer NOT NULL,
    -- Spelregel: närvaro på ett möte med steget räcker, eller ledaren godkänner.
    completion  text NOT NULL CHECK (completion IN ('attendance', 'leader')),
    UNIQUE (map_id, key)
);
CREATE INDEX program_step_badge_idx ON program_step (badge_id);

-- Vägar på kartan. Ett steg öppnas när ett steg med väg till det är klart.
CREATE TABLE program_path (
    from_step uuid NOT NULL REFERENCES program_step (id) ON DELETE CASCADE,
    to_step   uuid NOT NULL REFERENCES program_step (id) ON DELETE CASCADE,
    PRIMARY KEY (from_step, to_step),
    CHECK (from_step <> to_step)
);

-- Möten (modulen Närvaro) som genomför ett steg.
CREATE TABLE program_meeting_step (
    meeting_id uuid NOT NULL REFERENCES meeting (id) ON DELETE CASCADE,
    step_id    uuid NOT NULL REFERENCES program_step (id) ON DELETE CASCADE,
    PRIMARY KEY (meeting_id, step_id)
);
CREATE INDEX program_meeting_step_step_idx ON program_meeting_step (step_id);

CREATE TABLE program_progress (
    person_id   uuid NOT NULL REFERENCES person (id) ON DELETE CASCADE,
    step_id     uuid NOT NULL REFERENCES program_step (id) ON DELETE CASCADE,
    -- `done` (klart) eller `pending` (väntar på att ledaren godkänner).
    status      text NOT NULL CHECK (status IN ('done', 'pending')),
    -- Varifrån avprickningen kom: närvaro på ett möte, ledaren eller scouten själv.
    source      text NOT NULL CHECK (source IN ('attendance', 'leader', 'scout')),
    meeting_id  uuid REFERENCES meeting (id) ON DELETE SET NULL,
    recorded_by uuid REFERENCES account (id) ON DELETE SET NULL,
    recorded_at timestamptz NOT NULL DEFAULT now(),
    approved_by uuid REFERENCES account (id) ON DELETE SET NULL,
    approved_at timestamptz,
    PRIMARY KEY (person_id, step_id)
);
CREATE INDEX program_progress_meeting_idx ON program_progress (meeting_id);

CREATE TABLE program_badge_earned (
    person_id uuid NOT NULL REFERENCES person (id) ON DELETE CASCADE,
    badge_id  uuid NOT NULL REFERENCES program_badge (id) ON DELETE CASCADE,
    earned_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (person_id, badge_id)
);
