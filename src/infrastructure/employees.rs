use chrono::NaiveDate;
use sqlx::PgPool;
use uuid::Uuid;

use super::branches::company_branches;
use crate::application::{
    access::CompanyContext,
    company_data::CompanyDataError as Error,
    employees::{
        AssignmentChanges, Employee, EmployeeChanges, EmployeeDirectory, EmployeeWriter,
        WorkAssignment, Workforce,
    },
};

pub struct PostgresEmployees {
    pool: PgPool,
}

impl PostgresEmployees {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[derive(sqlx::FromRow)]
struct EmployeeRow {
    id: Uuid,
    company_employee_id: String,
    name: String,
    active: bool,
}
#[derive(sqlx::FromRow)]
struct AssignmentRow {
    id: Uuid,
    employee_id: Uuid,
    branch_id: Uuid,
    position_id: Option<Uuid>,
    manager_id: Option<Uuid>,
    starts_on: NaiveDate,
    ends_on: Option<NaiveDate>,
}

impl EmployeeDirectory for PostgresEmployees {
    async fn workforce(&self, actor: &CompanyContext) -> Result<Workforce, Error> {
        let company = actor.company_id;
        let today = sqlx::query_scalar(
            "SELECT (now() AT TIME ZONE time_zone)::date FROM companies WHERE id=$1",
        )
        .bind(company)
        .fetch_one(&self.pool)
        .await?;
        let branches: Vec<_> = company_branches(&self.pool, company)
            .await
            .map_err(Error::Storage)?
            .into_iter()
            .filter(|branch| actor.policy.can_manage_branch(branch.id))
            .map(|branch| branch.id)
            .collect();
        let employees: Vec<_> = sqlx::query_as::<_, EmployeeRow>(
            "SELECT e.id,e.company_employee_id,e.name,e.active FROM employees e
             WHERE e.company_id=$1 AND ($2 OR EXISTS (
                SELECT 1 FROM work_assignments w WHERE w.employee_id=e.id AND w.branch_id=ANY($3)
                  AND w.starts_on<=$4 AND (w.ends_on IS NULL OR w.ends_on>$4)
             )) ORDER BY lower(e.name),e.id",
        )
        .bind(company)
        .bind(actor.policy.can_manage_company())
        .bind(&branches)
        .bind(today)
        .fetch_all(&self.pool)
        .await?
        .into_iter()
        .map(|r| Employee {
            id: r.id,
            company_employee_id: r.company_employee_id,
            name: r.name,
            active: r.active,
        })
        .collect();
        let employee_ids: Vec<_> = employees.iter().map(|employee| employee.id).collect();
        let assignments = sqlx::query_as::<_,AssignmentRow>(
            "SELECT id,employee_id,branch_id,position_id,manager_id,starts_on,ends_on FROM work_assignments
             WHERE company_id=$1 AND employee_id=ANY($2) AND branch_id=ANY($3) ORDER BY starts_on DESC,id")
            .bind(company).bind(&employee_ids).bind(&branches).fetch_all(&self.pool).await?.into_iter()
            .map(|r| WorkAssignment { id:r.id,employee_id:r.employee_id,branch_id:r.branch_id,position_id:r.position_id,manager_id:r.manager_id,starts_on:r.starts_on,ends_on:r.ends_on }).collect();
        Ok(Workforce {
            today,
            employees,
            assignments,
        })
    }
}

impl EmployeeWriter for PostgresEmployees {
    async fn save_employee(&self, company: Uuid, changes: EmployeeChanges) -> Result<Uuid, Error> {
        if let Some(id) = changes.id {
            sqlx::query_scalar("UPDATE employees SET company_employee_id=$3,name=$4,active=$5 WHERE company_id=$1 AND id=$2 RETURNING id")
                .bind(company).bind(id).bind(changes.company_employee_id).bind(changes.name).bind(changes.active)
                .fetch_optional(&self.pool).await?.ok_or(Error::NotFound)
        } else {
            Ok(sqlx::query_scalar("INSERT INTO employees(id,company_id,company_employee_id,name,active) VALUES($1,$2,$3,$4,$5) RETURNING id")
                .bind(Uuid::new_v4()).bind(company).bind(changes.company_employee_id).bind(changes.name).bind(changes.active)
                .fetch_one(&self.pool).await?)
        }
    }

    async fn replace_assignment(
        &self,
        actor: &CompanyContext,
        employee: Uuid,
        changes: AssignmentChanges,
    ) -> Result<(), Error> {
        let company = actor.company_id;
        let mut tx = self.pool.begin().await?;
        sqlx::query("SELECT id FROM employees WHERE company_id=$1 AND id=$2 FOR UPDATE")
            .bind(company)
            .bind(employee)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(Error::NotFound)?;
        if !actor.policy.can_manage_company() {
            let current_branch = sqlx::query_scalar::<_, Uuid>(
                "SELECT w.branch_id FROM work_assignments w JOIN companies c ON c.id=w.company_id
                 WHERE w.company_id=$1 AND w.employee_id=$2
                 AND daterange(w.starts_on,w.ends_on,'[)') @> (now() AT TIME ZONE c.time_zone)::date",
            )
            .bind(company).bind(employee).fetch_optional(&mut *tx).await?;
            if !current_branch.is_some_and(|branch| actor.policy.can_manage_branch(branch)) {
                return Err(Error::NotFound);
            }
        }
        let previous = sqlx::query_as::<_,(Uuid,Uuid,NaiveDate,Option<NaiveDate>)>(
            "SELECT id,branch_id,starts_on,ends_on FROM work_assignments WHERE company_id=$1 AND employee_id=$2 ORDER BY starts_on DESC LIMIT 1")
            .bind(company).bind(employee).fetch_optional(&mut *tx).await?;
        if let Some((id, branch, start, end)) = previous {
            if !actor.policy.can_manage_branch(branch) {
                return Err(Error::NotFound);
            }
            if changes.starts_on <= start {
                return Err(Error::Invalid);
            }
            if end.is_none_or(|day| day > changes.starts_on) {
                sqlx::query("UPDATE work_assignments SET ends_on=$2 WHERE id=$1")
                    .bind(id)
                    .bind(changes.starts_on)
                    .execute(&mut *tx)
                    .await?;
            }
        } else if !actor.policy.can_manage_company() {
            return Err(Error::Forbidden);
        }
        sqlx::query("INSERT INTO work_assignments(id,company_id,employee_id,branch_id,position_id,manager_id,starts_on,ends_on) VALUES($1,$2,$3,$4,$5,$6,$7,$8)")
            .bind(Uuid::new_v4()).bind(company).bind(employee).bind(changes.branch_id).bind(changes.position_id)
            .bind(changes.manager_id).bind(changes.starts_on).bind(changes.ends_on).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }
}
