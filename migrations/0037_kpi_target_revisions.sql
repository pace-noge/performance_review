ALTER TABLE kpi_assignments
    ADD COLUMN target_revision bigint NOT NULL DEFAULT 1 CHECK (target_revision > 0);

CREATE TABLE kpi_target_revisions (
    company_id uuid NOT NULL,
    id uuid NOT NULL,
    kpi_id uuid NOT NULL,
    employee_id uuid NOT NULL,
    branch_id uuid NOT NULL,
    submitted_by uuid NOT NULL,
    expected_revision bigint NOT NULL CHECK (expected_revision > 0),
    previous_target numeric NOT NULL,
    proposed_target numeric NOT NULL,
    proposed_override numeric,
    status text NOT NULL CHECK (status IN ('pending', 'applied', 'rejected')),
    parallel boolean NOT NULL,
    current_stage integer NOT NULL DEFAULT 0 CHECK (current_stage >= 0),
    submitted_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (company_id, id),
    FOREIGN KEY (company_id, kpi_id, employee_id)
        REFERENCES kpi_assignments(company_id, kpi_id, employee_id),
    FOREIGN KEY (company_id, kpi_id, branch_id)
        REFERENCES kpi_branch_requests(company_id, kpi_id, branch_id),
    FOREIGN KEY (company_id, submitted_by)
        REFERENCES company_memberships(company_id, id)
);

CREATE UNIQUE INDEX kpi_target_revisions_pending
    ON kpi_target_revisions(company_id, kpi_id, employee_id) WHERE status = 'pending';

CREATE TABLE kpi_target_revision_stages (
    company_id uuid NOT NULL,
    revision_id uuid NOT NULL,
    stage integer NOT NULL CHECK (stage >= 0),
    all_required boolean NOT NULL,
    passed boolean NOT NULL DEFAULT false,
    PRIMARY KEY (company_id, revision_id, stage),
    FOREIGN KEY (company_id, revision_id) REFERENCES kpi_target_revisions(company_id, id)
);

CREATE TABLE kpi_target_revision_approvers (
    company_id uuid NOT NULL,
    revision_id uuid NOT NULL,
    stage integer NOT NULL,
    employee_id uuid NOT NULL,
    vote text CHECK (vote IN ('approved', 'rejected')),
    voted_at timestamptz,
    PRIMARY KEY (company_id, revision_id, stage, employee_id),
    FOREIGN KEY (company_id, revision_id, stage)
        REFERENCES kpi_target_revision_stages(company_id, revision_id, stage),
    FOREIGN KEY (company_id, employee_id) REFERENCES employees(company_id, id),
    CHECK ((vote IS NULL) = (voted_at IS NULL))
);
