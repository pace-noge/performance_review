CREATE TABLE approval_policies (
    id uuid PRIMARY KEY,
    company_id uuid NOT NULL REFERENCES companies(id),
    branch_id uuid,
    workflow text NOT NULL,
    enabled boolean NOT NULL,
    UNIQUE (company_id, id),
    UNIQUE NULLS NOT DISTINCT (company_id, branch_id, workflow),
    FOREIGN KEY (company_id, branch_id) REFERENCES branches(company_id, id)
);
CREATE TABLE approval_policy_stages (
    company_id uuid NOT NULL,
    policy_id uuid NOT NULL,
    stage integer NOT NULL CHECK (stage >= 0),
    all_required boolean NOT NULL,
    PRIMARY KEY (company_id, policy_id, stage),
    FOREIGN KEY (company_id, policy_id) REFERENCES approval_policies(company_id, id) ON DELETE CASCADE
);
CREATE TABLE approval_policy_selectors (
    company_id uuid NOT NULL,
    policy_id uuid NOT NULL,
    stage integer NOT NULL,
    ordinal integer NOT NULL CHECK (ordinal >= 0),
    kind text NOT NULL,
    employee_id uuid,
    job_id uuid,
    position_id uuid,
    PRIMARY KEY (company_id, policy_id, stage, ordinal),
    FOREIGN KEY (company_id, policy_id, stage) REFERENCES approval_policy_stages(company_id, policy_id, stage) ON DELETE CASCADE,
    FOREIGN KEY (company_id, employee_id) REFERENCES employees(company_id, id),
    FOREIGN KEY (company_id, job_id) REFERENCES jobs(company_id, id),
    FOREIGN KEY (company_id, position_id) REFERENCES positions(company_id, id),
    CHECK (
        (kind = 'manager' AND employee_id IS NULL AND job_id IS NULL AND position_id IS NULL)
        OR (kind = 'employee' AND employee_id IS NOT NULL AND job_id IS NULL AND position_id IS NULL)
        OR (kind = 'job' AND employee_id IS NULL AND job_id IS NOT NULL AND position_id IS NULL)
        OR (kind = 'position' AND employee_id IS NULL AND job_id IS NULL AND position_id IS NOT NULL)
    )
);
