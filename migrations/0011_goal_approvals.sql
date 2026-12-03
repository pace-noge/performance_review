ALTER TABLE approval_policy_selectors
    DROP CONSTRAINT approval_policy_selectors_check,
    ADD CONSTRAINT approval_policy_selectors_kind_check CHECK (
        (kind IN ('manager', 'goal_owner') AND employee_id IS NULL AND job_id IS NULL AND position_id IS NULL)
        OR (kind = 'employee' AND employee_id IS NOT NULL AND job_id IS NULL AND position_id IS NULL)
        OR (kind = 'job' AND employee_id IS NULL AND job_id IS NOT NULL AND position_id IS NULL)
        OR (kind = 'position' AND employee_id IS NULL AND job_id IS NULL AND position_id IS NOT NULL)
    );
