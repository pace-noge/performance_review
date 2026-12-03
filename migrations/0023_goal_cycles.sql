CREATE TABLE goal_cycles (
    id uuid PRIMARY KEY,
    company_id uuid NOT NULL REFERENCES companies(id),
    name text NOT NULL CHECK (char_length(btrim(name)) BETWEEN 1 AND 120),
    starts_on date NOT NULL,
    ends_on date NOT NULL CHECK (ends_on >= starts_on),
    archived boolean NOT NULL DEFAULT false,
    UNIQUE(company_id,id)
);
CREATE UNIQUE INDEX goal_cycles_name ON goal_cycles(company_id,lower(name)) WHERE NOT archived;
ALTER TABLE goals ADD COLUMN cycle_id uuid,
    ADD FOREIGN KEY (company_id,cycle_id) REFERENCES goal_cycles(company_id,id);
CREATE INDEX goals_cycle_list ON goals(company_id,cycle_id,ends_on DESC,id);
