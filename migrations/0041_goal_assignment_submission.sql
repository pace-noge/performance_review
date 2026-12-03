CREATE TABLE goal_assignment_branches (
    company_id uuid NOT NULL,
    batch_id uuid NOT NULL,
    branch_id uuid NOT NULL,
    submitted_by uuid NOT NULL,
    status text NOT NULL CHECK (status IN ('pending', 'active', 'rejected')),
    parallel boolean NOT NULL,
    PRIMARY KEY (company_id,batch_id,branch_id),
    FOREIGN KEY (company_id,batch_id) REFERENCES goal_assignment_batches(company_id,id),
    FOREIGN KEY (company_id,branch_id) REFERENCES branches(company_id,id),
    FOREIGN KEY (company_id,submitted_by) REFERENCES company_memberships(company_id,id)
);

ALTER TABLE goal_assignment_recipients
    ADD COLUMN branch_id uuid,
    ADD COLUMN goal_id uuid,
    ADD UNIQUE (company_id,goal_id),
    ADD FOREIGN KEY (company_id,goal_id) REFERENCES goals(company_id,id),
    ADD FOREIGN KEY (company_id,batch_id,branch_id) REFERENCES goal_assignment_branches(company_id,batch_id,branch_id),
    ADD CHECK (goal_id IS NULL OR branch_id IS NOT NULL);

CREATE TABLE goal_assignment_stages (
    company_id uuid NOT NULL,
    batch_id uuid NOT NULL,
    branch_id uuid NOT NULL,
    stage integer NOT NULL CHECK (stage >= 0),
    all_required boolean NOT NULL,
    PRIMARY KEY (company_id,batch_id,branch_id,stage),
    FOREIGN KEY (company_id,batch_id,branch_id) REFERENCES goal_assignment_branches(company_id,batch_id,branch_id)
);

CREATE TABLE goal_assignment_approvers (
    company_id uuid NOT NULL,
    batch_id uuid NOT NULL,
    branch_id uuid NOT NULL,
    stage integer NOT NULL,
    employee_id uuid NOT NULL,
    PRIMARY KEY (company_id,batch_id,branch_id,stage,employee_id),
    FOREIGN KEY (company_id,batch_id,branch_id,stage) REFERENCES goal_assignment_stages(company_id,batch_id,branch_id,stage),
    FOREIGN KEY (company_id,employee_id) REFERENCES employees(company_id,id)
);
