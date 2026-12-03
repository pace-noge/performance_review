CREATE TABLE review_period_series (
    id uuid PRIMARY KEY,
    company_id uuid NOT NULL,
    cycle_id uuid NOT NULL,
    anchor jsonb NOT NULL,
    recurrence jsonb NOT NULL,
    next_occurrence integer NOT NULL DEFAULT 1 CHECK (next_occurrence > 0),
    next_generation date NOT NULL,
    paused boolean NOT NULL DEFAULT false,
    error text,
    UNIQUE(company_id,cycle_id,id),
    FOREIGN KEY (company_id,cycle_id) REFERENCES review_cycles(company_id,id)
);
ALTER TABLE review_periods ADD COLUMN series_id uuid,
    ADD FOREIGN KEY (company_id,cycle_id,series_id) REFERENCES review_period_series(company_id,cycle_id,id),
    ADD UNIQUE(company_id,series_id,evaluation_start);
CREATE INDEX review_period_series_due ON review_period_series(next_generation) WHERE NOT paused;
