ALTER TABLE goal_assignment_batches
    ADD COLUMN parent_goal_id uuid,
    ADD COLUMN parent_result_id uuid,
    ADD FOREIGN KEY (company_id,parent_goal_id) REFERENCES goals(company_id,id),
    ADD CHECK (parent_result_id IS NULL OR parent_goal_id IS NOT NULL);
