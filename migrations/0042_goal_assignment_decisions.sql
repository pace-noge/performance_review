ALTER TABLE goal_assignment_branches
    ADD COLUMN current_stage integer NOT NULL DEFAULT 0 CHECK (current_stage >= 0);

ALTER TABLE goal_assignment_stages
    ADD COLUMN passed boolean NOT NULL DEFAULT false;

ALTER TABLE goal_assignment_approvers
    ADD COLUMN vote text CHECK (vote IN ('approved', 'rejected')),
    ADD COLUMN voted_at timestamptz,
    ADD CHECK ((vote IS NULL) = (voted_at IS NULL));
