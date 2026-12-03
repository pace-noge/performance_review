CREATE TABLE review_cycles (
    id uuid PRIMARY KEY,
    company_id uuid NOT NULL REFERENCES companies(id),
    name text NOT NULL CHECK (char_length(btrim(name)) BETWEEN 1 AND 120),
    defaults jsonb NOT NULL,
    revision bigint NOT NULL DEFAULT 1 CHECK (revision > 0),
    UNIQUE (company_id, id)
);
CREATE UNIQUE INDEX review_cycle_name ON review_cycles(company_id, lower(name));

CREATE TABLE review_periods (
    id uuid PRIMARY KEY,
    company_id uuid NOT NULL,
    cycle_id uuid NOT NULL,
    name text NOT NULL CHECK (char_length(btrim(name)) BETWEEN 1 AND 120),
    evaluation_start date NOT NULL,
    evaluation_end date NOT NULL CHECK (evaluation_end >= evaluation_start),
    config jsonb NOT NULL,
    state text NOT NULL DEFAULT 'draft' CHECK (state IN ('draft','open','closed')),
    revision bigint NOT NULL DEFAULT 1 CHECK (revision > 0),
    UNIQUE (company_id, id),
    FOREIGN KEY (company_id, cycle_id) REFERENCES review_cycles(company_id,id)
);
CREATE UNIQUE INDEX review_period_name ON review_periods(company_id,cycle_id,lower(name));
CREATE INDEX review_period_list ON review_periods(company_id,cycle_id,evaluation_start DESC,id);
