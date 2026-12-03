ALTER TABLE review_task_activity
    DROP CONSTRAINT review_task_activity_action_check,
    ADD CONSTRAINT review_task_activity_action_check
        CHECK (action IN ('extend','waive','reassign','reopen'));
