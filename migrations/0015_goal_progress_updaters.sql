CREATE TABLE goal_progress_updaters (
    company_id uuid NOT NULL,
    goal_id uuid NOT NULL,
    key_result_id uuid NOT NULL,
    employee_id uuid NOT NULL,
    PRIMARY KEY (company_id, goal_id, key_result_id, employee_id),
    FOREIGN KEY (company_id, goal_id, key_result_id)
        REFERENCES goal_key_results(company_id, goal_id, id) ON DELETE CASCADE,
    FOREIGN KEY (company_id, employee_id) REFERENCES employees(company_id, id)
);

INSERT INTO goal_progress_updaters(company_id, goal_id, key_result_id, employee_id)
SELECT company_id, goal_id, id, updater_employee_id
FROM goal_key_results WHERE updater_employee_id IS NOT NULL;

ALTER TABLE goal_key_results DROP COLUMN updater_employee_id;
