use chrono::NaiveDate;
use rust_decimal::Decimal;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::application::{
    access::CompanyContext,
    kpis::{
        AssignmentTarget, BranchOutcome, BranchRequestKey, EmployeeKpi, InboxItem, KpiError,
        KpiWorkspaceReader, PendingApproval,
    },
};

use super::{
    access::{ActorScopeError, actor_scope},
    kpi_approvals::branch_status,
};

pub struct PostgresKpiWorkspace {
    pool: PgPool,
}

impl PostgresKpiWorkspace {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[derive(sqlx::FromRow)]
struct OutcomeRow {
    branch_id: Uuid,
    branch_name: String,
    status: String,
    employee_id: Uuid,
    effective_target: Decimal,
    target_revision: i64,
    pending_revision_id: Option<Uuid>,
}

#[derive(sqlx::FromRow)]
struct InboxRow {
    kpi_id: Uuid,
    branch_id: Uuid,
    revision_id: Option<Uuid>,
    name: String,
    branch_name: String,
    stages: Vec<i32>,
}

impl KpiWorkspaceReader for PostgresKpiWorkspace {
    async fn branch_outcomes(
        &self,
        actor: &CompanyContext,
        kpi: Uuid,
    ) -> Result<Vec<BranchOutcome>, KpiError> {
        if !actor.policy.can_manage_company() {
            return Err(KpiError::Forbidden);
        }
        let mut tx = self.pool.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await?;
        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM kpis WHERE company_id=$1 AND id=$2)")
                .bind(actor.company_id)
                .bind(kpi)
                .fetch_one(&mut *tx)
                .await?;
        if !exists {
            return Err(KpiError::NotFound);
        }
        let rows = sqlx::query_as::<_, OutcomeRow>(
            "SELECT r.branch_id,b.name AS branch_name,r.status,a.employee_id,
                    coalesce(a.target_override,k.default_target) AS effective_target,
                    a.target_revision,t.id AS pending_revision_id
             FROM kpi_branch_requests r
             JOIN kpis k ON (k.company_id,k.id)=(r.company_id,r.kpi_id)
             JOIN branches b ON (b.company_id,b.id)=(r.company_id,r.branch_id)
             JOIN kpi_assignments a ON (a.company_id,a.kpi_id,a.branch_id)=(r.company_id,r.kpi_id,r.branch_id)
             LEFT JOIN kpi_target_revisions t ON (t.company_id,t.kpi_id,t.employee_id)=(a.company_id,a.kpi_id,a.employee_id)
                    AND t.status='pending'
             WHERE r.company_id=$1 AND r.kpi_id=$2
             ORDER BY lower(b.name),r.branch_id,a.employee_id",
        )
        .bind(actor.company_id).bind(kpi).fetch_all(&mut *tx).await?;
        tx.commit().await?;
        let mut outcomes: Vec<BranchOutcome> = Vec::new();
        for row in rows {
            if outcomes
                .last()
                .is_none_or(|branch| branch.branch_id != row.branch_id)
            {
                outcomes.push(BranchOutcome {
                    branch_id: row.branch_id,
                    branch_name: row.branch_name,
                    status: branch_status(&row.status)?,
                    assignments: Vec::new(),
                });
            }
            outcomes
                .last_mut()
                .expect("current branch exists")
                .assignments
                .push(AssignmentTarget {
                    employee_id: row.employee_id,
                    effective_target: row.effective_target,
                    target_revision: row.target_revision,
                    pending_revision_id: row.pending_revision_id,
                });
        }
        Ok(outcomes)
    }

