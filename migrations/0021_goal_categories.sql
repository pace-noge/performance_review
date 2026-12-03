CREATE TABLE goal_categories (
    id uuid PRIMARY KEY,
    company_id uuid NOT NULL REFERENCES companies(id),
    parent_id uuid,
    name text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 120 AND name=btrim(name)),
    UNIQUE (company_id,id),
    UNIQUE (company_id,parent_id,id),
    FOREIGN KEY (company_id,parent_id) REFERENCES goal_categories(company_id,id),
    CHECK (parent_id IS DISTINCT FROM id)
);

CREATE UNIQUE INDEX goal_category_names
    ON goal_categories(company_id,parent_id,lower(name)) NULLS NOT DISTINCT;

ALTER TABLE goals
    ADD COLUMN category_id uuid,
    ADD COLUMN subcategory_id uuid,
    ADD FOREIGN KEY (company_id,category_id) REFERENCES goal_categories(company_id,id),
    ADD FOREIGN KEY (company_id,category_id,subcategory_id)
        REFERENCES goal_categories(company_id,parent_id,id),
    ADD CHECK (subcategory_id IS NULL OR category_id IS NOT NULL);
