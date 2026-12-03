CREATE TABLE review_releases (
    company_id uuid NOT NULL,
    period_id uuid NOT NULL,
    employee_id uuid NOT NULL,
    released_by uuid NOT NULL,
    released_at timestamptz NOT NULL DEFAULT now(),
    snapshot jsonb NOT NULL,
    submission_revisions jsonb NOT NULL,
    PRIMARY KEY (company_id,period_id,employee_id),
    FOREIGN KEY (company_id,period_id,employee_id) REFERENCES review_period_participants(company_id,period_id,employee_id),
    FOREIGN KEY (company_id,released_by) REFERENCES company_memberships(company_id,id)
);
CREATE INDEX review_releases_employee ON review_releases(company_id,employee_id,released_at DESC,period_id);
