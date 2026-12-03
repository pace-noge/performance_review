ALTER TABLE kpis ADD COLUMN submitted_at timestamptz;

CREATE TABLE kpi_branch_requests (
    company_id uuid NOT NULL,
    kpi_id uuid NOT NULL,
    branch_id uuid NOT NULL,
    submitted_by uuid NOT NULL,
    status text NOT NULL CHECK (status IN ('pending', 'active', 'rejected')),
    parallel boolean NOT NULL,
    PRIMARY KEY (company_id, kpi_id, branch_id),
    FOREIGN KEY (company_id, kpi_id) REFERENCES kpis(company_id, id),
    FOREIGN KEY (company_id, branch_id) REFERENCES branches(company_id, id),
    FOREIGN KEY (company_id, submitted_by) REFERENCES company_memberships(company_id, id)
);

ALTER TABLE kpi_assignments
    ADD COLUMN branch_id uuid,
    ADD COLUMN submitted_target numeric,
    ADD FOREIGN KEY (company_id, kpi_id, branch_id)
        REFERENCES kpi_branch_requests(company_id, kpi_id, branch_id),
    ADD CHECK ((branch_id IS NULL) = (submitted_target IS NULL));

CREATE TABLE kpi_branch_stages (
    company_id uuid NOT NULL,
    kpi_id uuid NOT NULL,
    branch_id uuid NOT NULL,
    stage integer NOT NULL,
    all_required boolean NOT NULL,
    PRIMARY KEY (company_id, kpi_id, branch_id, stage),
    FOREIGN KEY (company_id, kpi_id, branch_id)
        REFERENCES kpi_branch_requests(company_id, kpi_id, branch_id)
);

CREATE TABLE kpi_branch_approvers (
    company_id uuid NOT NULL,
    kpi_id uuid NOT NULL,
    branch_id uuid NOT NULL,
    stage integer NOT NULL,
    employee_id uuid NOT NULL,
    PRIMARY KEY (company_id, kpi_id, branch_id, stage, employee_id),
    FOREIGN KEY (company_id, kpi_id, branch_id, stage)
        REFERENCES kpi_branch_stages(company_id, kpi_id, branch_id, stage),
    FOREIGN KEY (company_id, employee_id) REFERENCES employees(company_id, id)
);
