use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::{
    application::{
        access::CompanyContext,
        approvals::Decision,
        kpis::{
            BranchApproval, BranchDecision, BranchRequestKey, KpiBranchApprovalRepository,
            KpiError, SubmittedTarget,
        },
    },
    domain::approval_stages::{
        PassedStage, StageOutcome, StageSelectionError, after_pass, evaluate_votes, select_stage,
    },
};

use super::{
    access::{ActorScopeError, actor_scope},
    postgres_transactions::lock_company,
};

pub struct PostgresKpiApprovals {
    pool: PgPool,
}

impl PostgresKpiApprovals {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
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

pub(super) fn branch_status(value: &str) -> Result<BranchDecision, KpiError> {
    match value {
        "pending" => Ok(BranchDecision::Pending),
        "active" => Ok(BranchDecision::Active),
        "rejected" => Ok(BranchDecision::Rejected),
        _ => Err(KpiError::Storage("invalid stored KPI branch status".into())),
    }
}

impl KpiBranchApprovalRepository for PostgresKpiApprovals {
    async fn branch_approval(
        &self,
        actor: &CompanyContext,
        key: BranchRequestKey,
    ) -> Result<BranchApproval, KpiError> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await?;
        let employee = employee(&mut tx, actor).await?;
        let company = actor.company_id;
        let (name, status, parallel, current): (String, String, bool, i32) = sqlx::query_as(
            "SELECT k.name,r.status,r.parallel,r.current_stage FROM kpi_branch_requests r
             JOIN kpis k ON k.company_id=r.company_id AND k.id=r.kpi_id
             WHERE r.company_id=$1 AND r.kpi_id=$2 AND r.branch_id=$3
             AND ($4 OR EXISTS (SELECT 1 FROM kpi_branch_approvers a
               WHERE (a.company_id,a.kpi_id,a.branch_id)=(r.company_id,r.kpi_id,r.branch_id)
                 AND a.employee_id=$5))",
        )
        .bind(company)
        .bind(key.kpi_id)
        .bind(key.branch_id)
        .bind(actor.policy.can_manage_company())
        .bind(employee)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(KpiError::NotFound)?;
        let status = branch_status(&status)?;
        let eligible_stages = if status == BranchDecision::Pending {
            sqlx::query_scalar(
                "SELECT a.stage FROM kpi_branch_approvers a
                 JOIN kpi_branch_stages s USING(company_id,kpi_id,branch_id,stage)
                 WHERE a.company_id=$1 AND a.kpi_id=$2 AND a.branch_id=$3 AND a.employee_id=$4
                   AND a.vote IS NULL AND NOT s.passed AND ($5 OR a.stage=$6)
                 ORDER BY a.stage",
            )
            .bind(company)
            .bind(key.kpi_id)
            .bind(key.branch_id)
            .bind(employee)
            .bind(parallel)
            .bind(current)
            .fetch_all(&mut *tx)
            .await?
        } else {
            Vec::new()
        };
        let targets = sqlx::query_as::<_, (Uuid, String, String, rust_decimal::Decimal)>(
            "SELECT a.employee_id,e.name,e.company_employee_id,a.submitted_target FROM kpi_assignments a
             JOIN employees e ON (e.company_id,e.id)=(a.company_id,a.employee_id)
             WHERE a.company_id=$1 AND a.kpi_id=$2 AND a.branch_id=$3 ORDER BY lower(e.name),e.id",
        )
        .bind(company)
        .bind(key.kpi_id)
        .bind(key.branch_id)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(BranchApproval {
            name,
            status,
            eligible_stages,
            targets: targets
                .into_iter()
                .map(
                    |(employee_id, employee_name, company_employee_id, target)| SubmittedTarget {
                        employee_id,
                        employee_name,
                        company_employee_id,
                        target,
                    },
                )
                .collect(),
        })
    }

