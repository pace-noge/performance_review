use rust_decimal::Decimal;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::application::{
    access::CompanyContext,
    approvals::Decision,
    kpis::{
        KpiError, KpiTargetApprovalRepository, KpiTargetRepository, TargetApproval, TargetChange,
        TargetDecision, TargetSubmission,
    },
    settings::Workflow,
};

use super::{
    access::{ActorScopeError, actor_scope},
    approvals::resolve_kpi_stages,
    postgres_transactions::lock_company,
    settings::effective_approval_policy,
};

pub struct PostgresKpiTargets {
    pool: PgPool,
}

impl PostgresKpiTargets {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[derive(sqlx::FromRow)]
struct ActiveTarget {
    branch_id: Uuid,
    default_target: Decimal,
    effective_target: Decimal,
    target_revision: i64,
}

struct TargetRevision {
    id: Uuid,
    kpi_id: Uuid,
    employee_id: Uuid,
    expected_revision: i64,
    proposed_target: Decimal,
    proposed_override: Option<Decimal>,
}

async fn apply_target(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    revision: &TargetRevision,
) -> Result<(), KpiError> {
    let result = sqlx::query(
        "UPDATE kpi_assignments SET target_override=$5,target_revision=target_revision+1
         WHERE company_id=$1 AND kpi_id=$2 AND employee_id=$3 AND target_revision=$4",
    )
    .bind(company)
    .bind(revision.kpi_id)
    .bind(revision.employee_id)
    .bind(revision.expected_revision)
    .bind(revision.proposed_override)
    .execute(&mut **tx)
    .await?;
    if result.rows_affected() != 1 {
        return Err(KpiError::Conflict);
    }
    Ok(())
}

impl KpiTargetRepository for PostgresKpiTargets {
    async fn propose(
        &self,
        actor: &CompanyContext,
        change: TargetChange,
    ) -> Result<TargetSubmission, KpiError> {
        let company = actor.company_id;
        let mut tx = self.pool.begin().await?;
        lock_company(&mut tx, company).await?;
        let scope = actor_scope(&mut *tx, actor)
            .await
            .map_err(|error| match error {
                ActorScopeError::Inactive => KpiError::Forbidden,
                ActorScopeError::Storage(error) => error.into(),
            })?;
        let active: ActiveTarget = sqlx::query_as(
            "SELECT a.branch_id,k.default_target,coalesce(a.target_override,k.default_target) AS effective_target,
                    a.target_revision FROM kpi_assignments a
             JOIN kpis k ON k.company_id=a.company_id AND k.id=a.kpi_id
             JOIN kpi_branch_requests r ON (r.company_id,r.kpi_id,r.branch_id)=(a.company_id,a.kpi_id,a.branch_id)
             WHERE a.company_id=$1 AND a.kpi_id=$2
               AND a.employee_id=$3 AND r.status='active' FOR UPDATE OF a",
        )
        .bind(company).bind(change.kpi_id).bind(change.employee_id)
        .fetch_optional(&mut *tx).await?.ok_or(KpiError::NotFound)?;
        super::legacy_kpi_migration::ensure_unlinked(
            &mut tx,
            company,
            change.kpi_id,
            change.employee_id,
        )
        .await?;
        if active.target_revision != change.expected_revision {
            return Err(KpiError::Conflict);
        }
        let pending: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM kpi_target_revisions
             WHERE company_id=$1 AND kpi_id=$2 AND employee_id=$3 AND status='pending')",
        )
        .bind(company)
        .bind(change.kpi_id)
        .bind(change.employee_id)
        .fetch_one(&mut *tx)
        .await?;
        if pending {
            return Err(KpiError::Conflict);
        }

