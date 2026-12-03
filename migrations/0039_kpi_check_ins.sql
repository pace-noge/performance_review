ALTER TABLE kpis ADD COLUMN progress_mode text NOT NULL DEFAULT 'latest_value'
    CHECK (progress_mode IN ('latest_value', 'accumulate'));

CREATE SEQUENCE kpi_updater_revision_seq;
ALTER TABLE kpi_assignments ADD COLUMN updater_revision bigint NOT NULL DEFAULT nextval('kpi_updater_revision_seq')
    CHECK (updater_revision > 0);

CREATE TABLE kpi_progress_updaters (
    company_id uuid NOT NULL,
    kpi_id uuid NOT NULL,
    employee_id uuid NOT NULL,
    updater_id uuid NOT NULL,
    PRIMARY KEY (company_id, kpi_id, employee_id, updater_id),
    FOREIGN KEY (company_id, kpi_id, employee_id)
        REFERENCES kpi_assignments(company_id, kpi_id, employee_id) ON DELETE CASCADE,
    FOREIGN KEY (company_id, updater_id) REFERENCES employees(company_id, id)
);

INSERT INTO kpi_progress_updaters (company_id,kpi_id,employee_id,updater_id)
SELECT company_id,kpi_id,employee_id,employee_id FROM kpi_assignments;

CREATE INDEX kpi_progress_updaters_actor ON kpi_progress_updaters(company_id,updater_id,kpi_id,employee_id);

CREATE TABLE kpi_check_ins (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    company_id uuid NOT NULL,
    kpi_id uuid NOT NULL,
    employee_id uuid NOT NULL,
    author_id uuid NOT NULL,
    actual numeric NOT NULL,
    effective_on date NOT NULL,
    recorded_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    target_revision bigint NOT NULL CHECK (target_revision > 0),
    target numeric NOT NULL,
    note text,
    evidence_url text,
    FOREIGN KEY (company_id,kpi_id,employee_id)
        REFERENCES kpi_assignments(company_id,kpi_id,employee_id),
    FOREIGN KEY (company_id,author_id) REFERENCES employees(company_id,id)
);

CREATE INDEX kpi_check_ins_history ON kpi_check_ins(company_id,kpi_id,employee_id,effective_on DESC,id DESC);