    async fn decide_branch(
        &self,
        actor: &CompanyContext,
        key: BranchRequestKey,
        requested_stage: Option<i32>,
        decision: Decision,
    ) -> Result<BranchDecision, KpiError> {
        let company = actor.company_id;
        let mut tx = self.pool.begin().await?;
        lock_company(&mut tx, company).await?;
        let employee = employee(&mut tx, actor).await?.ok_or(KpiError::Forbidden)?;
        let (status, parallel, current): (String, bool, i32) = sqlx::query_as(
            "SELECT r.status,r.parallel,r.current_stage FROM kpi_branch_requests r
             WHERE r.company_id=$1 AND r.kpi_id=$2 AND r.branch_id=$3
             AND EXISTS (SELECT 1 FROM kpi_branch_approvers a
               WHERE (a.company_id,a.kpi_id,a.branch_id)=(r.company_id,r.kpi_id,r.branch_id)
                 AND a.employee_id=$4)
             FOR UPDATE",
        )
        .bind(company)
        .bind(key.kpi_id)
        .bind(key.branch_id)
        .bind(employee)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(KpiError::NotFound)?;
        if status != "pending" {
            return Err(KpiError::Conflict);
        }
        let stage =
            select_stage(parallel, current, requested_stage).map_err(|error| match error {
                StageSelectionError::Required => KpiError::StageRequired,
                StageSelectionError::NotCurrent => KpiError::Forbidden,
            })?;
        let vote = match decision {
            Decision::Approve => "approved",
            Decision::Reject => "rejected",
        };
        let updated = sqlx::query(
            "UPDATE kpi_branch_approvers a SET vote=$6,voted_at=now()
             FROM kpi_branch_stages s
             WHERE (s.company_id,s.kpi_id,s.branch_id,s.stage)=(a.company_id,a.kpi_id,a.branch_id,a.stage)
               AND a.company_id=$1 AND a.kpi_id=$2 AND a.branch_id=$3 AND a.stage=$4
               AND a.employee_id=$5 AND a.vote IS NULL AND NOT s.passed",
        )
        .bind(company).bind(key.kpi_id).bind(key.branch_id).bind(stage).bind(employee).bind(vote)
        .execute(&mut *tx).await?;
        if updated.rows_affected() == 0 {
            return Err(KpiError::Conflict);
        }

        let (all_required, approved, rejected, waiting): (bool, bool, bool, bool) = sqlx::query_as(
            "SELECT s.all_required,coalesce(bool_or(a.vote='approved'),false),
                    coalesce(bool_or(a.vote='rejected'),false),bool_or(a.vote IS NULL)
             FROM kpi_branch_stages s JOIN kpi_branch_approvers a USING(company_id,kpi_id,branch_id,stage)
             WHERE s.company_id=$1 AND s.kpi_id=$2 AND s.branch_id=$3 AND s.stage=$4
             GROUP BY s.all_required",
        )
        .bind(company).bind(key.kpi_id).bind(key.branch_id).bind(stage).fetch_one(&mut *tx).await?;

        let (status, next_stage) = match evaluate_votes(all_required, approved, rejected, waiting) {
            StageOutcome::Waiting => ("pending", current),
            StageOutcome::Failed => ("rejected", current),
            StageOutcome::Passed => {
                sqlx::query(
                    "UPDATE kpi_branch_stages SET passed=true
                     WHERE company_id=$1 AND kpi_id=$2 AND branch_id=$3 AND stage=$4",
                )
                .bind(company)
                .bind(key.kpi_id)
                .bind(key.branch_id)
                .bind(stage)
                .execute(&mut *tx)
                .await?;
                let next = sqlx::query_scalar(
                    "SELECT min(stage) FROM kpi_branch_stages
                     WHERE company_id=$1 AND kpi_id=$2 AND branch_id=$3 AND NOT passed",
                )
                .bind(company)
                .bind(key.kpi_id)
                .bind(key.branch_id)
                .fetch_one(&mut *tx)
                .await?;
                match after_pass(parallel, next) {
                    PassedStage::AdvanceTo(next) => ("pending", next),
                    PassedStage::WaitForParallelStages => ("pending", current),
                    PassedStage::Finalize => ("active", current),
                }
            }
        };
        sqlx::query(
            "UPDATE kpi_branch_requests SET status=$4,current_stage=$5
             WHERE company_id=$1 AND kpi_id=$2 AND branch_id=$3",
        )
        .bind(company)
        .bind(key.kpi_id)
        .bind(key.branch_id)
        .bind(status)
        .bind(next_stage)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        branch_status(status)
    }
}
