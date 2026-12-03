ALTER TABLE review_task_notifications
    ADD COLUMN river_job_id bigint UNIQUE,
    ADD COLUMN delivered_at timestamptz,
    ADD COLUMN skipped_at timestamptz;

CREATE INDEX review_task_notifications_unqueued
    ON review_task_notifications(created_at, company_id, assignment_id)
    WHERE river_job_id IS NULL;
