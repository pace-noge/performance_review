CREATE TABLE goal_closeouts (
    company_id uuid NOT NULL,
    goal_id uuid NOT NULL,
    actor_membership_id uuid NOT NULL,
    outcome text NOT NULL CHECK (outcome IN ('achieved', 'partially_achieved', 'missed', 'dropped')),
    note text NOT NULL CHECK (char_length(note) <= 4000),
    closed_at timestamptz NOT NULL DEFAULT now(),
    snapshot jsonb NOT NULL,
    PRIMARY KEY (company_id, goal_id),
    FOREIGN KEY (company_id, goal_id) REFERENCES goals(company_id, id),
    FOREIGN KEY (company_id, actor_membership_id) REFERENCES company_memberships(company_id, id),
    CHECK (outcome <> 'dropped' OR btrim(note) <> '')
);

ALTER FUNCTION refresh_goal_progress_node(uuid,uuid,date) RENAME TO refresh_open_goal_progress_node;

CREATE FUNCTION refresh_goal_progress_node(tenant uuid, goal uuid, as_of date)
RETURNS void LANGUAGE plpgsql AS $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM goal_closeouts WHERE company_id=tenant AND goal_id=goal) THEN
        PERFORM refresh_open_goal_progress_node(tenant,goal,as_of);
    END IF;
END;
$$;