    async fn my_assignments(
        &self,
        actor: &CompanyContext,
        offset: u32,
    ) -> Result<Vec<EmployeeKpi>, KpiError> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await?;
        let Some(employee) = employee(&mut tx, actor).await? else {
            return Ok(Vec::new());
        };
        let rows = sqlx::query_as::<_, (Uuid, String, String, Decimal, NaiveDate, NaiveDate)>(
            "SELECT k.id,k.name,k.unit,coalesce(a.target_override,k.default_target),k.starts_on,k.ends_on
             FROM kpi_assignments a
             JOIN kpis k ON (k.company_id,k.id)=(a.company_id,a.kpi_id)
             JOIN kpi_branch_requests r ON (r.company_id,r.kpi_id,r.branch_id)=(a.company_id,a.kpi_id,a.branch_id)
             WHERE a.company_id=$1 AND a.employee_id=$2 AND r.status='active'
             ORDER BY k.starts_on DESC,k.id LIMIT 51 OFFSET $3",
        )
        .bind(actor.company_id).bind(employee).bind(i64::from(offset)).fetch_all(&mut *tx).await?;
        tx.commit().await?;
        Ok(rows
            .into_iter()
            .map(
                |(id, name, unit, effective_target, starts_on, ends_on)| EmployeeKpi {
                    employee_id: employee,
                    id,
                    name,
                    unit,
                    effective_target,
                    starts_on,
                    ends_on,
                },
            )
            .collect())
    }

    async fn approval_inbox(
        &self,
        actor: &CompanyContext,
        offset: u32,
    ) -> Result<Vec<InboxItem>, KpiError> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await?;
        let Some(employee) = employee(&mut tx, actor).await? else {
            return Ok(Vec::new());
        };
        let rows = sqlx::query_as::<_, InboxRow>(
            "WITH actionable AS (
               SELECT r.kpi_id,r.branch_id,NULL::uuid AS revision_id,a.stage
               FROM kpi_branch_requests r
               JOIN kpi_branch_approvers a USING(company_id,kpi_id,branch_id)
               JOIN kpi_branch_stages s USING(company_id,kpi_id,branch_id,stage)
               WHERE r.company_id=$1 AND a.employee_id=$2 AND r.status='pending'
                 AND a.vote IS NULL AND NOT s.passed AND (r.parallel OR a.stage=r.current_stage)
               UNION ALL
               SELECT r.kpi_id,r.branch_id,r.id,a.stage
               FROM kpi_target_revisions r
               JOIN kpi_target_revision_approvers a ON (a.company_id,a.revision_id)=(r.company_id,r.id)
               JOIN kpi_target_revision_stages s
                 ON (s.company_id,s.revision_id,s.stage)=(a.company_id,a.revision_id,a.stage)
               WHERE r.company_id=$1 AND a.employee_id=$2 AND r.status='pending'
                 AND a.vote IS NULL AND NOT s.passed AND (r.parallel OR a.stage=r.current_stage)
             )
             SELECT a.kpi_id,a.branch_id,a.revision_id,k.name,b.name AS branch_name,
                    array_agg(a.stage ORDER BY a.stage) AS stages
             FROM actionable a
             JOIN kpis k ON k.company_id=$1 AND k.id=a.kpi_id
             JOIN branches b ON b.company_id=$1 AND b.id=a.branch_id
             GROUP BY a.kpi_id,a.branch_id,a.revision_id,k.name,b.name
             ORDER BY lower(k.name),a.kpi_id,a.branch_id,a.revision_id LIMIT 51 OFFSET $3",
        )
        .bind(actor.company_id).bind(employee).bind(i64::from(offset)).fetch_all(&mut *tx).await?;
        tx.commit().await?;
        Ok(rows
            .into_iter()
            .map(|row| InboxItem {
                approval: match row.revision_id {
                    Some(id) => PendingApproval::TargetRevision(id),
                    None => PendingApproval::Branch(BranchRequestKey {
                        kpi_id: row.kpi_id,
                        branch_id: row.branch_id,
                    }),
                },
                name: row.name,
                branch_name: row.branch_name,
                stages: row.stages,
            })
            .collect())
    }
}

async fn employee(
    tx: &mut Transaction<'_, Postgres>,
    actor: &CompanyContext,
) -> Result<Option<Uuid>, KpiError> {
    actor_scope(&mut **tx, actor)
        .await
        .map(|scope| scope.employee_id)
        .map_err(|error| match error {
            ActorScopeError::Inactive => KpiError::Forbidden,
            ActorScopeError::Storage(error) => error.into(),
        })
}
