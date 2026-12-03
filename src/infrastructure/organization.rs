use sqlx::PgPool;
use uuid::Uuid;

use super::{branches::company_branches, postgres_transactions::lock_company};
use crate::application::{
    access::CompanyContext,
    organization::{
        Change, Directory, Job, OrganizationDirectory, OrganizationError as Error,
        OrganizationWriter, Position, Unit,
    },
};

pub struct PostgresOrganization {
    pool: PgPool,
}

impl PostgresOrganization {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl OrganizationDirectory for PostgresOrganization {
    async fn directory(&self, actor: &CompanyContext) -> Result<Directory, Error> {
        let company = actor.company_id;
        let units = sqlx::query_as::<_, (Uuid, String, Option<Uuid>)>("SELECT id,name,parent_id FROM organizational_units WHERE company_id=$1 ORDER BY lower(name),id")
            .bind(company).fetch_all(&self.pool).await?.into_iter()
            .map(|(id,name,parent_id)| Unit {id,name,parent_id}).collect();
        let jobs = sqlx::query_as::<_, (Uuid, String)>(
            "SELECT id,name FROM jobs WHERE company_id=$1 ORDER BY lower(name),id",
        )
        .bind(company)
        .fetch_all(&self.pool)
        .await?
        .into_iter()
        .map(|(id, name)| Job { id, name })
        .collect();
        let branches: Vec<_> = company_branches(&self.pool, company)
            .await
            .map_err(Error::Storage)?
            .into_iter()
            .filter(|row| actor.policy.can_manage_branch(row.id))
            .collect();
        let branch_ids: Vec<_> = branches.iter().map(|branch| branch.id).collect();
        let positions = sqlx::query_as::<_, (Uuid,String,Uuid,Uuid,Uuid,bool)>(
            "SELECT id,name,branch_id,unit_id,job_id,active FROM positions WHERE company_id=$1 AND branch_id=ANY($2) ORDER BY lower(name),id")
            .bind(company).bind(&branch_ids).fetch_all(&self.pool).await?.into_iter()
            .map(|(id,name,branch_id,unit_id,job_id,active)| Position {id,name,branch_id,unit_id,job_id,active}).collect();
        Ok(Directory {
            units,
            jobs,
            positions,
            branches,
        })
    }
}

impl OrganizationWriter for PostgresOrganization {
    async fn save(&self, actor: &CompanyContext, change: Change) -> Result<Uuid, Error> {
        let company = actor.company_id;
        let mut tx = self.pool.begin().await?;
        lock_company(&mut tx, company).await?;
        let id = match change {
            Change::Unit {id,name,parent_id} => {
                if let (Some(id), Some(parent)) = (id, parent_id) {
                    let cycle = sqlx::query_scalar::<_,bool>(
                        "WITH RECURSIVE ancestors AS (
                           SELECT id,parent_id FROM organizational_units WHERE company_id=$1 AND id=$2
                           UNION SELECT u.id,u.parent_id FROM organizational_units u JOIN ancestors a ON a.parent_id=u.id WHERE u.company_id=$1
                         ) SELECT EXISTS(SELECT 1 FROM ancestors WHERE id=$3)")
                        .bind(company).bind(parent).bind(id).fetch_one(&mut *tx).await?;
                    if cycle { return Err(Error::Invalid); }
                }
                if let Some(id) = id {
                    sqlx::query_scalar("UPDATE organizational_units SET name=$3,parent_id=$4 WHERE company_id=$1 AND id=$2 RETURNING id")
                        .bind(company).bind(id).bind(name).bind(parent_id).fetch_optional(&mut *tx).await?
                } else {
                    Some(sqlx::query_scalar("INSERT INTO organizational_units(id,company_id,name,parent_id) VALUES($1,$2,$3,$4) RETURNING id")
                        .bind(Uuid::new_v4()).bind(company).bind(name).bind(parent_id).fetch_one(&mut *tx).await?)
                }
            }
            Change::Job {id,name} => {
                if let Some(id) = id {
                    sqlx::query_scalar("UPDATE jobs SET name=$3 WHERE company_id=$1 AND id=$2 RETURNING id")
                        .bind(company).bind(id).bind(name).fetch_optional(&mut *tx).await?
                } else {
                    Some(sqlx::query_scalar("INSERT INTO jobs(id,company_id,name) VALUES($1,$2,$3) RETURNING id")
                        .bind(Uuid::new_v4()).bind(company).bind(name).fetch_one(&mut *tx).await?)
                }
            }
            Change::Position {id,name,branch_id,unit_id,job_id,active} => {
                if let Some(id) = id {
                    let old = sqlx::query_scalar::<_,Uuid>("SELECT branch_id FROM positions WHERE company_id=$1 AND id=$2")
                        .bind(company).bind(id).fetch_optional(&mut *tx).await?.ok_or(Error::NotFound)?;
                    if !actor.policy.can_manage_branch(old) { return Err(Error::NotFound); }
                    sqlx::query_scalar("UPDATE positions SET name=$3,branch_id=$4,unit_id=$5,job_id=$6,active=$7 WHERE company_id=$1 AND id=$2 RETURNING id")
                        .bind(company).bind(id).bind(name).bind(branch_id).bind(unit_id).bind(job_id).bind(active).fetch_optional(&mut *tx).await?
                } else {
                    Some(sqlx::query_scalar("INSERT INTO positions(id,company_id,name,branch_id,unit_id,job_id,active) VALUES($1,$2,$3,$4,$5,$6,$7) RETURNING id")
                        .bind(Uuid::new_v4()).bind(company).bind(name).bind(branch_id).bind(unit_id).bind(job_id).bind(active).fetch_one(&mut *tx).await?)
                }
            }
        }.ok_or(Error::NotFound)?;
        tx.commit().await?;
        Ok(id)
    }
}
