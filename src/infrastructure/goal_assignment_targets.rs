use chrono::NaiveDate;
use rust_decimal::Decimal;
use sqlx::{PgPool, Postgres, Transaction, types::Json};
use uuid::Uuid;

use crate::{
    application::{
        access::CompanyContext,
        approvals::Decision,
        goal_assignments::{
            BulkGoalError, BulkGoalTargetRepository, TargetChange, TargetDecision, TargetSubmission,
        },
        goals::GoalWriteError,
        kpis::KpiError,
        settings::Workflow,
    },
    domain::goals::Measurement,
};

use super::{
    access::{ActorScopeError, actor_scope},
    approvals::resolve_kpi_stages,
    goal_assignments::current_admin,
    goals::apply_assigned_target,
    postgres_transactions::lock_company,
    settings::effective_approval_policy,
};

pub struct PostgresGoalAssignmentTargets {
    pool: PgPool,
}
impl PostgresGoalAssignmentTargets {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[derive(sqlx::FromRow)]
struct TargetRow {
    batch_id: Uuid,
    employee_id: Uuid,
    submitted_by: Uuid,
    expected_version: i64,
    proposed_target: Decimal,
    proposed_override: Option<Decimal>,
    status: String,
    parallel: bool,
    current_stage: i32,
}

async fn apply(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    today: NaiveDate,
    row: &TargetRow,
) -> Result<(), BulkGoalError> {
    let goal: Uuid = sqlx::query_scalar(
        "SELECT goal_id FROM goal_assignment_recipients
         WHERE company_id=$1 AND batch_id=$2 AND employee_id=$3 AND goal_id IS NOT NULL",
    )
    .bind(company)
    .bind(row.batch_id)
    .bind(row.employee_id)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(BulkGoalError::NotFound)?;
    apply_assigned_target(
        tx,
        company,
        goal,
        row.submitted_by,
        today,
        row.expected_version,
        row.proposed_target,
    )
    .await
    .map_err(|error| match error {
        GoalWriteError::Storage(error) => BulkGoalError::Storage(error),
        GoalWriteError::VersionConflict | GoalWriteError::CloseoutConflict => {
            BulkGoalError::Conflict
        }
        GoalWriteError::NotFound => BulkGoalError::NotFound,
        _ => BulkGoalError::Invalid(
            crate::domain::goal_assignments::BulkGoalIssue::InvalidTarget(row.employee_id),
        ),
    })?;
    sqlx::query("UPDATE goal_assignment_recipients SET target_override=$4 WHERE company_id=$1 AND batch_id=$2 AND employee_id=$3")
        .bind(company).bind(row.batch_id).bind(row.employee_id).bind(row.proposed_override).execute(&mut **tx).await?;
    Ok(())
}

impl BulkGoalTargetRepository for PostgresGoalAssignmentTargets {
    async fn propose(
        &self,
        actor: &CompanyContext,
        change: TargetChange,
    ) -> Result<TargetSubmission, BulkGoalError> {
        let company = actor.company_id;
        let mut tx = self.pool.begin().await?;
        lock_company(&mut tx, company).await?;
        current_admin(&mut tx, actor).await?;
        let scope = actor_scope(&mut *tx, actor)
            .await
            .map_err(|error| match error {
                ActorScopeError::Inactive => BulkGoalError::Forbidden,
                ActorScopeError::Storage(error) => error.into(),
            })?;
        let (branch,version,Json(mut live),Json(default)):(Uuid,i64,Json<Measurement>,Json<Measurement>)=sqlx::query_as(
            "SELECT r.branch_id,g.approved_version,m.measurement,b.measurement
             FROM goal_assignment_recipients r
             JOIN goal_assignment_batches b ON (b.company_id,b.id)=(r.company_id,r.batch_id)
             JOIN goals g ON (g.company_id,g.id)=(r.company_id,r.goal_id)
             JOIN goal_key_results m ON (m.company_id,m.goal_id)=(g.company_id,g.id) AND m.is_goal_measurement
             WHERE r.company_id=$1 AND r.batch_id=$2 AND r.employee_id=$3
               AND NOT EXISTS(SELECT 1 FROM goal_closeouts c WHERE (c.company_id,c.goal_id)=(g.company_id,g.id))",
        ).bind(company).bind(change.batch_id).bind(change.employee_id)
        .fetch_optional(&mut *tx).await?.ok_or(BulkGoalError::NotFound)?;
        if version != change.expected_version {
            return Err(BulkGoalError::Conflict);
        }
        let pending: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM goal_assignment_target_revisions
             WHERE company_id=$1 AND batch_id=$2 AND employee_id=$3 AND status='pending')",
        )
        .bind(company)
        .bind(change.batch_id)
        .bind(change.employee_id)
        .fetch_one(&mut *tx)
        .await?;
        if pending {
            return Err(BulkGoalError::Conflict);
        }
        let (
            Measurement::Numeric { target, .. },
            Measurement::Numeric {
                target: default, ..
            },
        ) = (&mut live, default)
        else {
            return Err(BulkGoalError::Invalid(
                crate::domain::goal_assignments::BulkGoalIssue::InvalidMeasurement,
            ));
        };
        let previous = *target;
        let proposed = change.target_override.unwrap_or(default);
        *target = proposed;
        live.validate().map_err(|_| {
            BulkGoalError::Invalid(
                crate::domain::goal_assignments::BulkGoalIssue::InvalidTarget(change.employee_id),
            )
        })?;
        let policy =
            effective_approval_policy(&mut *tx, company, Workflow::KpiTargetChange, Some(branch))
                .await?;
        let (parallel, stages) = match policy {
            Some(policy) => (
                policy.parallel,
                resolve_kpi_stages(
                    &mut tx,
                    company,
                    policy.id,
                    branch,
                    &[change.employee_id],
                    scope.employee_id,
                    scope.today,
                )
                .await
                .map_err(|error| match error {
                    KpiError::InvalidApprovalRoute {
                        branch,
                        stage,
                        selector,
                    } => BulkGoalError::InvalidApprovalRoute {
                        branch,
                        stage,
                        selector,
                    },
                    KpiError::Storage(error) => BulkGoalError::Storage(error),
                    _ => BulkGoalError::Storage("unexpected approval routing error".into()),
                })?,
            ),
            None => (false, Vec::new()),
        };
        let id = Uuid::new_v4();
        let pending = !stages.is_empty();
        let row = TargetRow {
            batch_id: change.batch_id,
            employee_id: change.employee_id,
            submitted_by: actor.membership_id,
            expected_version: version,
            proposed_target: proposed,
            proposed_override: change.target_override,
            status: if pending { "pending" } else { "applied" }.into(),
            parallel,
            current_stage: 0,
        };
        sqlx::query(
            "INSERT INTO goal_assignment_target_revisions(company_id,id,batch_id,employee_id,submitted_by,
                 expected_version,previous_target,proposed_target,proposed_override,status,parallel)
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",
        ).bind(company).bind(id).bind(row.batch_id).bind(row.employee_id).bind(row.submitted_by)
        .bind(version).bind(previous).bind(proposed).bind(row.proposed_override).bind(&row.status).bind(parallel)
        .execute(&mut *tx).await?;
        for stage in stages {
            sqlx::query("INSERT INTO goal_assignment_target_stages(company_id,revision_id,stage,all_required) VALUES($1,$2,$3,$4)")
                .bind(company).bind(id).bind(stage.stage).bind(stage.all_required).execute(&mut *tx).await?;
            sqlx::query("INSERT INTO goal_assignment_target_approvers(company_id,revision_id,stage,employee_id) SELECT $1,$2,$3,unnest($4::uuid[])")
                .bind(company).bind(id).bind(stage.stage).bind(stage.approvers).execute(&mut *tx).await?;
        }
        if !pending {
            apply(&mut tx, company, scope.today, &row).await?;
        }
        tx.commit().await?;
        Ok(if pending {
            TargetSubmission::Pending(id)
        } else {
            TargetSubmission::Applied(id)
        })
    }

    async fn decide_target(
        &self,
        actor: &CompanyContext,
        id: Uuid,
        requested_stage: Option<i32>,
        decision: Decision,
    ) -> Result<TargetDecision, BulkGoalError> {
        use crate::domain::approval_stages::{
            PassedStage, StageOutcome, StageSelectionError, after_pass, evaluate_votes,
            select_stage,
        };

        let company = actor.company_id;
        let mut tx = self.pool.begin().await?;
        lock_company(&mut tx, company).await?;
        let scope = actor_scope(&mut *tx, actor)
            .await
            .map_err(|error| match error {
                ActorScopeError::Inactive => BulkGoalError::Forbidden,
                ActorScopeError::Storage(error) => error.into(),
            })?;
        let employee = scope.employee_id.ok_or(BulkGoalError::Forbidden)?;
        let row = sqlx::query_as::<_, TargetRow>(
            "SELECT r.* FROM goal_assignment_target_revisions r WHERE r.company_id=$1 AND r.id=$2
             AND EXISTS (SELECT 1 FROM goal_assignment_target_approvers a
               WHERE a.company_id=r.company_id AND a.revision_id=r.id AND a.employee_id=$3)
             FOR UPDATE",
        )
        .bind(company)
        .bind(id)
        .bind(employee)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(BulkGoalError::NotFound)?;
        if row.status != "pending" {
            return Err(BulkGoalError::Conflict);
        }
        let stage =
            select_stage(row.parallel, row.current_stage, requested_stage).map_err(|error| {
                match error {
                    StageSelectionError::Required => BulkGoalError::StageRequired,
                    StageSelectionError::NotCurrent => BulkGoalError::Forbidden,
                }
            })?;
        let vote = match decision {
            Decision::Approve => "approved",
            Decision::Reject => "rejected",
        };
        let updated = sqlx::query(
            "UPDATE goal_assignment_target_approvers a SET vote=$5,voted_at=now()
             FROM goal_assignment_target_stages s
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
            return Err(BulkGoalError::Conflict);
        }

        let (all_required, approved, rejected, waiting): (bool, bool, bool, bool) = sqlx::query_as(
            "SELECT s.all_required,coalesce(bool_or(a.vote='approved'),false),
                    coalesce(bool_or(a.vote='rejected'),false),bool_or(a.vote IS NULL)
             FROM goal_assignment_target_stages s JOIN goal_assignment_target_approvers a USING(company_id,revision_id,stage)
             WHERE s.company_id=$1 AND s.revision_id=$2 AND s.stage=$3 GROUP BY s.all_required",
        )
        .bind(company).bind(id).bind(stage).fetch_one(&mut *tx).await?;

        let (status, next_stage) = match evaluate_votes(all_required, approved, rejected, waiting) {
            StageOutcome::Waiting => ("pending", row.current_stage),
            StageOutcome::Failed => ("rejected", row.current_stage),
            StageOutcome::Passed => {
                sqlx::query(
                    "UPDATE goal_assignment_target_stages SET passed=true
                     WHERE company_id=$1 AND revision_id=$2 AND stage=$3",
                )
                .bind(company)
                .bind(id)
                .bind(stage)
                .execute(&mut *tx)
                .await?;
                let next = sqlx::query_scalar(
                    "SELECT min(stage) FROM goal_assignment_target_stages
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
                        apply(&mut tx, company, scope.today, &row).await?;
                        ("applied", row.current_stage)
                    }
                }
            }
        };
        sqlx::query("UPDATE goal_assignment_target_revisions SET status=$3,current_stage=$4 WHERE company_id=$1 AND id=$2")
            .bind(company).bind(id).bind(status).bind(next_stage).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(match status {
            "applied" => TargetDecision::Applied,
            "rejected" => TargetDecision::Rejected,
            _ => TargetDecision::Pending,
        })
    }
}
