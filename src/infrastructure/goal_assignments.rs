use std::collections::HashSet;

use chrono::NaiveDate;
use rust_decimal::Decimal;
use sqlx::{PgPool, Postgres, Transaction, types::Json};
use uuid::Uuid;

use crate::{
    application::{
        access::CompanyContext,
        goal_assignments::{BulkGoalDraftRepository, BulkGoalError, BulkGoalRecord, DraftVersion},
    },
    domain::{
        goal_assignments::{BulkGoalDraft, Recipient},
        goals::{Alignment, GoalPeriod, GoalType, Measurement},
    },
};

use super::{access::load_membership, postgres_transactions::lock_company};

pub struct PostgresGoalAssignments {
    pool: PgPool,
}

impl PostgresGoalAssignments {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl From<sqlx::Error> for BulkGoalError {
    fn from(error: sqlx::Error) -> Self {
        Self::Storage(error.into())
    }
}

pub(super) async fn current_admin(
    tx: &mut Transaction<'_, Postgres>,
    actor: &CompanyContext,
) -> Result<(), BulkGoalError> {
    let current = load_membership(&mut **tx, actor.user_id, actor.company_id)
        .await
        .map_err(BulkGoalError::Storage)?;
    if current.is_some_and(|row| {
        row.membership_id == actor.membership_id && row.policy.can_manage_company()
    }) {
        Ok(())
    } else {
        Err(BulkGoalError::Forbidden)
    }
}

async fn validate_people(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    draft: &BulkGoalDraft,
) -> Result<(), BulkGoalError> {
    let employees: HashSet<_> = draft
        .recipients
        .iter()
        .flat_map(|recipient| {
            std::iter::once(recipient.employee_id).chain(recipient.updaters().iter().copied())
        })
        .collect();
    let ids: Vec<_> = employees.into_iter().collect();
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM employees WHERE company_id=$1 AND active AND id=ANY($2)",
    )
    .bind(company)
    .bind(&ids)
    .fetch_one(&mut **tx)
    .await?;
    if count as usize != ids.len() {
        return Err(BulkGoalError::InvalidEmployee);
    }

    let reviewers: HashSet<_> = draft
        .reviewer_id
        .into_iter()
        .chain(
            draft
                .recipients
                .iter()
                .filter_map(|row| row.reviewer_override_id),
        )
        .collect();
    let ids: Vec<_> = reviewers.into_iter().collect();
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM employees e
         JOIN company_memberships m ON m.company_id=e.company_id AND m.employee_id=e.id AND m.active
         JOIN users u ON u.id=m.user_id AND u.active
         WHERE e.company_id=$1 AND e.active AND e.id=ANY($2)",
    )
    .bind(company)
    .bind(&ids)
    .fetch_one(&mut **tx)
    .await?;
    if count as usize != ids.len() {
        return Err(BulkGoalError::InvalidReviewer);
    }
    Ok(())
}

#[derive(sqlx::FromRow)]
struct BatchRow {
    parent_goal_id: Option<Uuid>,
    parent_result_id: Option<Uuid>,
    cycle_id: Option<Uuid>,
    revision: i64,
    submitted: bool,
    title: String,
    description: String,
    starts_on: NaiveDate,
    ends_on: NaiveDate,
    measurement: Json<Measurement>,
    reviewer_id: Option<Uuid>,
}

