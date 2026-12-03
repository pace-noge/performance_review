ALTER TABLE goal_creation_requests
    ADD COLUMN workflow text NOT NULL DEFAULT 'goal_creation'
        CHECK (workflow IN ('goal_creation', 'goal_progress')),
    ADD COLUMN submitted_on date,
    ADD CHECK ((workflow = 'goal_progress') = (submitted_on IS NOT NULL));

CREATE INDEX goal_updater_employee_lookup
    ON goal_progress_updaters(company_id, employee_id, goal_id, key_result_id);