        let policy = effective_approval_policy(
            &mut *tx,
            company,
            Workflow::KpiTargetChange,
            Some(active.branch_id),
        )
        .await?;
        let (parallel, stages) = match policy {
            Some(policy) => (
                policy.parallel,
                resolve_kpi_stages(
                    &mut tx,
                    company,
                    policy.id,
                    active.branch_id,
                    &[change.employee_id],
                    scope.employee_id,
                    scope.today,
                )
                .await?,
            ),
            None => (false, Vec::new()),
        };
        let revision = TargetRevision {
            id: Uuid::new_v4(),
            kpi_id: change.kpi_id,
            employee_id: change.employee_id,
            expected_revision: change.expected_revision,
            proposed_target: change.target_override.unwrap_or(active.default_target),
            proposed_override: change.target_override,
        };
        let pending = !stages.is_empty();
        sqlx::query(
            "INSERT INTO kpi_target_revisions(company_id,id,kpi_id,employee_id,branch_id,submitted_by,
                    expected_revision,previous_target,proposed_target,proposed_override,status,parallel)
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)",
        )
        .bind(company).bind(revision.id).bind(revision.kpi_id).bind(revision.employee_id)
        .bind(active.branch_id).bind(actor.membership_id).bind(revision.expected_revision)
        .bind(active.effective_target).bind(revision.proposed_target).bind(revision.proposed_override)
        .bind(if pending { "pending" } else { "applied" }).bind(parallel)
        .execute(&mut *tx).await?;
        for stage in stages {
            sqlx::query(
                "INSERT INTO kpi_target_revision_stages(company_id,revision_id,stage,all_required)
                 VALUES($1,$2,$3,$4)",
            )
            .bind(company)
            .bind(revision.id)
            .bind(stage.stage)
            .bind(stage.all_required)
            .execute(&mut *tx)
            .await?;
            sqlx::query(
                "INSERT INTO kpi_target_revision_approvers(company_id,revision_id,stage,employee_id)
                 SELECT $1,$2,$3,unnest($4::uuid[])",
            )
            .bind(company).bind(revision.id).bind(stage.stage).bind(stage.approvers)
            .execute(&mut *tx).await?;
        }
        if !pending {
            apply_target(&mut tx, company, &revision).await?;
        }
        tx.commit().await?;
        Ok(if pending {
            TargetSubmission::Pending(revision.id)
        } else {
            TargetSubmission::Applied(revision.id)
        })
    }
}

#[derive(sqlx::FromRow)]
struct ApprovalRow {
    id: Uuid,
    kpi_id: Uuid,
    branch_id: Uuid,
    employee_id: Uuid,
    previous_target: Decimal,
    proposed_target: Decimal,
    proposed_override: Option<Decimal>,
    expected_revision: i64,
    status: String,
    parallel: bool,
    current_stage: i32,
}

fn target_status(value: &str) -> Result<TargetDecision, KpiError> {
    match value {
        "pending" => Ok(TargetDecision::Pending),
        "applied" => Ok(TargetDecision::Applied),
        "rejected" => Ok(TargetDecision::Rejected),
        _ => Err(KpiError::Storage(
            "invalid stored KPI target revision status".into(),
        )),
    }
}

