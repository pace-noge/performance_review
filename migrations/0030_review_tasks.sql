ALTER TABLE review_periods
    ADD COLUMN launched_at timestamptz,
    ADD COLUMN launched_by uuid,
    ADD FOREIGN KEY (company_id, launched_by) REFERENCES company_memberships(company_id,id);

CREATE TABLE review_period_participants (
    company_id uuid NOT NULL,
    period_id uuid NOT NULL,
    employee_id uuid NOT NULL,
    PRIMARY KEY (company_id,period_id,employee_id),
    FOREIGN KEY (company_id,period_id) REFERENCES review_periods(company_id,id),
    FOREIGN KEY (company_id,employee_id) REFERENCES employees(company_id,id)
);

CREATE TABLE review_assignments (
    id uuid PRIMARY KEY,
    company_id uuid NOT NULL,
    period_id uuid NOT NULL,
    employee_id uuid NOT NULL,
    reviewer_id uuid NOT NULL,
    role text NOT NULL CHECK (role IN ('self_review','manager','peer','evaluator')),
    stage integer NOT NULL CHECK (stage >= 0),
    template_id uuid NOT NULL,
    template_version integer NOT NULL,
    required boolean NOT NULL,
    opens_on date NOT NULL,
    due_on date NOT NULL CHECK (due_on >= opens_on),
    state text NOT NULL DEFAULT 'assigned' CHECK (state IN ('assigned','draft','submitted','waived','replaced')),
    finished_at timestamptz,
    revision bigint NOT NULL DEFAULT 1,
    draft jsonb NOT NULL DEFAULT '[]',
    UNIQUE (company_id,id),
    FOREIGN KEY (company_id,period_id,employee_id) REFERENCES review_period_participants(company_id,period_id,employee_id),
    FOREIGN KEY (company_id,reviewer_id) REFERENCES employees(company_id,id),
    FOREIGN KEY (company_id,template_id,template_version) REFERENCES review_template_versions(company_id,template_id,version),
    CHECK ((role = 'self_review') = (employee_id = reviewer_id))
);
CREATE UNIQUE INDEX review_live_assignment ON review_assignments(company_id,period_id,employee_id,role,reviewer_id)
    WHERE state <> 'replaced';
CREATE INDEX review_tasks_owner ON review_assignments(company_id,reviewer_id,due_on,id);
CREATE INDEX review_tasks_stage ON review_assignments(company_id,period_id,employee_id,stage)
    WHERE required AND state NOT IN ('submitted','waived','replaced');

CREATE TABLE review_submissions (
    company_id uuid NOT NULL,
    assignment_id uuid NOT NULL,
    revision bigint NOT NULL,
    answers jsonb NOT NULL,
    score jsonb NOT NULL,
    submitted_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (company_id,assignment_id,revision),
    FOREIGN KEY (company_id,assignment_id) REFERENCES review_assignments(company_id,id)
);

CREATE TABLE review_task_activity (
    company_id uuid NOT NULL,
    assignment_id uuid NOT NULL,
    actor_membership_id uuid NOT NULL,
    action text NOT NULL CHECK (action IN ('extend','waive','reassign')),
    reason text NOT NULL CHECK (char_length(btrim(reason)) BETWEEN 1 AND 2000),
    details jsonb NOT NULL,
    recorded_at timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (company_id,assignment_id) REFERENCES review_assignments(company_id,id),
    FOREIGN KEY (company_id,actor_membership_id) REFERENCES company_memberships(company_id,id)
);

CREATE TABLE review_task_notifications (
    company_id uuid NOT NULL,
    assignment_id uuid NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (company_id,assignment_id),
    FOREIGN KEY (company_id,assignment_id) REFERENCES review_assignments(company_id,id)
);

CREATE VIEW review_task_availability AS
SELECT a.*, CASE
    WHEN a.state IN ('submitted','waived','replaced') THEN a.state
    WHEN p.state <> 'open' THEN 'closed'
    WHEN (now() AT TIME ZONE c.time_zone)::date > a.due_on THEN
        CASE WHEN prerequisite.waiting OR prerequisite.finished_late THEN 'stage_expired' ELSE 'expired' END
    WHEN (now() AT TIME ZONE c.time_zone)::date < a.opens_on THEN 'scheduled'
    WHEN prerequisite.waiting THEN 'blocked'
    ELSE 'available'
END AS availability
FROM review_assignments a
JOIN review_periods p ON p.company_id=a.company_id AND p.id=a.period_id
JOIN companies c ON c.id=a.company_id
CROSS JOIN LATERAL (
    SELECT
        COALESCE(bool_or(earlier.state IN ('assigned','draft')),false) AS waiting,
        COALESCE(bool_or((earlier.finished_at AT TIME ZONE c.time_zone)::date > a.due_on),false) AS finished_late
    FROM review_assignments earlier
    WHERE earlier.company_id=a.company_id AND earlier.period_id=a.period_id AND earlier.employee_id=a.employee_id
      AND earlier.stage<a.stage AND earlier.required AND earlier.state<>'replaced'

) prerequisite;

CREATE TABLE review_goal_snapshots (
    company_id uuid NOT NULL,
    period_id uuid NOT NULL,
    employee_id uuid NOT NULL,
    role text NOT NULL,
    goal_id uuid NOT NULL,
    title text NOT NULL,
    outcome text,
    progress numeric,
    PRIMARY KEY (company_id,period_id,employee_id,role,goal_id),
    FOREIGN KEY (company_id,period_id,employee_id) REFERENCES review_period_participants(company_id,period_id,employee_id),
    FOREIGN KEY (company_id,goal_id) REFERENCES goals(company_id,id)
);
