use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::application::{
    access::AccessError,
    branches::{Branch, BranchChanges, BranchError, BranchReader, BranchWriter},
};

use super::postgres_transactions::lock_company;

#[derive(sqlx::FromRow)]
struct BranchRow {
    id: Uuid,
    name: String,
    active: bool,
    code: Option<String>,
    country_code: Option<String>,
    parent_id: Option<Uuid>,
    address: Option<String>,
    locality: Option<String>,
    region: Option<String>,
    postal_code: Option<String>,
    phone_number: Option<String>,
}

impl From<BranchRow> for Branch {
    fn from(row: BranchRow) -> Self {
        Self {
            id: row.id,
            name: row.name,
            active: row.active,
            code: row.code,
            country_code: row.country_code,
            parent_id: row.parent_id,
            address: row.address,
            locality: row.locality,
            region: row.region,
            postal_code: row.postal_code,
            phone_number: row.phone_number,
        }
    }
}

fn write_error(error: sqlx::Error) -> BranchError {
    match error
        .as_database_error()
        .and_then(|database| database.constraint())
    {
        Some("branches_company_code_unique") => BranchError::DuplicateCode,
        Some("branches_parent_same_company" | "branches_parent_not_self") => {
            BranchError::InvalidParent
        }
        _ => BranchError::Storage(error.into()),
    }
}

async fn check_parent(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    branch: Uuid,
    parent: Uuid,
) -> Result<(), BranchError> {
    let valid = sqlx::query_scalar::<_, bool>(
        "WITH RECURSIVE ancestors AS (
           SELECT id, parent_id FROM branches WHERE company_id = $1 AND id = $2
           UNION
           SELECT p.id, p.parent_id FROM branches p JOIN ancestors a ON p.id = a.parent_id
           WHERE p.company_id = $1
         )
         SELECT EXISTS (SELECT 1 FROM ancestors) AND NOT EXISTS (SELECT 1 FROM ancestors WHERE id = $3)",
    )
    .bind(company)
    .bind(parent)
    .bind(branch)
    .fetch_one(&mut **tx)
    .await
    .map_err(write_error)?;
    valid.then_some(()).ok_or(BranchError::InvalidParent)
}

pub struct PostgresBranches {
    pool: PgPool,
}

impl PostgresBranches {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
    async fn write_branch(
        &self,
        company: Uuid,
        existing: Option<Uuid>,
        changes: BranchChanges,
    ) -> Result<Option<Branch>, BranchError> {
        let mut tx = self.pool.begin().await.map_err(write_error)?;
        lock_company(&mut tx, company).await.map_err(write_error)?;
        let id = existing.unwrap_or_else(Uuid::new_v4);

        let statement = if existing.is_some() {
            "UPDATE branches SET name = $3, active = $4, code = $5, country_code = $6, parent_id = $7,
             address = $8, locality = $9, region = $10, postal_code = $11, phone_number = $12
             WHERE id = $1 AND company_id = $2 RETURNING *"
        } else {
            "INSERT INTO branches (id, company_id, name, active, code, country_code, parent_id,
             address, locality, region, postal_code, phone_number)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12) RETURNING *"
        };
        if let Some(parent) = changes.parent_id {
            if existing.is_some() {
                let exists = sqlx::query_scalar::<_, bool>(
                    "SELECT EXISTS (SELECT 1 FROM branches WHERE company_id = $1 AND id = $2)",
                )
                .bind(company)
                .bind(id)
                .fetch_one(&mut *tx)
                .await
                .map_err(write_error)?;
                if !exists {
                    return Ok(None);
                }
            }
            check_parent(&mut tx, company, id, parent).await?;
        }
        let row = sqlx::query_as::<_, BranchRow>(statement)
            .bind(id)
            .bind(company)
            .bind(changes.name)
            .bind(changes.active)
            .bind(changes.code)
            .bind(changes.country_code)
            .bind(changes.parent_id)
            .bind(changes.address)
            .bind(changes.locality)
            .bind(changes.region)
            .bind(changes.postal_code)
            .bind(changes.phone_number)
            .fetch_optional(&mut *tx)
            .await
            .map_err(write_error)?;
        tx.commit().await.map_err(write_error)?;
        Ok(row.map(Branch::from))
    }
}

pub(super) async fn company_branches(
    pool: &PgPool,
    company: Uuid,
) -> Result<Vec<Branch>, AccessError> {
    let rows = sqlx::query_as::<_, BranchRow>(
        "SELECT * FROM branches WHERE company_id = $1 ORDER BY lower(name), id",
    )
    .bind(company)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(Branch::from).collect())
}

impl BranchReader for PostgresBranches {
    async fn list(&self, company: Uuid) -> Result<Vec<Branch>, AccessError> {
        company_branches(&self.pool, company).await
    }
}

impl BranchWriter for PostgresBranches {
    async fn insert(&self, company: Uuid, changes: BranchChanges) -> Result<Branch, BranchError> {
        self.write_branch(company, None, changes)
            .await?
            .ok_or_else(|| BranchError::Storage("branch insert returned no row".into()))
    }

    async fn update(
        &self,
        company: Uuid,
        branch: Uuid,
        changes: BranchChanges,
    ) -> Result<Option<Branch>, BranchError> {
        self.write_branch(company, Some(branch), changes).await
    }
}
