CREATE TABLE goal_cycle_series (
    id uuid PRIMARY KEY,
    company_id uuid NOT NULL REFERENCES companies(id),
    anchor_start date NOT NULL,
    anchor_end date NOT NULL CHECK (anchor_end >= anchor_start),
    months integer NOT NULL CHECK (months IN (0, 1, 3, 6, 12)),
    interval_days integer NOT NULL CHECK (interval_days BETWEEN 0 AND 3650),
    name_template text NOT NULL CHECK (char_length(name_template) BETWEEN 1 AND 240),
    next_occurrence integer NOT NULL DEFAULT 1 CHECK (next_occurrence > 0),
    next_start date NOT NULL,
    paused boolean NOT NULL DEFAULT false,
    error text,
    UNIQUE (company_id, id),
    CHECK ((months = 0) <> (interval_days = 0))
);

ALTER TABLE goal_cycles ADD COLUMN series_id uuid,
    ADD FOREIGN KEY (company_id, series_id) REFERENCES goal_cycle_series(company_id, id),
    ADD UNIQUE (company_id, series_id, starts_on);

CREATE INDEX goal_cycle_series_due ON goal_cycle_series(next_start) WHERE NOT paused;
