CREATE TABLE employees (
    id uuid PRIMARY KEY,
    company_id uuid NOT NULL REFERENCES companies(id),
    company_employee_id text NOT NULL CHECK (btrim(company_employee_id) <> ''),
    name text NOT NULL CHECK (btrim(name) <> ''),
    active boolean NOT NULL DEFAULT true,
    UNIQUE (company_id, id),
    UNIQUE (company_id, company_employee_id)
);
ALTER TABLE company_memberships ADD COLUMN employee_id uuid;
ALTER TABLE company_memberships
    ADD FOREIGN KEY (company_id, employee_id) REFERENCES employees(company_id, id),
    ADD UNIQUE (company_id, employee_id);
