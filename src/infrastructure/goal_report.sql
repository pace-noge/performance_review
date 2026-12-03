WITH visible AS (
    SELECT g.*,e.name AS owner,work.branch_id
    FROM goals g
    JOIN employees e ON e.company_id=g.company_id AND e.id=g.owner_id
    LEFT JOIN work_assignments work ON work.company_id=g.company_id AND work.employee_id=g.owner_id
        AND work.starts_on<=$4 AND (work.ends_on IS NULL OR work.ends_on>$4)
    WHERE g.company_id=$1 AND (
        g.goal_type<>'individual' OR g.owner_id=$2 OR $3 OR EXISTS (
            SELECT 1 FROM access_grants a WHERE a.company_id=g.company_id AND a.branch_id=work.branch_id
              AND a.membership_id=$5 AND a.role='branch_admin'
        )
    )
), details AS (
    SELECT g.id,g.title,g.goal_type,g.owner,b.name AS branch,cy.name AS cycle,cat.name AS category,
           sub.name AS subcategory,parent.title AS parent,g.starts_on,g.ends_on,
           CASE WHEN f.goal_id IS NOT NULL THEN (f.snapshot->>'progress')::numeric
                WHEN s.has_reported_progress THEN s.progress END AS progress,
           CASE WHEN f.goal_id IS NOT NULL THEN 'closed' WHEN $4<g.starts_on THEN 'upcoming'
                WHEN $4>g.ends_on THEN 'needs_closeout' ELSE 'active' END AS lifecycle,
           CASE WHEN f.goal_id IS NULL AND $4 BETWEEN g.starts_on AND g.ends_on AND NOT EXISTS (
               SELECT 1 FROM goal_key_results m WHERE m.company_id=g.company_id AND m.goal_id=g.id
                 AND m.is_goal_measurement AND m.contributor_count=0 AND m.measurement->>'type' IN ('boolean','date')
           ) THEN CASE WHEN g.ends_on=g.starts_on THEN 100::numeric
                      ELSE (($4-g.starts_on)::numeric*100)/(g.ends_on-g.starts_on) END END AS expected,
           h.status AS manual, h.recorded_at AS check_in_at,
           f.outcome, CASE WHEN $13 THEN h.note END AS check_in_note,
           CASE WHEN $13 THEN f.note END AS closeout_note,
           c.goal_health_on_track_gap,c.goal_health_at_risk_gap
    FROM visible g
    JOIN companies c ON c.id=g.company_id
    JOIN goal_progress_summaries s ON s.company_id=g.company_id AND s.goal_id=g.id
    LEFT JOIN goal_closeouts f ON f.company_id=g.company_id AND f.goal_id=g.id
    LEFT JOIN goal_cycles cy ON cy.company_id=g.company_id AND cy.id=g.cycle_id
    LEFT JOIN goal_categories cat ON cat.company_id=g.company_id AND cat.id=g.category_id
    LEFT JOIN goal_categories sub ON sub.company_id=g.company_id AND sub.id=g.subcategory_id
    LEFT JOIN branches b ON b.company_id=g.company_id AND b.id=g.branch_id
    LEFT JOIN visible parent ON parent.id=g.parent_goal_id
    LEFT JOIN LATERAL (
        SELECT status,note,recorded_at FROM goal_health_check_ins h WHERE h.company_id=g.company_id AND h.goal_id=g.id
        ORDER BY id DESC LIMIT 1
    ) h ON true
    WHERE ($6::uuid IS NULL OR g.cycle_id=$6) AND (NOT $7 OR g.cycle_id IS NULL)
      AND ($8::text IS NULL OR g.goal_type=$8)
      AND ($9::text IS NULL OR strpos(lower(g.owner),lower($9))>0)
      AND ($10::text IS NULL OR strpos(lower(cat.name),lower($10))>0 OR strpos(lower(sub.name),lower($10))>0)
      AND ($11::text IS NULL OR strpos(lower(b.name),lower($11))>0)
      AND ($14::date IS NULL OR g.starts_on >= $14)
      AND ($15::date IS NULL OR g.ends_on <= $15)
), statuses AS (
    SELECT *, CASE WHEN lifecycle='active' THEN coalesce(manual,
        CASE WHEN expected IS NOT NULL AND progress IS NOT NULL THEN
            CASE WHEN expected-progress<=goal_health_on_track_gap THEN 'on_track'
                 WHEN expected-progress<=goal_health_at_risk_gap THEN 'at_risk' ELSE 'off_track' END
        END) END AS health
    FROM details
), report AS (
    SELECT *, CASE WHEN health IS NOT NULL THEN CASE WHEN manual IS NULL THEN 'automatic' ELSE 'manual' END END AS health_source
    FROM statuses
    WHERE ($12::text IS NULL OR $12 IN (health,lifecycle,outcome)
        OR ($12='no_progress' AND lifecycle='active' AND progress IS NULL)
        OR ($12='no_check_in' AND lifecycle='active' AND expected IS NULL AND health IS NULL))
)
