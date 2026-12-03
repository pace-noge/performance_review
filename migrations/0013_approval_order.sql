ALTER TABLE approval_policies ADD COLUMN parallel boolean NOT NULL DEFAULT false;
ALTER TABLE goal_creation_requests ADD COLUMN parallel boolean NOT NULL DEFAULT false;
ALTER TABLE goal_creation_request_stages ADD COLUMN passed boolean NOT NULL DEFAULT false;

UPDATE goal_creation_request_stages s SET passed=true
FROM goal_creation_requests r
WHERE r.company_id=s.company_id AND r.id=s.request_id
  AND (s.stage<r.current_stage OR r.status='approved');

CREATE TABLE goal_approval_notification_outbox (
    company_id uuid NOT NULL,
    request_id uuid NOT NULL,
    batch integer NOT NULL,
    employee_id uuid NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (company_id, request_id, batch, employee_id),
    FOREIGN KEY (company_id, request_id) REFERENCES goal_creation_requests(company_id, id),
    FOREIGN KEY (company_id, employee_id) REFERENCES employees(company_id, id)
);
