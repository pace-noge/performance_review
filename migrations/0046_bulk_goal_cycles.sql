ALTER TABLE goal_assignment_batches
    ADD COLUMN cycle_id uuid,
    ADD FOREIGN KEY (company_id,cycle_id) REFERENCES goal_cycles(company_id,id);
