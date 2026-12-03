CREATE TABLE goal_assignment_batches (
    company_id uuid NOT NULL REFERENCES companies(id),
    id uuid NOT NULL,
    revision bigint NOT NULL DEFAULT 1 CHECK (revision > 0),
    title text NOT NULL,
    description text NOT NULL,
    starts_on date NOT NULL,
    ends_on date NOT NULL CHECK (ends_on >= starts_on),
    measurement jsonb NOT NULL,
    reviewer_id uuid,
    submitted_at timestamptz,
    PRIMARY KEY (company_id,id),
    FOREIGN KEY (company_id,reviewer_id) REFERENCES employees(company_id,id)
);

CREATE TABLE goal_assignment_recipients (
    company_id uuid NOT NULL,
    batch_id uuid NOT NULL,
    employee_id uuid NOT NULL,
    target_override numeric,
    reviewer_override_id uuid,
    PRIMARY KEY (company_id,batch_id,employee_id),
    FOREIGN KEY (company_id,batch_id) REFERENCES goal_assignment_batches(company_id,id) ON DELETE CASCADE,
    FOREIGN KEY (company_id,employee_id) REFERENCES employees(company_id,id),
    FOREIGN KEY (company_id,reviewer_override_id) REFERENCES employees(company_id,id)
);

CREATE TABLE goal_assignment_recipient_updaters (
    company_id uuid NOT NULL,
    batch_id uuid NOT NULL,
    employee_id uuid NOT NULL,
    updater_id uuid NOT NULL,
    PRIMARY KEY (company_id,batch_id,employee_id,updater_id),
    FOREIGN KEY (company_id,batch_id,employee_id)
        REFERENCES goal_assignment_recipients(company_id,batch_id,employee_id) ON DELETE CASCADE,
    FOREIGN KEY (company_id,updater_id) REFERENCES employees(company_id,id)
);
