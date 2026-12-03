CREATE TABLE goals (
    id uuid PRIMARY KEY,
    company_id uuid NOT NULL REFERENCES companies(id),
    owner_id uuid NOT NULL,
    creator_membership_id uuid NOT NULL,
    goal_type text NOT NULL CHECK (goal_type IN ('individual', 'team', 'organization', 'company')),
    title text NOT NULL CHECK (btrim(title) <> ''),
    description text NOT NULL DEFAULT '',
    starts_on date NOT NULL,
    ends_on date NOT NULL,
    approved_version bigint NOT NULL CHECK (approved_version > 0),
    parent_goal_id uuid,
    parent_result_id uuid,
    UNIQUE (company_id, id),
    FOREIGN KEY (company_id, owner_id) REFERENCES employees(company_id, id),
    FOREIGN KEY (company_id, creator_membership_id) REFERENCES company_memberships(company_id, id),
    FOREIGN KEY (company_id, parent_goal_id) REFERENCES goals(company_id, id),
    CHECK (ends_on >= starts_on),
    CHECK (parent_goal_id IS DISTINCT FROM id),
    CHECK (parent_result_id IS NULL OR parent_goal_id IS NOT NULL)
);

CREATE TABLE goal_versions (
    company_id uuid NOT NULL,
    goal_id uuid NOT NULL,
    version bigint NOT NULL CHECK (version > 0),
    actor_membership_id uuid NOT NULL,
    definition jsonb NOT NULL,
    approved_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (company_id, goal_id, version),
    FOREIGN KEY (company_id, goal_id) REFERENCES goals(company_id, id),
    FOREIGN KEY (company_id, actor_membership_id) REFERENCES company_memberships(company_id, id)
);

ALTER TABLE goals ADD CONSTRAINT goals_approved_version_fk
    FOREIGN KEY (company_id, id, approved_version)
    REFERENCES goal_versions(company_id, goal_id, version) DEFERRABLE INITIALLY DEFERRED;

CREATE TABLE goal_key_results (
    id uuid PRIMARY KEY,
    company_id uuid NOT NULL,
    goal_id uuid NOT NULL,
    title text NOT NULL CHECK (btrim(title) <> ''),
    measurement jsonb,
    updater_employee_id uuid,
    progress numeric(9,6) CHECK (progress BETWEEN 0 AND 100),
    contributor_count bigint NOT NULL DEFAULT 0 CHECK (contributor_count >= 0),
    revision bigint NOT NULL DEFAULT 0 CHECK (revision >= 0),
    UNIQUE (company_id, goal_id, id),
    FOREIGN KEY (company_id, goal_id) REFERENCES goals(company_id, id),
    FOREIGN KEY (company_id, updater_employee_id) REFERENCES employees(company_id, id),
    CHECK (measurement IS NOT NULL OR updater_employee_id IS NULL)
);

ALTER TABLE goals ADD CONSTRAINT goals_parent_key_result_fk
    FOREIGN KEY (company_id, parent_goal_id, parent_result_id)
    REFERENCES goal_key_results(company_id, goal_id, id);

CREATE TABLE goal_progress_updates (
    company_id uuid NOT NULL,
    goal_id uuid NOT NULL,
    key_result_id uuid NOT NULL,
    revision bigint NOT NULL CHECK (revision > 0),
    actor_membership_id uuid NOT NULL,
    submitted_on date NOT NULL,
    recorded_at timestamptz NOT NULL DEFAULT now(),
    value jsonb NOT NULL,
    note text NOT NULL DEFAULT '',
    PRIMARY KEY (company_id, goal_id, key_result_id, revision),
    FOREIGN KEY (company_id, goal_id, key_result_id) REFERENCES goal_key_results(company_id,goal_id,id),
    FOREIGN KEY (company_id, actor_membership_id) REFERENCES company_memberships(company_id,id)
);

CREATE TABLE goal_progress_summaries (
    company_id uuid NOT NULL,
    goal_id uuid NOT NULL,
    progress numeric(9,6) CHECK (progress BETWEEN 0 AND 100),
    contributor_count bigint NOT NULL CHECK (contributor_count >= 0),
    PRIMARY KEY (company_id, goal_id),
    FOREIGN KEY (company_id, goal_id) REFERENCES goals(company_id,id)
);

CREATE INDEX goals_parent_lookup ON goals(company_id,parent_goal_id,parent_result_id,starts_on)
    WHERE parent_goal_id IS NOT NULL;
CREATE INDEX goals_owner_lookup ON goals(company_id,owner_id);
CREATE INDEX goal_key_results_goal_lookup ON goal_key_results(company_id,goal_id);
