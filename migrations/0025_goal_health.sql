ALTER TABLE companies
    ADD COLUMN goal_health_on_track_gap smallint NOT NULL DEFAULT 0,
    ADD COLUMN goal_health_at_risk_gap smallint NOT NULL DEFAULT 25,
    ADD CHECK (goal_health_on_track_gap >= 0 AND goal_health_at_risk_gap <= 100
               AND goal_health_on_track_gap < goal_health_at_risk_gap);

CREATE TABLE goal_health_check_ins (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    company_id uuid NOT NULL,
    goal_id uuid NOT NULL,
    actor_membership_id uuid NOT NULL,
    status text CHECK (status IN ('on_track', 'at_risk', 'off_track')),
    note text NOT NULL CHECK (char_length(note) <= 4000),
    recorded_at timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (company_id, goal_id) REFERENCES goals(company_id, id),
    FOREIGN KEY (company_id, actor_membership_id) REFERENCES company_memberships(company_id, id),
    CHECK (status IS NULL OR btrim(note) <> '')
);
CREATE INDEX goal_health_latest ON goal_health_check_ins(company_id, goal_id, id DESC);

ALTER TABLE goal_progress_summaries ADD COLUMN has_reported_progress boolean NOT NULL DEFAULT false;

CREATE FUNCTION refresh_goal_reported_progress(tenant uuid, goal uuid, as_of date)
RETURNS void LANGUAGE sql AS $$
    UPDATE goal_progress_summaries s
    SET has_reported_progress =
        EXISTS (
            SELECT 1 FROM goal_key_results r
            WHERE r.company_id=tenant AND r.goal_id=goal
              AND r.current_value IS NOT NULL AND r.contributor_count=0
        ) OR EXISTS (
            SELECT 1 FROM goals c
            JOIN goal_progress_summaries child ON child.company_id=c.company_id AND child.goal_id=c.id
            WHERE c.company_id=tenant AND c.parent_goal_id=goal AND c.starts_on<=as_of
              AND child.has_reported_progress
        )
    WHERE s.company_id=tenant AND s.goal_id=goal;
$$;

CREATE OR REPLACE FUNCTION refresh_goal_progress_node(tenant uuid, goal uuid, as_of date)
RETURNS void LANGUAGE plpgsql AS $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM goal_closeouts WHERE company_id=tenant AND goal_id=goal) THEN
        PERFORM refresh_open_goal_progress_node(tenant,goal,as_of);
        PERFORM refresh_goal_reported_progress(tenant,goal,as_of);
    END IF;
END;
$$;

DO $$
DECLARE node record;
BEGIN
    FOR node IN
        SELECT g.company_id,g.id,(now() AT TIME ZONE c.time_zone)::date AS today
        FROM goals g JOIN companies c ON c.id=g.company_id
        ORDER BY CASE g.goal_type WHEN 'individual' THEN 1 WHEN 'team' THEN 2
                                  WHEN 'organization' THEN 3 ELSE 4 END
    LOOP
        PERFORM refresh_goal_reported_progress(node.company_id,node.id,node.today);
    END LOOP;
END;
$$;
