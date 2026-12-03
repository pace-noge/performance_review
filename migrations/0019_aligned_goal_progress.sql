ALTER TABLE goal_key_results
    ADD COLUMN manual_progress numeric(9,6) CHECK (manual_progress BETWEEN 0 AND 100);

UPDATE goal_key_results SET manual_progress=progress WHERE measurement IS NOT NULL;

CREATE FUNCTION refresh_goal_progress_node(tenant uuid, goal uuid, as_of date)
RETURNS void LANGUAGE sql AS $$
    UPDATE goal_key_results r
    SET progress=CASE WHEN totals.contributors>0 THEN totals.progress ELSE r.manual_progress END,
        contributor_count=totals.contributors
    FROM (
        SELECT k.id,avg(coalesce(s.progress,0)) FILTER (WHERE c.id IS NOT NULL) AS progress,
               count(c.id) AS contributors
        FROM goal_key_results k
        LEFT JOIN goals c ON c.company_id=k.company_id AND c.parent_goal_id=k.goal_id
           AND (c.parent_result_id=k.id OR (k.is_goal_measurement AND c.parent_result_id IS NULL))
           AND c.starts_on<=as_of
        LEFT JOIN goal_progress_summaries s ON s.company_id=c.company_id AND s.goal_id=c.id
        WHERE k.company_id=tenant AND k.goal_id=goal GROUP BY k.id
    ) totals WHERE r.id=totals.id;

    INSERT INTO goal_progress_summaries(company_id,goal_id,progress,contributor_count)
    SELECT tenant,goal,avg(contribution),count(contribution) FROM (
        SELECT r.progress AS contribution FROM goal_key_results r
        WHERE r.company_id=tenant AND r.goal_id=goal AND r.progress IS NOT NULL
          AND (NOT r.is_goal_measurement OR r.contributor_count=0)
        UNION ALL
        SELECT coalesce(s.progress,0) FROM goals c
        LEFT JOIN goal_progress_summaries s ON s.company_id=c.company_id AND s.goal_id=c.id
        WHERE c.company_id=tenant AND c.parent_goal_id=goal AND c.parent_result_id IS NULL
          AND c.starts_on<=as_of
    ) contributors
    ON CONFLICT(company_id,goal_id) DO UPDATE
        SET progress=EXCLUDED.progress,contributor_count=EXCLUDED.contributor_count;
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
        PERFORM refresh_goal_progress_node(node.company_id,node.id,node.today);
    END LOOP;
END
$$;
