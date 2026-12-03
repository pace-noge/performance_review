ALTER TABLE goal_creation_requests DROP CONSTRAINT goal_creation_requests_workflow_check;
ALTER TABLE goal_creation_requests ADD CONSTRAINT goal_creation_requests_workflow_check
    CHECK (workflow IN ('goal_creation', 'goal_progress', 'goal_edit'));
