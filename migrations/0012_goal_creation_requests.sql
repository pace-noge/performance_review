CREATE TABLE goal_creation_requests (
    id uuid PRIMARY KEY,
    company_id uuid NOT NULL,
    submitter_id uuid NOT NULL,
    branch_id uuid,
    definition jsonb NOT NULL,
    status text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'approved', 'rejected')),
    current_stage integer NOT NULL DEFAULT 0 CHECK (current_stage >= 0),
    goal_id uuid,
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (company_id, id),
    CHECK ((status = 'approved') = (goal_id IS NOT NULL)),
    FOREIGN KEY (company_id, submitter_id) REFERENCES company_memberships(company_id, id),
    FOREIGN KEY (company_id, branch_id) REFERENCES branches(company_id, id),
    FOREIGN KEY (company_id, goal_id) REFERENCES goals(company_id, id)
);

CREATE TABLE goal_creation_request_stages (
    company_id uuid NOT NULL,
    request_id uuid NOT NULL,
    stage integer NOT NULL CHECK (stage >= 0),
    all_required boolean NOT NULL,
    PRIMARY KEY (company_id, request_id, stage),
    FOREIGN KEY (company_id, request_id) REFERENCES goal_creation_requests(company_id, id)
);

CREATE TABLE goal_creation_request_approvers (
    company_id uuid NOT NULL,
    request_id uuid NOT NULL,
    stage integer NOT NULL,
    employee_id uuid NOT NULL,
    approved boolean,
    decided_by uuid,
    decided_at timestamptz,
    PRIMARY KEY (company_id, request_id, stage, employee_id),
    FOREIGN KEY (company_id, request_id, stage) REFERENCES goal_creation_request_stages(company_id, request_id, stage),
    FOREIGN KEY (company_id, employee_id) REFERENCES employees(company_id, id),
    FOREIGN KEY (company_id, decided_by) REFERENCES company_memberships(company_id, id),
    CHECK ((approved IS NULL) = (decided_by IS NULL) AND (approved IS NULL) = (decided_at IS NULL))
);
