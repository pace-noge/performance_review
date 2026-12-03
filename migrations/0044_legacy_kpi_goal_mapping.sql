CREATE TABLE legacy_kpi_goal_links (
    company_id uuid NOT NULL,
    kpi_id uuid NOT NULL,
    employee_id uuid NOT NULL,
    goal_id uuid NOT NULL,
    linked_by uuid NOT NULL,
    linked_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (company_id,kpi_id,employee_id),
    UNIQUE (company_id,goal_id),
    UNIQUE (company_id,kpi_id,employee_id,goal_id),
    FOREIGN KEY (company_id,kpi_id,employee_id)
        REFERENCES kpi_assignments(company_id,kpi_id,employee_id),
    FOREIGN KEY (company_id,goal_id) REFERENCES goals(company_id,id),
    FOREIGN KEY (company_id,linked_by) REFERENCES company_memberships(company_id,id)
);

ALTER TABLE kpi_check_ins ADD UNIQUE (company_id,kpi_id,employee_id,id);

CREATE TABLE legacy_kpi_check_in_links (
    company_id uuid NOT NULL,
    kpi_id uuid NOT NULL,
    employee_id uuid NOT NULL,
    source_check_in_id bigint NOT NULL,
    goal_id uuid NOT NULL,
    key_result_id uuid NOT NULL,
    revision bigint NOT NULL,
    PRIMARY KEY (company_id,kpi_id,employee_id,source_check_in_id),
    UNIQUE (company_id,goal_id,key_result_id,revision),
    FOREIGN KEY (company_id,kpi_id,employee_id,source_check_in_id)
        REFERENCES kpi_check_ins(company_id,kpi_id,employee_id,id),
    FOREIGN KEY (company_id,kpi_id,employee_id,goal_id)
        REFERENCES legacy_kpi_goal_links(company_id,kpi_id,employee_id,goal_id),
    FOREIGN KEY (company_id,goal_id,key_result_id,revision)
        REFERENCES goal_progress_updates(company_id,goal_id,key_result_id,revision)
);
