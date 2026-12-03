CREATE TABLE review_templates (
    id uuid PRIMARY KEY,
    company_id uuid NOT NULL REFERENCES companies(id),
    archived boolean NOT NULL DEFAULT false,
    revision bigint NOT NULL DEFAULT 1 CHECK (revision > 0),
    updated_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (company_id,id)
);

CREATE TABLE review_template_versions (
    company_id uuid NOT NULL,
    template_id uuid NOT NULL,
    version integer NOT NULL CHECK (version > 0),
    definition jsonb NOT NULL,
    published_at timestamptz,
    PRIMARY KEY (company_id,template_id,version),
    FOREIGN KEY (company_id,template_id) REFERENCES review_templates(company_id,id)
);

CREATE UNIQUE INDEX review_templates_one_draft
    ON review_template_versions(company_id,template_id) WHERE published_at IS NULL;

CREATE INDEX review_templates_workspace
    ON review_templates(company_id,archived,updated_at DESC,id);

CREATE TABLE review_rating_scales (
    id uuid PRIMARY KEY,
    company_id uuid NOT NULL REFERENCES companies(id),
    name text NOT NULL CHECK (char_length(btrim(name)) BETWEEN 1 AND 120),
    levels jsonb NOT NULL,
    revision bigint NOT NULL DEFAULT 1 CHECK (revision > 0),
    UNIQUE (company_id,id)
);
CREATE UNIQUE INDEX review_rating_scale_name ON review_rating_scales(company_id,lower(name));
