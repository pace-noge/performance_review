CREATE TABLE review_reviewer_choices (
    company_id uuid NOT NULL,
    period_id uuid NOT NULL,
    employee_id uuid NOT NULL,
    reviewer_id uuid NOT NULL,
    role text NOT NULL CHECK (role IN ('manager','peer','evaluator')),
    required boolean NOT NULL DEFAULT true,
    status text NOT NULL CHECK (status IN ('direct','pending','approved','declined')),
    actor_membership_id uuid NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (company_id,period_id,employee_id,role,reviewer_id),
    FOREIGN KEY (company_id,period_id) REFERENCES review_periods(company_id,id),
    FOREIGN KEY (company_id,employee_id) REFERENCES employees(company_id,id),
    FOREIGN KEY (company_id,reviewer_id) REFERENCES employees(company_id,id),
    FOREIGN KEY (company_id,actor_membership_id) REFERENCES company_memberships(company_id,id),
    CHECK (reviewer_id <> employee_id),
    CHECK (role = 'peer' OR status = 'direct')
);
CREATE UNIQUE INDEX review_manager_override ON review_reviewer_choices(company_id,period_id,employee_id) WHERE role='manager';

CREATE INDEX review_pending_peer_choices ON review_reviewer_choices(company_id,employee_id,period_id)
    WHERE role='peer' AND status='pending';

CREATE TABLE review_reviewer_events (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    company_id uuid NOT NULL,
    period_id uuid NOT NULL,
    employee_id uuid NOT NULL,
    role text NOT NULL,
    actor_membership_id uuid NOT NULL,
    action text NOT NULL,
    details jsonb NOT NULL,
    recorded_at timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (company_id,period_id) REFERENCES review_periods(company_id,id),
    FOREIGN KEY (company_id,employee_id) REFERENCES employees(company_id,id),
    FOREIGN KEY (company_id,actor_membership_id) REFERENCES company_memberships(company_id,id)
);
