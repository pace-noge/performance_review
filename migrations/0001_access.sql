CREATE TABLE companies (
    id uuid PRIMARY KEY,
    display_name text NOT NULL CHECK (btrim(display_name) <> ''),
    legal_name text NOT NULL CHECK (btrim(legal_name) <> ''),
    code text NOT NULL UNIQUE CHECK (btrim(code) <> ''),
    time_zone text NOT NULL DEFAULT 'UTC',
    active boolean NOT NULL DEFAULT true
);

CREATE TABLE users (
    id uuid PRIMARY KEY,
    issuer text NOT NULL,
    subject text NOT NULL,
    active boolean NOT NULL DEFAULT true,
    UNIQUE (issuer, subject)
);

CREATE TABLE company_memberships (
    id uuid PRIMARY KEY,
    company_id uuid NOT NULL REFERENCES companies (id),
    user_id uuid NOT NULL REFERENCES users (id),
    active boolean NOT NULL DEFAULT true,
    UNIQUE (company_id, user_id),
    UNIQUE (company_id, id)
);

CREATE TABLE company_invitations (
    id uuid PRIMARY KEY,
    company_id uuid NOT NULL REFERENCES companies (id),
    email text NOT NULL CHECK (btrim(email) <> ''),
    token_hash bytea NOT NULL UNIQUE CHECK (octet_length(token_hash) = 32),
    expires_at timestamptz NOT NULL,
    accepted_at timestamptz,
    role text NOT NULL CHECK (role IN ('company_admin', 'employee'))
);

CREATE TABLE branches (
    id uuid PRIMARY KEY,
    company_id uuid NOT NULL REFERENCES companies (id),
    name text NOT NULL CHECK (btrim(name) <> ''),
    active boolean NOT NULL DEFAULT true,
    UNIQUE (company_id, id)
);

CREATE TABLE access_grants (
    id uuid PRIMARY KEY,
    company_id uuid NOT NULL,
    membership_id uuid NOT NULL,
    role text NOT NULL CHECK (role IN ('company_admin', 'branch_admin', 'employee')),
    branch_id uuid,
    FOREIGN KEY (company_id, membership_id) REFERENCES company_memberships (company_id, id),
    FOREIGN KEY (company_id, branch_id) REFERENCES branches (company_id, id),
    CHECK ((role = 'branch_admin') = (branch_id IS NOT NULL)),
    UNIQUE NULLS NOT DISTINCT (company_id, membership_id, role, branch_id)
);
