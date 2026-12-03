CREATE TABLE company_email_invitations (
    id uuid PRIMARY KEY,
    company_id uuid NOT NULL REFERENCES companies(id),
    email text NOT NULL CHECK (email <> '' AND email = lower(btrim(email))),
    role text NOT NULL CHECK (role IN ('company_admin', 'employee')),
    issuer text,
    subject text,
    created_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL,
    revoked_at timestamptz,
    accepted_at timestamptz,
    accepted_membership_id uuid,
    delivery_status text NOT NULL DEFAULT 'pending'
        CHECK (delivery_status IN ('pending', 'sending', 'sent', 'failed')),
    delivery_lease_until timestamptz,
    delivery_lease_id uuid,
    FOREIGN KEY (company_id, accepted_membership_id) REFERENCES company_memberships(company_id, id),
    CHECK ((issuer IS NULL) = (subject IS NULL)),
    CHECK ((accepted_at IS NULL) = (accepted_membership_id IS NULL)),
    CHECK (accepted_at IS NULL OR revoked_at IS NULL)
);

CREATE INDEX company_email_invitations_identity
    ON company_email_invitations (issuer, subject, email) WHERE accepted_at IS NULL AND revoked_at IS NULL;

CREATE UNIQUE INDEX company_email_invitations_pending_email
    ON company_email_invitations(company_id, email) WHERE accepted_at IS NULL AND revoked_at IS NULL;

CREATE INDEX company_email_invitations_company
    ON company_email_invitations (company_id, created_at DESC);

CREATE TABLE onboarding_sessions (
    token_hash bytea PRIMARY KEY,
    issuer text NOT NULL,
    subject text NOT NULL,
    email text NOT NULL,
    expires_at timestamptz NOT NULL
);
