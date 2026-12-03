use sqlx::PgPool;
use uuid::Uuid;

use super::postgres_transactions::lock_company;
use crate::application::{
    company_data::CompanyDataError as Error,
    users::{Member, MemberChanges, MembershipReader, MembershipWriter},
};

pub struct PostgresMemberships {
    pool: PgPool,
}

impl PostgresMemberships {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[derive(sqlx::FromRow)]
struct MemberRow {
    id: Uuid,
    email: Option<String>,
    employee_id: Option<Uuid>,
    active: bool,
    company_admin: bool,
    employee_access: bool,
    branch_ids: Vec<Uuid>,
}

impl MembershipReader for PostgresMemberships {
    async fn members(&self, company: Uuid) -> Result<Vec<Member>, Error> {
        let rows=sqlx::query_as::<_,MemberRow>(
            "SELECT m.id,u.email,m.employee_id,m.active,
              coalesce(bool_or(g.role='company_admin'),false) AS company_admin,
              coalesce(bool_or(g.role='employee'),false) AS employee_access,
              coalesce(array_agg(g.branch_id) FILTER (WHERE g.branch_id IS NOT NULL),'{}') AS branch_ids
             FROM company_memberships m JOIN users u ON u.id=m.user_id
             LEFT JOIN access_grants g ON g.company_id=m.company_id AND g.membership_id=m.id
             WHERE m.company_id=$1 GROUP BY m.id,u.email ORDER BY u.email NULLS LAST,m.id",
        ).bind(company).fetch_all(&self.pool).await?;
        Ok(rows
            .into_iter()
            .map(|r| Member {
                id: r.id,
                email: r.email,
                employee_id: r.employee_id,
                active: r.active,
                company_admin: r.company_admin,
                employee_access: r.employee_access,
                branch_ids: r.branch_ids,
            })
            .collect())
    }
}

impl MembershipWriter for PostgresMemberships {
    async fn update_member(&self, company: Uuid, changes: MemberChanges) -> Result<(), Error> {
        let mut tx = self.pool.begin().await?;
        lock_company(&mut tx, company).await?;
        let updated=sqlx::query(
            "UPDATE company_memberships SET active=$3, employee_id=$4 WHERE company_id=$1 AND id=$2"
        ).bind(company).bind(changes.id).bind(changes.active).bind(changes.employee_id).execute(&mut *tx).await?;
        if updated.rows_affected() == 0 {
            return Err(Error::NotFound);
        }
        sqlx::query("DELETE FROM access_grants WHERE company_id=$1 AND membership_id=$2")
            .bind(company)
            .bind(changes.id)
            .execute(&mut *tx)
            .await?;
        let roles = [
            changes.company_admin.then_some(("company_admin", None)),
            changes.employee_access.then_some(("employee", None)),
        ]
        .into_iter()
        .flatten()
        .chain(
            changes
                .branch_ids
                .into_iter()
                .map(|id| ("branch_admin", Some(id))),
        );
        for (role, branch) in roles {
            sqlx::query("INSERT INTO access_grants(id,company_id,membership_id,role,branch_id) VALUES($1,$2,$3,$4,$5)")
                .bind(Uuid::new_v4()).bind(company).bind(changes.id).bind(role).bind(branch).execute(&mut *tx).await?;
        }
        let has_admin=sqlx::query_scalar::<_,bool>(
            "SELECT EXISTS(SELECT 1 FROM company_memberships m JOIN users u ON u.id=m.user_id AND u.active
             JOIN access_grants g ON g.company_id=m.company_id AND g.membership_id=m.id
             WHERE m.company_id=$1 AND m.active AND g.role='company_admin')"
        ).bind(company).fetch_one(&mut *tx).await?;
        if !has_admin {
            return Err(Error::Invalid);
        }
        tx.commit().await?;
        Ok(())
    }
}