impl KpiTargetApprovalRepository for PostgresKpiTargets {
    async fn target_approval(
        &self,
        actor: &CompanyContext,
        id: Uuid,
    ) -> Result<TargetApproval, KpiError> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await?;
        let employee = actor_employee(&mut tx, actor).await?;
        let company = actor.company_id;
        let row = sqlx::query_as::<_, ApprovalRow>(
            "SELECT r.* FROM kpi_target_revisions r WHERE r.company_id=$1 AND r.id=$2
             AND ($3 OR EXISTS (SELECT 1 FROM kpi_target_revision_approvers a
               WHERE a.company_id=r.company_id AND a.revision_id=r.id AND a.employee_id=$4))",
        )
        .bind(company)
        .bind(id)
        .bind(actor.policy.can_manage_company())
        .bind(employee)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(KpiError::NotFound)?;
        let status = target_status(&row.status)?;
        let eligible_stages = if status == TargetDecision::Pending {
            sqlx::query_scalar(
                "SELECT a.stage FROM kpi_target_revision_approvers a
                 JOIN kpi_target_revision_stages s USING(company_id,revision_id,stage)
                 WHERE a.company_id=$1 AND a.revision_id=$2 AND a.employee_id=$3
                   AND a.vote IS NULL AND NOT s.passed AND ($4 OR a.stage=$5)
                 ORDER BY a.stage",
            )
            .bind(company)
            .bind(id)
            .bind(employee)
            .bind(row.parallel)
            .bind(row.current_stage)
            .fetch_all(&mut *tx)
            .await?
        } else {
            Vec::new()
        };
        let (employee_name, company_employee_id) = sqlx::query_as(
            "SELECT name,company_employee_id FROM employees WHERE company_id=$1 AND id=$2",
        )
        .bind(company)
        .bind(row.employee_id)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(TargetApproval {
            kpi_id: row.kpi_id,
            branch_id: row.branch_id,
            employee_id: row.employee_id,
            employee_name,
            company_employee_id,
            previous_target: row.previous_target,
            proposed_target: row.proposed_target,
            status,
            eligible_stages,
        })
    }

    async fn decide_target(
        &self,
        actor: &CompanyContext,
        id: Uuid,
        requested_stage: Option<i32>,
        decision: Decision,
    ) -> Result<TargetDecision, KpiError> {
        use crate::domain::approval_stages::{
            PassedStage, StageOutcome, StageSelectionError, after_pass, evaluate_votes,
            select_stage,
        };

        let company = actor.company_id;
        let mut tx = self.pool.begin().await?;
        lock_company(&mut tx, company).await?;
        let employee = actor_employee(&mut tx, actor)
            .await?
            .ok_or(KpiError::Forbidden)?;
        let row = sqlx::query_as::<_, ApprovalRow>(
            "SELECT r.* FROM kpi_target_revisions r WHERE r.company_id=$1 AND r.id=$2
             AND EXISTS (SELECT 1 FROM kpi_target_revision_approvers a
               WHERE a.company_id=r.company_id AND a.revision_id=r.id AND a.employee_id=$3)
             FOR UPDATE",
        )
        .bind(company)
        .bind(id)
        .bind(employee)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(KpiError::NotFound)?;
        if target_status(&row.status)? != TargetDecision::Pending {
            return Err(KpiError::Conflict);
        }
        let stage =
            select_stage(row.parallel, row.current_stage, requested_stage).map_err(|error| {
                match error {
                    StageSelectionError::Required => KpiError::StageRequired,
                    StageSelectionError::NotCurrent => KpiError::Forbidden,
                }
            })?;
        let vote = match decision {
            Decision::Approve => "approved",
            Decision::Reject => "rejected",
        };
        let updated = sqlx::query(
            "UPDATE kpi_target_revision_approvers a SET vote=$5,voted_at=now()
             FROM kpi_target_revision_stages s
             WHERE (s.company_id,s.revision_id,s.stage)=(a.company_id,a.revision_id,a.stage)
               AND a.company_id=$1 AND a.revision_id=$2 AND a.stage=$3
               AND a.employee_id=$4 AND a.vote IS NULL AND NOT s.passed",
        )
        .bind(company)
        .bind(id)
        .bind(stage)
        .bind(employee)
        .bind(vote)
        .execute(&mut *tx)
        .await?;
        if updated.rows_affected() != 1 {
            return Err(KpiError::Conflict);
        }

        let (all_required, approved, rejected, waiting): (bool, bool, bool, bool) = sqlx::query_as(
            "SELECT s.all_required,coalesce(bool_or(a.vote='approved'),false),
                    coalesce(bool_or(a.vote='rejected'),false),bool_or(a.vote IS NULL)
             FROM kpi_target_revision_stages s JOIN kpi_target_revision_approvers a USING(company_id,revision_id,stage)
             WHERE s.company_id=$1 AND s.revision_id=$2 AND s.stage=$3 GROUP BY s.all_required",
        )
        .bind(company).bind(id).bind(stage).fetch_one(&mut *tx).await?;

        let (status, next_stage) = match evaluate_votes(all_required, approved, rejected, waiting) {
            StageOutcome::Waiting => ("pending", row.current_stage),
            StageOutcome::Failed => ("rejected", row.current_stage),
            StageOutcome::Passed => {
                sqlx::query(
                    "UPDATE kpi_target_revision_stages SET passed=true
                     WHERE company_id=$1 AND revision_id=$2 AND stage=$3",
                )
                .bind(company)
                .bind(id)
                .bind(stage)
                .execute(&mut *tx)
                .await?;
                let next = sqlx::query_scalar(
                    "SELECT min(stage) FROM kpi_target_revision_stages
                     WHERE company_id=$1 AND revision_id=$2 AND NOT passed",
                )
                .bind(company)
                .bind(id)
                .fetch_one(&mut *tx)
                .await?;
                match after_pass(row.parallel, next) {
                    PassedStage::AdvanceTo(next) => ("pending", next),
                    PassedStage::WaitForParallelStages => ("pending", row.current_stage),
                    PassedStage::Finalize => {
                        apply_target(
                            &mut tx,
                            company,
                            &TargetRevision {
                                id: row.id,
                                kpi_id: row.kpi_id,
                                employee_id: row.employee_id,
                                expected_revision: row.expected_revision,
                                proposed_target: row.proposed_target,
                                proposed_override: row.proposed_override,
                            },
                        )
                        .await?;
                        ("applied", row.current_stage)
                    }
                }
            }
        };
        sqlx::query("UPDATE kpi_target_revisions SET status=$3,current_stage=$4 WHERE company_id=$1 AND id=$2")
            .bind(company).bind(id).bind(status).bind(next_stage).execute(&mut *tx).await?;
        tx.commit().await?;
        target_status(status)
    }
}

async fn actor_employee(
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
