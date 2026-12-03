ALTER TABLE kpis
    ADD COLUMN reviewer_id uuid,
    ADD COLUMN reviewer_revision bigint NOT NULL DEFAULT 1 CHECK (reviewer_revision > 0),
    ADD FOREIGN KEY (company_id, reviewer_id) REFERENCES employees(company_id, id);

ALTER TABLE kpi_assignments
    ADD COLUMN reviewer_override_id uuid,
    ADD FOREIGN KEY (company_id, reviewer_override_id) REFERENCES employees(company_id, id);

CREATE INDEX kpis_reviewer_idx ON kpis(company_id, reviewer_id) WHERE reviewer_id IS NOT NULL;
CREATE INDEX kpi_assignments_reviewer_idx ON kpi_assignments(company_id, reviewer_override_id)
    WHERE reviewer_override_id IS NOT NULL;
