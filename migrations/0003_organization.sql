CREATE TABLE organizational_units (
    id uuid PRIMARY KEY,
    company_id uuid NOT NULL REFERENCES companies(id),
    name text NOT NULL CHECK (btrim(name) <> ''),
    parent_id uuid,
    UNIQUE (company_id, id),
    FOREIGN KEY (company_id, parent_id) REFERENCES organizational_units(company_id, id),
    CHECK (parent_id IS DISTINCT FROM id)
);
CREATE TABLE jobs (
    id uuid PRIMARY KEY,
    company_id uuid NOT NULL REFERENCES companies(id),
    name text NOT NULL CHECK (btrim(name) <> ''),
    UNIQUE (company_id, id)
);
CREATE TABLE positions (
    id uuid PRIMARY KEY,
    company_id uuid NOT NULL,
    branch_id uuid NOT NULL,
    unit_id uuid NOT NULL,
    job_id uuid NOT NULL,
    name text NOT NULL CHECK (btrim(name) <> ''),
    active boolean NOT NULL DEFAULT true,
    UNIQUE (company_id, id),
    UNIQUE (company_id, branch_id, id),
    FOREIGN KEY (company_id, branch_id) REFERENCES branches(company_id, id),
    FOREIGN KEY (company_id, unit_id) REFERENCES organizational_units(company_id, id),
    FOREIGN KEY (company_id, job_id) REFERENCES jobs(company_id, id)
);