impl BulkGoalDraftRepository for PostgresGoalAssignments {
    async fn save(
        &self,
        actor: &CompanyContext,
        existing: Option<DraftVersion>,
        draft: BulkGoalDraft,
    ) -> Result<DraftVersion, BulkGoalError> {
        let company = actor.company_id;
        let mut tx = self.pool.begin().await?;
        lock_company(&mut tx, company).await?;
        current_admin(&mut tx, actor).await?;
        let id = if let Some(existing) = existing {
            let (revision, submitted): (i64, bool) = sqlx::query_as(
                "SELECT revision,submitted_at IS NOT NULL FROM goal_assignment_batches
                 WHERE company_id=$1 AND id=$2 FOR UPDATE",
            )
            .bind(company)
            .bind(existing.id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(BulkGoalError::NotFound)?;
            if submitted || revision != existing.revision {
                return Err(BulkGoalError::Conflict);
            }
            existing.id
        } else {
            Uuid::new_v4()
        };
        validate_people(&mut tx, company, &draft).await?;
        validate_batch_schedule(&mut tx, company, &draft).await?;
        let revision = sqlx::query_scalar(
            "INSERT INTO goal_assignment_batches(company_id,id,title,description,starts_on,ends_on,measurement,reviewer_id,cycle_id,parent_goal_id,parent_result_id)
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)
             ON CONFLICT (company_id,id) DO UPDATE SET title=EXCLUDED.title,description=EXCLUDED.description,
                 starts_on=EXCLUDED.starts_on,ends_on=EXCLUDED.ends_on,measurement=EXCLUDED.measurement,
                 reviewer_id=EXCLUDED.reviewer_id,cycle_id=EXCLUDED.cycle_id,parent_goal_id=EXCLUDED.parent_goal_id,
                 parent_result_id=EXCLUDED.parent_result_id,revision=goal_assignment_batches.revision+1
             RETURNING revision",
        ).bind(company).bind(id).bind(draft.title).bind(draft.description)
        .bind(draft.period.start).bind(draft.period.end).bind(Json(draft.measurement)).bind(draft.reviewer_id).bind(draft.cycle_id)
        .bind(draft.alignment.as_ref().map(|link| link.parent_goal_id))
        .bind(draft.alignment.as_ref().and_then(|link| link.parent_result_id))
        .fetch_one(&mut *tx).await?;
        sqlx::query("DELETE FROM goal_assignment_recipients WHERE company_id=$1 AND batch_id=$2")
            .bind(company)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        let employees: Vec<_> = draft.recipients.iter().map(|row| row.employee_id).collect();
        let targets: Vec<_> = draft
            .recipients
            .iter()
            .map(|row| row.target_override)
            .collect();
        let reviewers: Vec<_> = draft
            .recipients
            .iter()
            .map(|row| row.reviewer_override_id)
            .collect();
        sqlx::query(
            "INSERT INTO goal_assignment_recipients(company_id,batch_id,employee_id,target_override,reviewer_override_id)
             SELECT $1,$2,employee,target,reviewer FROM unnest($3::uuid[],$4::numeric[],$5::uuid[]) AS roster(employee,target,reviewer)",
        ).bind(company).bind(id).bind(employees).bind(targets).bind(reviewers).execute(&mut *tx).await?;
        let (employees, updaters): (Vec<_>, Vec<_>) = draft
            .recipients
            .iter()
            .flat_map(|row| {
                row.updaters()
                    .iter()
                    .map(|updater| (row.employee_id, *updater))
            })
            .unzip();
        sqlx::query(
            "INSERT INTO goal_assignment_recipient_updaters(company_id,batch_id,employee_id,updater_id)
             SELECT $1,$2,employee,updater FROM unnest($3::uuid[],$4::uuid[]) AS roster(employee,updater)",
        ).bind(company).bind(id).bind(employees).bind(updaters).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(DraftVersion { id, revision })
    }

    async fn find(
        &self,
        actor: &CompanyContext,
        id: Uuid,
    ) -> Result<BulkGoalRecord, BulkGoalError> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await?;
        current_admin(&mut tx, actor).await?;
        let record = read_batch(&mut tx, actor.company_id, id).await?;
        tx.commit().await?;
        Ok(record)
    }
}

async fn read_batch(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    id: Uuid,
) -> Result<BulkGoalRecord, BulkGoalError> {
    let row = sqlx::query_as::<_, BatchRow>(
        "SELECT revision,submitted_at IS NOT NULL AS submitted,title,description,starts_on,
                    ends_on,measurement,reviewer_id,cycle_id,parent_goal_id,parent_result_id
             FROM goal_assignment_batches WHERE company_id=$1 AND id=$2",
    )
    .bind(company)
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(BulkGoalError::NotFound)?;
    let recipients = sqlx::query_as::<_, (Uuid, Option<Decimal>, Option<Uuid>, Vec<Uuid>)>(
            "SELECT r.employee_id,r.target_override,r.reviewer_override_id,
                    ARRAY(SELECT u.updater_id FROM goal_assignment_recipient_updaters u
                     WHERE (u.company_id,u.batch_id,u.employee_id)=(r.company_id,r.batch_id,r.employee_id)
                     ORDER BY u.updater_id)
             FROM goal_assignment_recipients r WHERE r.company_id=$1 AND r.batch_id=$2 ORDER BY r.employee_id",
        ).bind(company).bind(id).fetch_all(&mut **tx).await?;
    Ok(BulkGoalRecord {
        version: DraftVersion {
            id,
            revision: row.revision,
        },
        submitted: row.submitted,
        draft: BulkGoalDraft {
            cycle_id: row.cycle_id,
            alignment: row.parent_goal_id.map(|parent_goal_id| Alignment {
                parent_goal_id,
                parent_result_id: row.parent_result_id,
            }),
            title: row.title,
            description: row.description,
            period: GoalPeriod {
                start: row.starts_on,
                end: row.ends_on,
            },
            measurement: row.measurement.0,
            reviewer_id: row.reviewer_id,
            recipients: recipients
                .into_iter()
                .map(
                    |(employee_id, target_override, reviewer_override_id, updater_ids)| Recipient {
                        employee_id,
                        target_override,
                        reviewer_override_id,
                        updater_ids: Some(updater_ids),
                    },
                )
                .collect(),
        },
    })
}

