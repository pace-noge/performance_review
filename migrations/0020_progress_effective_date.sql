ALTER TABLE companies
    ADD COLUMN require_individual_progress_date boolean NOT NULL DEFAULT false,
    ADD COLUMN require_team_progress_date boolean NOT NULL DEFAULT false,
    ADD COLUMN require_organization_progress_date boolean NOT NULL DEFAULT false,
    ADD COLUMN require_company_progress_date boolean NOT NULL DEFAULT false;

ALTER TABLE goal_progress_updates ADD COLUMN effective_date date;
UPDATE goal_progress_updates SET effective_date=submitted_on;
ALTER TABLE goal_progress_updates ALTER COLUMN effective_date SET NOT NULL;
ALTER TABLE goal_progress_updates ADD CHECK (effective_date<=submitted_on);

ALTER TABLE goal_key_results ADD COLUMN current_value jsonb, ADD COLUMN current_effective_date date;

UPDATE goal_key_results r SET current_value=p.value,current_effective_date=p.latest_date
FROM (
    SELECT DISTINCT ON (company_id,goal_id,key_result_id) company_id,goal_id,key_result_id,value,
        max(effective_date) OVER (PARTITION BY company_id,goal_id,key_result_id) AS latest_date
    FROM goal_progress_updates ORDER BY company_id,goal_id,key_result_id,revision DESC
) p WHERE r.company_id=p.company_id AND r.goal_id=p.goal_id AND r.id=p.key_result_id;

CREATE FUNCTION company_requires_progress_date(c companies, goal_kind text)
RETURNS boolean LANGUAGE sql STABLE AS $$
    SELECT CASE goal_kind WHEN 'individual' THEN (c).require_individual_progress_date
        WHEN 'team' THEN (c).require_team_progress_date
        WHEN 'organization' THEN (c).require_organization_progress_date
        WHEN 'company' THEN (c).require_company_progress_date ELSE false END;
$$;
