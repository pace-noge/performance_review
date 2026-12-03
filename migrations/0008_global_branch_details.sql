ALTER TABLE branches
    ADD COLUMN code text CHECK (code IS NULL OR (char_length(code) BETWEEN 1 AND 120 AND code = btrim(code))),
    ADD COLUMN country_code text CHECK (country_code IS NULL OR country_code ~ '^[A-Z]{2}$'),
    ADD COLUMN parent_id uuid,
    ADD COLUMN address text,
    ADD COLUMN locality text,
    ADD COLUMN region text,
    ADD COLUMN postal_code text,
    ADD COLUMN phone_number text,
    ADD CONSTRAINT branches_parent_same_company
        FOREIGN KEY (company_id, parent_id) REFERENCES branches (company_id, id),
    ADD CONSTRAINT branches_parent_not_self CHECK (parent_id IS DISTINCT FROM id);

CREATE UNIQUE INDEX branches_company_code_unique
    ON branches (company_id, lower(code)) WHERE code IS NOT NULL;