impl crate::application::goal_assignments::BulkGoalSubmissionRepository
    for PostgresGoalAssignments
{
    async fn submit(
        &self,
        actor: &CompanyContext,
        version: DraftVersion,
    ) -> Result<Vec<crate::application::goal_assignments::BranchSubmission>, BulkGoalError> {
        use crate::application::{
            goal_assignments::BranchSubmission, kpis::KpiError, settings::Workflow,
        };

        use super::{
            access::{ActorScopeError, actor_scope},
            approvals::resolve_kpi_stages,
            settings::effective_approval_policy,
        };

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
        let batch = read_batch(&mut tx, company, version.id).await?;
        if batch.submitted || batch.version.revision != version.revision {
            return Err(BulkGoalError::Conflict);
        }
        let draft = batch.draft;
        if draft.recipients.is_empty() {
            return Err(BulkGoalError::NoRecipients);
        }
        if scope.today > draft.period.end {
            return Err(BulkGoalError::OutsidePeriod);
        }
        validate_people(&mut tx, company, &draft).await?;
        validate_batch_schedule(&mut tx, company, &draft).await?;
        let rows=sqlx::query_as::<_,(Uuid,Option<Uuid>)>(
            "SELECT r.employee_id,w.branch_id FROM goal_assignment_recipients r
             LEFT JOIN work_assignments w ON (w.company_id,w.employee_id)=(r.company_id,r.employee_id)
                 AND w.starts_on<=$3 AND (w.ends_on IS NULL OR w.ends_on>$3)
             WHERE r.company_id=$1 AND r.batch_id=$2 ORDER BY r.employee_id",
        ).bind(company).bind(version.id).bind(scope.today).fetch_all(&mut *tx).await?;
        let mut branches = std::collections::BTreeMap::<Uuid, Vec<Uuid>>::new();
        for (employee, branch) in rows {
            branches
                .entry(branch.ok_or(BulkGoalError::MissingBranch(employee))?)
                .or_default()
                .push(employee);
        }
        let mut routes = Vec::with_capacity(branches.len());
        for (branch, employees) in branches {
            let policy =
                effective_approval_policy(&mut *tx, company, Workflow::KpiCreation, Some(branch))
                    .await?;
            let (parallel, stages) = match policy {
                Some(policy) => (
                    policy.parallel,
                    resolve_kpi_stages(
                        &mut tx,
                        company,
                        policy.id,
                        branch,
                        &employees,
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
            routes.push((branch, employees, parallel, stages));
        }
        let mut result = Vec::with_capacity(routes.len());
        let recipients: std::collections::HashMap<_, _> = draft
            .recipients
            .iter()
            .map(|row| (row.employee_id, row))
            .collect();
        for (branch, employees, parallel, stages) in routes {
            let requires_approval = !stages.is_empty();
            let status = if requires_approval {
                "pending"
            } else {
                "active"
            };
            sqlx::query("INSERT INTO goal_assignment_branches(company_id,batch_id,branch_id,submitted_by,status,parallel)
                         VALUES($1,$2,$3,$4,$5,$6)")
                .bind(company).bind(version.id).bind(branch).bind(actor.membership_id).bind(status).bind(parallel)
                .execute(&mut *tx).await?;
            sqlx::query(
                "UPDATE goal_assignment_recipients SET branch_id=$3
                         WHERE company_id=$1 AND batch_id=$2 AND employee_id=ANY($4)",
            )
            .bind(company)
            .bind(version.id)
            .bind(branch)
            .bind(&employees)
            .execute(&mut *tx)
            .await?;
            for stage in stages {
                sqlx::query("INSERT INTO goal_assignment_stages(company_id,batch_id,branch_id,stage,all_required)
                             VALUES($1,$2,$3,$4,$5)")
                    .bind(company).bind(version.id).bind(branch).bind(stage.stage).bind(stage.all_required)
                    .execute(&mut *tx).await?;
                sqlx::query("INSERT INTO goal_assignment_approvers(company_id,batch_id,branch_id,stage,employee_id)
                             SELECT $1,$2,$3,$4,unnest($5::uuid[])")
                    .bind(company).bind(version.id).bind(branch).bind(stage.stage).bind(stage.approvers)
                    .execute(&mut *tx).await?;
            }
            let mut goal_ids = Vec::new();
            if !requires_approval {
                for employee in employees {
                    goal_ids.push(
                        materialize(
                            &mut tx,
                            company,
                            actor.membership_id,
                            scope.today,
                            version.id,
                            &draft,
                            recipients[&employee],
                        )
                        .await?,
                    );
                }
            }
            result.push(BranchSubmission {
                branch_id: branch,
                requires_approval,
                goal_ids,
            });
        }
        sqlx::query("UPDATE goal_assignment_batches SET submitted_at=now(),revision=revision+1 WHERE company_id=$1 AND id=$2")
            .bind(company).bind(version.id).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(result)
    }
}

async fn materialize(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    creator: Uuid,
    today: NaiveDate,
    batch: Uuid,
    draft: &BulkGoalDraft,
    recipient: &Recipient,
) -> Result<Uuid, BulkGoalError> {
    use crate::{
        application::goals::{GoalDefinition, GoalWriteError},
        domain::goals::GoalType,
    };
    let goal = super::goals::insert_goal_record(
        tx,
        company,
        creator,
        today,
        GoalDefinition {
            cycle_id: draft.cycle_id,
            classification: None,
            measurement: Some(draft.measurement_for(recipient)),
            updater_employee_ids: recipient.updaters().to_vec(),
            repeat: None,
            owner_id: recipient.employee_id,
            goal_type: GoalType::Individual,
            title: draft.title.clone(),
            description: draft.description.clone(),
            period: draft.period,
            alignment: draft.alignment.clone(),
            results: Vec::new(),
        },
        // A submitted batch retains its selected cycle if the cycle is archived later.
        true,
    )
    .await
    .map_err(|error| match error {
        GoalWriteError::Storage(error) => BulkGoalError::Storage(error),
        GoalWriteError::OutsidePeriod => BulkGoalError::OutsidePeriod,
        GoalWriteError::Forbidden => BulkGoalError::Forbidden,
        GoalWriteError::InvalidAlignment => BulkGoalError::InvalidAlignment,
        _ => BulkGoalError::InvalidEmployee,
    })?;
    let link = sqlx::query(
        "UPDATE goal_assignment_recipients SET goal_id=$4
        WHERE company_id=$1 AND batch_id=$2 AND employee_id=$3 AND goal_id IS NULL",
    )
    .bind(company)
    .bind(batch)
    .bind(recipient.employee_id)
    .bind(goal)
    .execute(&mut **tx)
    .await?;
    if link.rows_affected() != 1 {
        return Err(BulkGoalError::Conflict);
    }
    Ok(goal)
}

impl crate::application::goal_assignments::BulkGoalDecisionRepository for PostgresGoalAssignments {
    async fn decide(
        &self,
        actor: &CompanyContext,
        request: crate::application::goal_assignments::BranchRequest,
        requested_stage: Option<i32>,
        decision: crate::application::approvals::Decision,
    ) -> Result<crate::application::goal_assignments::BranchDecision, BulkGoalError> {
        use crate::{
            application::{approvals::Decision, goal_assignments::BranchDecision},
            domain::approval_stages::{
                PassedStage, StageOutcome, StageSelectionError, after_pass, evaluate_votes,
                select_stage,
            },
        };

        let company = actor.company_id;
        let mut tx = self.pool.begin().await?;
        lock_company(&mut tx, company).await?;
        let scope =
            super::access::actor_scope(&mut *tx, actor)
                .await
                .map_err(|error| match error {
                    super::access::ActorScopeError::Inactive => BulkGoalError::Forbidden,
                    super::access::ActorScopeError::Storage(error) => error.into(),
                })?;
        let voter = scope.employee_id.ok_or(BulkGoalError::Forbidden)?;
        let (status, parallel, current_stage, submitted_by): (String, bool, i32, Uuid) =
            sqlx::query_as(
                "SELECT r.status,r.parallel,r.current_stage,r.submitted_by
             FROM goal_assignment_branches r
             WHERE r.company_id=$1 AND r.batch_id=$2 AND r.branch_id=$3
             AND EXISTS(SELECT 1 FROM goal_assignment_approvers a
               WHERE (a.company_id,a.batch_id,a.branch_id)=(r.company_id,r.batch_id,r.branch_id)
                 AND a.employee_id=$4)
             FOR UPDATE",
            )
            .bind(company)
            .bind(request.batch_id)
            .bind(request.branch_id)
            .bind(voter)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(BulkGoalError::NotFound)?;
        if status != "pending" {
            return Err(BulkGoalError::Conflict);
        }
        let stage =
            select_stage(parallel, current_stage, requested_stage).map_err(
                |error| match error {
                    StageSelectionError::Required => BulkGoalError::StageRequired,
                    StageSelectionError::NotCurrent => BulkGoalError::Forbidden,
                },
            )?;
        let vote = match decision {
            Decision::Approve => "approved",
            Decision::Reject => "rejected",
        };
        let updated = sqlx::query(
            "UPDATE goal_assignment_approvers a SET vote=$6,voted_at=clock_timestamp()
             FROM goal_assignment_stages s
             WHERE (s.company_id,s.batch_id,s.branch_id,s.stage)=(a.company_id,a.batch_id,a.branch_id,a.stage)
               AND a.company_id=$1 AND a.batch_id=$2 AND a.branch_id=$3 AND a.stage=$4
               AND a.employee_id=$5 AND a.vote IS NULL AND NOT s.passed",
        )
        .bind(company).bind(request.batch_id).bind(request.branch_id).bind(stage).bind(voter).bind(vote)
        .execute(&mut *tx).await?;
        if updated.rows_affected() != 1 {
            return Err(BulkGoalError::Conflict);
        }
        let (all_required, approved, rejected, waiting): (bool, bool, bool, bool) = sqlx::query_as(
            "SELECT s.all_required,coalesce(bool_or(a.vote='approved'),false),
                    coalesce(bool_or(a.vote='rejected'),false),bool_or(a.vote IS NULL)
             FROM goal_assignment_stages s JOIN goal_assignment_approvers a USING(company_id,batch_id,branch_id,stage)
             WHERE s.company_id=$1 AND s.batch_id=$2 AND s.branch_id=$3 AND s.stage=$4
             GROUP BY s.all_required",
        )
        .bind(company).bind(request.batch_id).bind(request.branch_id).bind(stage).fetch_one(&mut *tx).await?;
        let (outcome, next_stage) = match evaluate_votes(all_required, approved, rejected, waiting)
        {
            StageOutcome::Waiting => (BranchDecision::Pending, current_stage),
            StageOutcome::Failed => (BranchDecision::Rejected, current_stage),
            StageOutcome::Passed => {
                sqlx::query(
                    "UPDATE goal_assignment_stages SET passed=true
                     WHERE company_id=$1 AND batch_id=$2 AND branch_id=$3 AND stage=$4",
                )
                .bind(company)
                .bind(request.batch_id)
                .bind(request.branch_id)
                .bind(stage)
                .execute(&mut *tx)
                .await?;
                let next = sqlx::query_scalar(
                    "SELECT min(stage) FROM goal_assignment_stages
                     WHERE company_id=$1 AND batch_id=$2 AND branch_id=$3 AND NOT passed",
                )
                .bind(company)
                .bind(request.batch_id)
                .bind(request.branch_id)
                .fetch_one(&mut *tx)
                .await?;
                match after_pass(parallel, next) {
                    PassedStage::AdvanceTo(next) => (BranchDecision::Pending, next),
                    PassedStage::WaitForParallelStages => (BranchDecision::Pending, current_stage),
                    PassedStage::Finalize => {
                        let ids = materialize_branch(
                            &mut tx,
                            company,
                            submitted_by,
                            scope.today,
                            request,
                        )
                        .await?;
                        (BranchDecision::Active(ids), current_stage)
                    }
                }
            }
        };
        let status = match outcome {
            BranchDecision::Pending => "pending",
            BranchDecision::Rejected => "rejected",
            BranchDecision::Active(_) => "active",
        };
        sqlx::query(
            "UPDATE goal_assignment_branches SET status=$4,current_stage=$5
                     WHERE company_id=$1 AND batch_id=$2 AND branch_id=$3",
        )
        .bind(company)
        .bind(request.batch_id)
        .bind(request.branch_id)
        .bind(status)
        .bind(next_stage)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(outcome)
    }
}

async fn materialize_branch(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    creator: Uuid,
    today: NaiveDate,
    request: crate::application::goal_assignments::BranchRequest,
) -> Result<Vec<Uuid>, BulkGoalError> {
    let batch = read_batch(tx, company, request.batch_id).await?;
    let employee_ids: HashSet<Uuid> = sqlx::query_scalar(
        "SELECT employee_id FROM goal_assignment_recipients
         WHERE company_id=$1 AND batch_id=$2 AND branch_id=$3 ORDER BY employee_id",
    )
    .bind(company)
    .bind(request.batch_id)
    .bind(request.branch_id)
    .fetch_all(&mut **tx)
    .await?
    .into_iter()
    .collect();
    let mut goal_ids = Vec::with_capacity(employee_ids.len());
    for recipient in &batch.draft.recipients {
        if employee_ids.contains(&recipient.employee_id) {
            goal_ids.push(
                materialize(
                    tx,
                    company,
                    creator,
                    today,
                    request.batch_id,
                    &batch.draft,
                    recipient,
                )
                .await?,
            );
        }
    }
    Ok(goal_ids)
}

impl crate::application::goal_assignments::BulkGoalOutcomeRepository for PostgresGoalAssignments {
    async fn outcomes(
        &self,
        actor: &CompanyContext,
        batch: Uuid,
    ) -> Result<Vec<crate::application::goal_assignments::RecipientOutcome>, BulkGoalError> {
        use crate::application::goal_assignments::{BranchStatus, RecipientOutcome};

        let company = actor.company_id;
        let mut tx = self.pool.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await?;
        current_admin(&mut tx, actor).await?;
        let exists = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM goal_assignment_batches WHERE company_id=$1 AND id=$2)",
        )
        .bind(company)
        .bind(batch)
        .fetch_one(&mut *tx)
        .await?;
        if !exists {
            return Err(BulkGoalError::NotFound);
        }
        let rows = sqlx::query_as::<_, (Uuid, Uuid, String, String, Option<Uuid>, Option<i64>, Decimal, Option<Uuid>)>(
            "SELECT r.employee_id,b.id,b.name,a.status,r.goal_id,
                    CASE WHEN c.goal_id IS NULL THEN g.approved_version END,
                    coalesce(r.target_override,(batch.measurement->>'target')::numeric),t.id
             FROM goal_assignment_recipients r
             JOIN goal_assignment_branches a ON (a.company_id,a.batch_id,a.branch_id)=(r.company_id,r.batch_id,r.branch_id)
             JOIN branches b ON (b.company_id,b.id)=(a.company_id,a.branch_id)
             JOIN goal_assignment_batches batch ON (batch.company_id,batch.id)=(r.company_id,r.batch_id)
             LEFT JOIN goals g ON (g.company_id,g.id)=(r.company_id,r.goal_id)
             LEFT JOIN goal_closeouts c ON (c.company_id,c.goal_id)=(g.company_id,g.id)
             LEFT JOIN goal_assignment_target_revisions t
               ON (t.company_id,t.batch_id,t.employee_id)=(r.company_id,r.batch_id,r.employee_id) AND t.status='pending'
             WHERE r.company_id=$1 AND r.batch_id=$2 ORDER BY b.name,b.id,r.employee_id",
        ).bind(company).bind(batch).fetch_all(&mut *tx).await?;
        tx.commit().await?;
        rows.into_iter()
            .map(
                |(
                    employee_id,
                    branch_id,
                    branch_name,
                    status,
                    goal_id,
                    goal_version,
                    effective_target,
                    pending_target_revision_id,
                )| {
                    let status = match status.as_str() {
                        "pending" => BranchStatus::Pending,
                        "active" => BranchStatus::Active,
                        "rejected" => BranchStatus::Rejected,
                        _ => {
                            return Err(BulkGoalError::Storage(
                                "invalid assignment branch status".into(),
                            ));
                        }
                    };
                    Ok(RecipientOutcome {
                        employee_id,
                        branch_id,
                        branch_name,
                        status,
                        goal_id,
                        goal_version,
                        effective_target,
                        pending_target_revision_id,
                    })
                },
            )
            .collect()
    }
}

impl crate::application::goal_assignments::BulkGoalBatchListRepository for PostgresGoalAssignments {
    async fn list_batches(
        &self,
        actor: &CompanyContext,
        offset: u32,
    ) -> Result<crate::application::goal_assignments::BulkGoalBatchPage, BulkGoalError> {
        use crate::application::goal_assignments::{BulkGoalBatchPage, BulkGoalBatchSummary};
        let mut tx = self.pool.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await?;
        current_admin(&mut tx, actor).await?;
        let rows = sqlx::query_as::<_, (Uuid, i64, String, NaiveDate, NaiveDate, bool, i64)>(
            "SELECT b.id,b.revision,b.title,b.starts_on,b.ends_on,b.submitted_at IS NOT NULL,
                    (SELECT count(*) FROM goal_assignment_recipients r
                     WHERE (r.company_id,r.batch_id)=(b.company_id,b.id))
             FROM (SELECT id,company_id,revision,title,starts_on,ends_on,submitted_at
                   FROM goal_assignment_batches WHERE company_id=$1
                   ORDER BY starts_on DESC,id LIMIT 51 OFFSET $2) b
             ORDER BY b.starts_on DESC,b.id",
        )
        .bind(actor.company_id)
        .bind(i64::from(offset))
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        let has_more = rows.len() > 50;
        let items = rows
            .into_iter()
            .take(50)
            .map(
                |(id, revision, title, start, end, submitted, recipient_count)| {
                    BulkGoalBatchSummary {
                        version: DraftVersion { id, revision },
                        title,
                        period: GoalPeriod { start, end },
                        submitted,
                        recipient_count,
                    }
                },
            )
            .collect();
        Ok(BulkGoalBatchPage { items, has_more })
    }
}

#[derive(sqlx::FromRow)]
struct BulkInboxRow {
    batch_id: Uuid,
    branch_id: Uuid,
    revision_id: Option<Uuid>,
    employee_id: Option<Uuid>,
    employee_name: Option<String>,
    previous_target: Option<Decimal>,
    proposed_target: Option<Decimal>,
    title: String,
    branch_name: String,
    stages: Vec<i32>,
}

impl crate::application::goal_assignments::BulkGoalInboxRepository for PostgresGoalAssignments {
    async fn approval_inbox(
        &self,
        actor: &CompanyContext,
        offset: u32,
    ) -> Result<Vec<crate::application::goal_assignments::BulkApprovalItem>, BulkGoalError> {
        use crate::application::goal_assignments::{
            BranchRequest, BulkApprovalItem, BulkApprovalRequest,
        };
        let mut tx = self.pool.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await?;
        let scope =
            super::access::actor_scope(&mut *tx, actor)
                .await
                .map_err(|error| match error {
                    super::access::ActorScopeError::Inactive => BulkGoalError::Forbidden,
                    super::access::ActorScopeError::Storage(error) => error.into(),
                })?;
        let Some(employee) = scope.employee_id else {
            return Ok(Vec::new());
        };
        let rows = sqlx::query_as::<_, BulkInboxRow>(
            "WITH actionable AS (
                SELECT r.batch_id,r.branch_id,NULL::uuid AS revision_id,NULL::uuid AS employee_id,
                       NULL::numeric AS previous_target,NULL::numeric AS proposed_target,a.stage
                FROM goal_assignment_branches r
                JOIN goal_assignment_approvers a USING(company_id,batch_id,branch_id)
                JOIN goal_assignment_stages s USING(company_id,batch_id,branch_id,stage)
                WHERE r.company_id=$1 AND a.employee_id=$2 AND r.status='pending'
                  AND a.vote IS NULL AND NOT s.passed AND (r.parallel OR a.stage=r.current_stage)
                UNION ALL
                SELECT r.batch_id,p.branch_id,r.id,r.employee_id,r.previous_target,r.proposed_target,a.stage
                FROM goal_assignment_target_revisions r
                JOIN goal_assignment_target_approvers a ON (a.company_id,a.revision_id)=(r.company_id,r.id)
                JOIN goal_assignment_target_stages s ON (s.company_id,s.revision_id,s.stage)=(a.company_id,a.revision_id,a.stage)
                JOIN goal_assignment_recipients p ON (p.company_id,p.batch_id,p.employee_id)=(r.company_id,r.batch_id,r.employee_id)
                WHERE r.company_id=$1 AND a.employee_id=$2 AND r.status='pending'
                  AND a.vote IS NULL AND NOT s.passed AND (r.parallel OR a.stage=r.current_stage)
             )
             SELECT a.batch_id,a.branch_id,a.revision_id,a.employee_id,a.previous_target,a.proposed_target,
                    g.title,b.name AS branch_name,e.name AS employee_name,array_agg(a.stage ORDER BY a.stage) AS stages
             FROM actionable a
             JOIN goal_assignment_batches g ON (g.company_id,g.id)=($1,a.batch_id)
             JOIN branches b ON (b.company_id,b.id)=($1,a.branch_id)
             LEFT JOIN employees e ON (e.company_id,e.id)=($1,a.employee_id)
             GROUP BY a.batch_id,a.branch_id,a.revision_id,a.employee_id,a.previous_target,a.proposed_target,g.title,b.name,e.name
             ORDER BY lower(g.title),a.batch_id,a.branch_id,a.revision_id LIMIT 51 OFFSET $3",
        )
        .bind(actor.company_id).bind(employee).bind(i64::from(offset)).fetch_all(&mut *tx).await?;
        tx.commit().await?;
        rows.into_iter()
            .map(|row| {
                let request = match (
                    row.revision_id,
                    row.employee_id,
                    row.previous_target,
                    row.proposed_target,
                ) {
                    (None, None, None, None) => BulkApprovalRequest::Branch(BranchRequest {
                        batch_id: row.batch_id,
                        branch_id: row.branch_id,
                    }),
                    (Some(revision_id), Some(employee_id), Some(previous), Some(proposed)) => {
                        BulkApprovalRequest::Target {
                            revision_id,
                            employee_id,
                            employee_name: row.employee_name.ok_or_else(|| {
                                BulkGoalError::Storage("missing approval employee".into())
                            })?,
                            previous,
                            proposed,
                        }
                    }
                    _ => {
                        return Err(BulkGoalError::Storage(
                            "invalid bulk approval request".into(),
                        ));
                    }
                };
                Ok(BulkApprovalItem {
                    request,
                    batch_id: row.batch_id,
                    branch_id: row.branch_id,
                    title: row.title,
                    branch_name: row.branch_name,
                    stages: row.stages,
                })
            })
            .collect()
    }
}

impl crate::application::goal_assignments::BulkGoalBranchApprovalReader
    for PostgresGoalAssignments
{
    async fn branch_approval(
        &self,
        actor: &CompanyContext,
        request: crate::application::goal_assignments::BranchRequest,
    ) -> Result<crate::application::goal_assignments::BulkBranchApproval, BulkGoalError> {
        use crate::application::goal_assignments::{
            BulkBranchApproval, BulkBranchApprovalRecipient,
        };
        let mut tx = self.pool.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await?;
        let scope =
            super::access::actor_scope(&mut *tx, actor)
                .await
                .map_err(|error| match error {
                    super::access::ActorScopeError::Inactive => BulkGoalError::Forbidden,
                    super::access::ActorScopeError::Storage(error) => error.into(),
                })?;
        let employee = scope.employee_id.ok_or(BulkGoalError::NotFound)?;
        let (title, description, start, end, Json(measurement)) =
            sqlx::query_as::<_, (String, String, NaiveDate, NaiveDate, Json<Measurement>)>(
                "SELECT b.title,b.description,b.starts_on,b.ends_on,b.measurement
                 FROM goal_assignment_batches b
                 JOIN goal_assignment_branches r ON (r.company_id,r.batch_id)=(b.company_id,b.id)
                 WHERE b.company_id=$1 AND b.id=$2 AND r.branch_id=$3 AND r.status='pending'
                   AND EXISTS(SELECT 1 FROM goal_assignment_approvers a
                     JOIN goal_assignment_stages s USING(company_id,batch_id,branch_id,stage)
                     WHERE (a.company_id,a.batch_id,a.branch_id)=(r.company_id,r.batch_id,r.branch_id)
                       AND a.employee_id=$4 AND a.vote IS NULL AND NOT s.passed
                       AND (r.parallel OR a.stage=r.current_stage))",
            )
            .bind(actor.company_id).bind(request.batch_id).bind(request.branch_id).bind(employee)
            .fetch_optional(&mut *tx).await?.ok_or(BulkGoalError::NotFound)?;
        let Measurement::Numeric { target, .. } = &measurement else {
            return Err(BulkGoalError::Storage("invalid bulk measurement".into()));
        };
        let rows = sqlx::query_as::<_, (Uuid, String, String, Option<Decimal>)>(
            "SELECT r.employee_id,e.name,e.company_employee_id,r.target_override
             FROM goal_assignment_recipients r
             JOIN employees e ON (e.company_id,e.id)=(r.company_id,r.employee_id)
             WHERE r.company_id=$1 AND r.batch_id=$2 AND r.branch_id=$3
             ORDER BY lower(e.name),e.id",
        )
        .bind(actor.company_id)
        .bind(request.batch_id)
        .bind(request.branch_id)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(BulkBranchApproval {
            title,
            description,
            period: GoalPeriod { start, end },
            recipients: rows
                .into_iter()
                .map(
                    |(employee_id, employee_name, company_employee_id, override_target)| {
                        BulkBranchApprovalRecipient {
                            employee_id,
                            employee_name,
                            company_employee_id,
                            target: override_target.unwrap_or(*target),
                        }
                    },
                )
                .collect(),
            measurement,
        })
    }
}

async fn validate_batch_schedule(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    draft: &BulkGoalDraft,
) -> Result<(), BulkGoalError> {
    super::goals::validate_cycle(tx, company, draft.cycle_id, draft.period, false)
        .await
        .map_err(|error| match error {
            crate::application::goals::GoalWriteError::Storage(error) => {
                BulkGoalError::Storage(error)
            }
            _ => BulkGoalError::InvalidCycle,
        })?;
    super::goals::validate_alignment(
        tx,
        company,
        GoalType::Individual,
        draft.period,
        draft.alignment.as_ref(),
    )
    .await
    .map_err(|error| match error {
        crate::application::goals::GoalWriteError::Storage(error) => BulkGoalError::Storage(error),
        _ => BulkGoalError::InvalidAlignment,
    })
}

impl crate::application::goal_assignments::BulkGoalCycleRepository for PostgresGoalAssignments {
    async fn assign_cycle(
        &self,
        actor: &CompanyContext,
        batch: Uuid,
        employee: Uuid,
        cycle: Uuid,
    ) -> Result<(), BulkGoalError> {
        use crate::application::goals::GoalWriteError;
        let company = actor.company_id;
        let mut tx = self.pool.begin().await?;
        lock_company(&mut tx, company).await?;
        current_admin(&mut tx, actor).await?;
        let (goal, pending): (Uuid, bool) = sqlx::query_as(
            "SELECT r.goal_id, EXISTS(SELECT 1 FROM goal_assignment_target_revisions t
               WHERE (t.company_id,t.batch_id,t.employee_id)=(r.company_id,r.batch_id,r.employee_id)
                 AND t.status='pending')
             FROM goal_assignment_recipients r
             WHERE r.company_id=$1 AND r.batch_id=$2 AND r.employee_id=$3 AND r.goal_id IS NOT NULL",
        )
        .bind(company).bind(batch).bind(employee).fetch_optional(&mut *tx).await?
        .ok_or(BulkGoalError::NotFound)?;
        if pending {
            return Err(BulkGoalError::Conflict);
        }
        super::goals::imported_progress::assign_cycle(
            &mut tx,
            company,
            goal,
            actor.membership_id,
            cycle,
        )
        .await
        .map_err(|error| match error {
            GoalWriteError::Storage(error) => BulkGoalError::Storage(error),
            GoalWriteError::NotFound => BulkGoalError::NotFound,
            GoalWriteError::CloseoutConflict => BulkGoalError::Conflict,
            _ => BulkGoalError::InvalidCycle,
        })?;
        tx.commit().await?;
        Ok(())
    }
}
