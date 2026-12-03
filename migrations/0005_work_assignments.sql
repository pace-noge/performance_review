CREATE EXTENSION IF NOT EXISTS btree_gist;
CREATE TABLE work_assignments (
    id uuid PRIMARY KEY,
    company_id uuid NOT NULL,
    employee_id uuid NOT NULL,
    branch_id uuid NOT NULL,
    position_id uuid,
    manager_id uuid,
    starts_on date NOT NULL,
    ends_on date,
    FOREIGN KEY (company_id, employee_id) REFERENCES employees(company_id, id),
    FOREIGN KEY (company_id, branch_id) REFERENCES branches(company_id, id),
    FOREIGN KEY (company_id, branch_id, position_id) REFERENCES positions(company_id, branch_id, id),
    FOREIGN KEY (company_id, manager_id) REFERENCES employees(company_id, id),
    CHECK (manager_id IS DISTINCT FROM employee_id),
    CHECK (ends_on IS NULL OR ends_on > starts_on),
    EXCLUDE USING gist (employee_id WITH =, daterange(starts_on, ends_on, '[)') WITH &&)
);
