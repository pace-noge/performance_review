CREATE TABLE kpis (
    company_id uuid NOT NULL REFERENCES companies(id),
    id uuid NOT NULL,
    name text NOT NULL CHECK (btrim(name) <> ''),
    description text NOT NULL,
    unit text NOT NULL CHECK (btrim(unit) <> ''),
    default_target numeric NOT NULL,
    starts_on date NOT NULL,
    ends_on date NOT NULL CHECK (ends_on >= starts_on),
    revision bigint NOT NULL DEFAULT 1 CHECK (revision > 0),
    PRIMARY KEY (company_id, id)
);

CREATE TABLE kpi_assignments (
    company_id uuid NOT NULL,
    kpi_id uuid NOT NULL,
    employee_id uuid NOT NULL,
    target_override numeric,
    PRIMARY KEY (company_id, kpi_id, employee_id),
    FOREIGN KEY (company_id, kpi_id) REFERENCES kpis(company_id, id) ON DELETE CASCADE,
    FOREIGN KEY (company_id, employee_id) REFERENCES employees(company_id, id)
);
