ALTER TABLE legacy_kpi_goal_links
    ADD COLUMN reviewer_id uuid,
    ADD COLUMN unit text NOT NULL,
    ADD COLUMN target numeric NOT NULL,
    ADD COLUMN actual numeric,
    ADD COLUMN progress_mode text NOT NULL CHECK (progress_mode IN ('latest_value','accumulate')),
    ADD FOREIGN KEY (company_id,reviewer_id) REFERENCES employees(company_id,id);

ALTER TABLE goal_progress_updates
    ALTER COLUMN actor_membership_id DROP NOT NULL,
    ADD COLUMN legacy_author_employee_id uuid,
    ADD FOREIGN KEY (company_id,legacy_author_employee_id) REFERENCES employees(company_id,id),
    ADD CHECK (actor_membership_id IS NOT NULL OR legacy_author_employee_id IS NOT NULL);
