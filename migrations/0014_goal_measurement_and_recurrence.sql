ALTER TABLE goal_key_results ADD COLUMN is_goal_measurement boolean NOT NULL DEFAULT false;
ALTER TABLE goal_key_results ADD CHECK (NOT is_goal_measurement OR measurement IS NOT NULL);
CREATE UNIQUE INDEX goal_single_direct_measurement ON goal_key_results(company_id,goal_id)
    WHERE is_goal_measurement;

CREATE TABLE goal_series (
    company_id uuid NOT NULL,
    initial_goal_id uuid NOT NULL,
    frequency text NOT NULL CHECK (frequency IN ('custom','daily','monthly','semiannual','yearly')),
    anchor_date date NOT NULL,
    next_start date NOT NULL CHECK (next_start > anchor_date),
    next_scheduled_on date NOT NULL CHECK (next_scheduled_on = next_start - 1),
    enabled boolean NOT NULL DEFAULT true,
    PRIMARY KEY (company_id,initial_goal_id),
    FOREIGN KEY (company_id,initial_goal_id) REFERENCES goals(company_id,id)
);
CREATE INDEX goal_series_due ON goal_series(next_scheduled_on) WHERE enabled;
