use chrono::NaiveDate;
use sqlx::{Acquire, PgPool, Postgres, Transaction, types::Json};
use uuid::Uuid;

use crate::application::{
    access::CompanyContext,
    approvals::{
        ApprovalDecisionRepository, ApprovalDecisionTransaction, ApprovalRequestReader, Decision,
        DecisionStage, GoalProposalRepository, GoalRequestChange, GoalRequestItem,
        ProgressApprovalPolicy, ProgressApprovalRepository, ProgressApprovalTransaction,
        StageVotes, SubmissionOutcome,
    },
    goals::{GoalDefinition, GoalEdit, GoalWriteError as Error, RecordProgress},
    settings::Workflow,
};

use super::{
    access::{ActorScope, actor_scope, load_membership},
    goals::{apply_goal_edit, approval_progress, goal_scope, insert_goal, owner_branch},
    postgres_transactions::lock_company,
    settings::{EffectiveApprovalPolicy, effective_approval_policy},
};

pub struct PostgresApprovals {
    pool: PgPool,
}

impl PostgresApprovals {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[derive(sqlx::FromRow)]
struct CreationRequest {
    submitter_id: Uuid,
    user_id: Uuid,
    definition: Json<serde_json::Value>,
    workflow: String,
    submitted_on: Option<NaiveDate>,
    current_stage: i32,
    status: String,
    parallel: bool,
}

async fn resolve_stages(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    policy: Uuid,
    owner: Uuid,
    branch: Option<Uuid>,
    submitter: Option<Uuid>,
    today: NaiveDate,
) -> Result<Vec<(bool, Vec<Uuid>)>, Error> {
    let rows = sqlx::query_as::<_, (bool, Vec<Uuid>)>(
        "SELECT s.all_required, coalesce(array_agg(DISTINCT e.id)
                    FILTER (WHERE e.id IS NOT NULL), '{}')
         FROM approval_policy_stages s
         LEFT JOIN approval_policy_selectors r USING(company_id,policy_id,stage)
         LEFT JOIN work_assignments owner_work ON owner_work.company_id=s.company_id
             AND owner_work.employee_id=$3 AND owner_work.starts_on<=$6
             AND (owner_work.ends_on IS NULL OR owner_work.ends_on>$6)
         LEFT JOIN employees e ON e.company_id=s.company_id AND e.active
             AND e.id IS DISTINCT FROM $5
             AND CASE r.kind
                WHEN 'manager' THEN e.id=owner_work.manager_id
                WHEN 'goal_owner' THEN e.id=CASE WHEN $3=$5 THEN owner_work.manager_id ELSE $3 END
                WHEN 'employee' THEN e.id=r.employee_id
                ELSE EXISTS (
                    SELECT 1 FROM work_assignments w JOIN positions p
                       ON p.company_id=w.company_id AND p.id=w.position_id AND p.active
                    WHERE w.company_id=e.company_id AND w.employee_id=e.id
                      AND ($4::uuid IS NULL OR w.branch_id=$4)
                      AND w.starts_on<=$6 AND (w.ends_on IS NULL OR w.ends_on>$6)
                      AND (p.id=r.position_id OR p.job_id=r.job_id)
                )
             END
             AND EXISTS (SELECT 1 FROM company_memberships m JOIN users u ON u.id=m.user_id AND u.active
                         WHERE m.company_id=e.company_id AND m.employee_id=e.id AND m.active)
         WHERE s.company_id=$1 AND s.policy_id=$2
         GROUP BY s.stage,s.all_required ORDER BY s.stage",
    ).bind(company).bind(policy).bind(owner).bind(branch).bind(submitter).bind(today)
        .fetch_all(&mut **tx).await?;
    if rows.is_empty() || rows.iter().any(|(_, employees)| employees.is_empty()) {
        return Err(Error::InvalidApprovalPolicy);
    }
    Ok(rows)
}

async fn enqueue_notifications(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    request: Uuid,
    stage: Option<i32>,
) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO goal_approval_notification_outbox(company_id,request_id,batch,employee_id)
         SELECT DISTINCT company_id,request_id,coalesce($3,-1),employee_id
         FROM goal_creation_request_approvers
         WHERE company_id=$1 AND request_id=$2 AND ($3::int IS NULL OR stage=$3)
         ON CONFLICT DO NOTHING",
    )
    .bind(company)
    .bind(request)
    .bind(stage)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

struct RequestProposal {
    workflow: Workflow,
    owner: Uuid,
    branch: Option<Uuid>,
    policy: Uuid,
    parallel: bool,
    payload: serde_json::Value,
}

async fn save_request(
    tx: &mut Transaction<'_, Postgres>,
    actor: &CompanyContext,
    scope: &ActorScope,
    proposal: RequestProposal,
) -> Result<Uuid, Error> {
    let company = actor.company_id;
    // Snapshot eligible approvers now so later policy or assignment changes cannot reroute the request.
    let stages = resolve_stages(
        tx,
        company,
        proposal.policy,
        proposal.owner,
        proposal.branch,
        scope.employee_id,
        scope.today,
    )
    .await?;
    let request = Uuid::new_v4();
    sqlx::query(
            "INSERT INTO goal_creation_requests(id,company_id,submitter_id,branch_id,definition,parallel,workflow,submitted_on)
                     VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
        )
        .bind(request)
        .bind(company)
        .bind(actor.membership_id)
        .bind(proposal.branch)
        .bind(Json(proposal.payload)).bind(proposal.parallel)
        .bind(proposal.workflow.key()).bind((proposal.workflow == Workflow::GoalProgress).then_some(scope.today))
        .execute(&mut **tx)
        .await?;
    for (stage, (all_required, approvers)) in stages.into_iter().enumerate() {
        let stage = stage as i32;
        sqlx::query(
            "INSERT INTO goal_creation_request_stages(company_id,request_id,stage,all_required)
                         VALUES($1,$2,$3,$4)",
        )
        .bind(company)
        .bind(request)
        .bind(stage)
        .bind(all_required)
        .execute(&mut **tx)
        .await?;
        sqlx::query(
            "INSERT INTO goal_creation_request_approvers(company_id,request_id,stage,employee_id)
                         SELECT $1,$2,$3,unnest($4::uuid[])",
        )
        .bind(company)
        .bind(request)
        .bind(stage)
        .bind(approvers)
        .execute(&mut **tx)
        .await?;
    }
    enqueue_notifications(tx, company, request, (!proposal.parallel).then_some(0)).await?;
    Ok(request)
}

#[derive(serde::Serialize, serde::Deserialize)]
struct ProgressBatch {
    goal_id: Uuid,
    updates: Vec<RecordProgress>,
}

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum StoredProgress {
    Batch(ProgressBatch),
    Single(RecordProgress),
}

fn progress_updates(payload: serde_json::Value) -> Result<Vec<RecordProgress>, Error> {
    match serde_json::from_value(payload).map_err(|error| Error::Storage(error.into()))? {
        StoredProgress::Batch(batch) => Ok(batch.updates),
        StoredProgress::Single(update) => Ok(vec![update]),
    }
}

#[derive(sqlx::FromRow)]
struct RequestRow {
    id: Uuid,
    title: String,
    owner_name: Option<String>,
    cycle_name: Option<String>,
    parent_title: Option<String>,
    parent_result_title: Option<String>,
    result_titles: Json<std::collections::HashMap<Uuid, String>>,
    result_title: Option<String>,
    status: String,
    stage: Option<i32>,
    workflow: String,
    definition: Json<serde_json::Value>,
}
impl ApprovalRequestReader for PostgresApprovals {
    async fn requests(
        &self,
        actor: &CompanyContext,
        for_approval: bool,
        offset: u32,
    ) -> Result<Vec<GoalRequestItem>, Error> {
        let scope = actor_scope(&self.pool, actor).await?;
        let rows = sqlx::query_as::<_, RequestRow>(
            "SELECT r.id, coalesce(g.title,r.definition->>'title','Goal') AS title,
                    CASE WHEN NOT k.is_goal_measurement THEN k.title END AS result_title,
                    r.status, actionable.stage,r.workflow,r.definition,e.name AS owner_name,coalesce(titles.labels,'{}') AS result_titles,
                    parent.title AS parent_title,parent_result.title AS parent_result_title,cycle.name AS cycle_name
             FROM goal_creation_requests r
             LEFT JOIN LATERAL (
                SELECT s.stage FROM goal_creation_request_stages s
                JOIN goal_creation_request_approvers a USING(company_id,request_id,stage)
                WHERE $4 AND r.status='pending' AND r.submitter_id<>$2
                  AND s.company_id=r.company_id AND s.request_id=r.id AND NOT s.passed
                  AND (r.parallel OR s.stage=r.current_stage)
                  AND a.employee_id=$3 AND a.approved IS NULL
             ) actionable ON true
             LEFT JOIN goals g ON g.company_id=r.company_id AND r.workflow IN ('goal_progress','goal_edit')
                AND g.id=(r.definition->>'goal_id')::uuid
             LEFT JOIN goal_key_results k ON k.company_id=g.company_id AND k.goal_id=g.id
                AND k.id=(r.definition->>'key_result_id')::uuid
             LEFT JOIN LATERAL (
                SELECT jsonb_object_agg(kr.id,kr.title) AS labels FROM goal_key_results kr
                WHERE kr.company_id=g.company_id AND kr.goal_id=g.id AND NOT kr.is_goal_measurement
             ) titles ON true
             LEFT JOIN employees e ON e.company_id=r.company_id
                AND e.id=coalesce((r.definition->>'owner_id')::uuid,g.owner_id)
             LEFT JOIN goal_cycles cycle ON cycle.company_id=r.company_id AND cycle.id=(r.definition->>'cycle_id')::uuid
             LEFT JOIN goals parent ON parent.company_id=r.company_id
                AND parent.id=(r.definition#>>'{alignment,parent_goal_id}')::uuid
             LEFT JOIN goal_key_results parent_result ON parent_result.company_id=parent.company_id
                AND parent_result.goal_id=parent.id AND parent_result.id=(r.definition#>>'{alignment,parent_result_id}')::uuid
             WHERE r.company_id=$1 AND (CASE WHEN $4 THEN actionable.stage IS NOT NULL ELSE r.submitter_id=$2 END)
             ORDER BY r.created_at DESC,r.id,actionable.stage LIMIT 51 OFFSET $5",
        ).bind(actor.company_id).bind(actor.membership_id).bind(scope.employee_id).bind(for_approval)
            .bind(i64::from(offset)).fetch_all(&self.pool).await?;
        rows.into_iter()
            .map(|row| {
                let change = match Workflow::from_key(&row.workflow) {
                    Some(Workflow::GoalCreation) => GoalRequestChange::Creation(
                        serde_json::from_value(row.definition.0)
                            .map_err(|error| Error::Storage(error.into()))?,
                    ),
                    Some(Workflow::GoalEdit) => GoalRequestChange::Edit(
                        serde_json::from_value(row.definition.0)
                            .map_err(|error| Error::Storage(error.into()))?,
                    ),
                    Some(Workflow::GoalProgress) => GoalRequestChange::Progress(
                        progress_updates(row.definition.0)?
                            .into_iter()
                            .map(|update| {
                                (
                                    row.result_titles.0.get(&update.key_result_id).cloned(),
                                    update,
                                )
                            })
                            .collect(),
                    ),
                    _ => return Err(Error::Storage("unknown goal approval workflow".into())),
                };
                Ok(GoalRequestItem {
                    id: row.id,
                    title: row.title,
                    owner_name: row.owner_name,
                    cycle_name: row.cycle_name,
                    parent_title: row.parent_title,
                    parent_result_title: row.parent_result_title,
                    result_title: row.result_title,
                    status: row.status,
                    stage: row.stage,
                    change,
                })
            })
            .collect()
    }
}

impl GoalProposalRepository for PostgresApprovals {
    async fn submit_creation(
        &self,
        actor: &CompanyContext,
        definition: GoalDefinition,
    ) -> Result<SubmissionOutcome, Error> {
        let scope = actor_scope(&self.pool, actor).await?;
        let company = actor.company_id;
        let mut tx = self.pool.begin().await?;
        lock_company(&mut tx, company).await?;
        let branch = owner_branch(&mut tx, company, definition.owner_id, scope.today).await?;
        let policy =
            effective_approval_policy(&mut *tx, company, Workflow::GoalCreation, branch).await?;

        let Some(EffectiveApprovalPolicy {
            id: policy,
            parallel,
        }) = policy
        else {
            let goal = insert_goal(&mut tx, actor, &scope, definition).await?;
            tx.commit().await?;
            return Ok(SubmissionOutcome::Applied(goal));
        };

        // Validate against the same rules as an immediate write without creating a visible goal.
        let mut proposal = tx.begin().await?;
        insert_goal(&mut proposal, actor, &scope, definition.clone()).await?;
        proposal.rollback().await?;

        let request = save_request(
            &mut tx,
            actor,
            &scope,
            RequestProposal {
                workflow: Workflow::GoalCreation,
                owner: definition.owner_id,
                branch,
                policy,
                parallel,
                payload: serde_json::to_value(definition)
                    .map_err(|error| Error::Storage(error.into()))?,
            },
        )
        .await?;
        tx.commit().await?;
        Ok(SubmissionOutcome::Pending(request))
    }

    async fn submit_edit(
        &self,
        actor: &CompanyContext,
        edit: GoalEdit,
    ) -> Result<SubmissionOutcome, Error> {
        let mut tx = self.pool.begin().await?;
        let company = actor.company_id;
        lock_company(&mut tx, company).await?;
        let scope = actor_scope(&mut *tx, actor).await?;
        let id = edit.goal_id;
        let goal = goal_scope(&mut *tx, company, id, scope.today).await?;
        let policy =
            effective_approval_policy(&mut *tx, company, Workflow::GoalEdit, goal.owner_branch)
                .await?;
        let Some(EffectiveApprovalPolicy {
            id: policy,
            parallel,
        }) = policy
        else {
            apply_goal_edit(&mut tx, actor, &scope, edit).await?;
            tx.commit().await?;
            return Ok(SubmissionOutcome::Applied(id));
        };
        let payload = serde_json::to_value(&edit).map_err(|error| Error::Storage(error.into()))?;
        let mut validation = tx.begin().await?;
        apply_goal_edit(&mut validation, actor, &scope, edit).await?;
        validation.rollback().await?;
        let request = save_request(
            &mut tx,
            actor,
            &scope,
            RequestProposal {
                workflow: Workflow::GoalEdit,
                owner: goal.owner_id,
                branch: goal.owner_branch,
                policy,
                parallel,
                payload,
            },
        )
        .await?;
        tx.commit().await?;
        Ok(SubmissionOutcome::Pending(request))
    }
}

pub struct PostgresDecisionTransaction {
    tx: Transaction<'static, Postgres>,
    company: Uuid,
    member: Uuid,
    employee: Uuid,
    request: Uuid,
    saved: CreationRequest,
}

impl ApprovalDecisionRepository for PostgresApprovals {
    type Transaction<'a> = PostgresDecisionTransaction;

    async fn begin_decision<'a>(
        &'a self,
        actor: &'a CompanyContext,
        request: Uuid,
    ) -> Result<Self::Transaction<'a>, Error> {
        let scope = actor_scope(&self.pool, actor).await?;
        let employee = scope.employee_id.ok_or(Error::Forbidden)?;
        let company = actor.company_id;
        let mut tx = self.pool.begin().await?;
        lock_company(&mut tx, company).await?;
        let saved = sqlx::query_as::<_, CreationRequest>(
            "SELECT r.submitter_id,m.user_id,r.definition,r.current_stage,r.status,r.parallel,r.workflow,r.submitted_on
             FROM goal_creation_requests r JOIN company_memberships m
               ON m.company_id=r.company_id AND m.id=r.submitter_id
             WHERE r.company_id=$1 AND r.id=$2",
        )
        .bind(company)
        .bind(request)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Error::NotFound)?;
        if saved.status != "pending" {
            return Err(Error::VersionConflict);
        }
        if saved.submitter_id == actor.membership_id {
            return Err(Error::Forbidden);
        }
        Ok(PostgresDecisionTransaction {
            tx,
            company,
            member: actor.membership_id,
            employee,
            request,
            saved,
        })
    }
}

impl ApprovalDecisionTransaction for PostgresDecisionTransaction {
    fn stage(&self) -> DecisionStage {
        DecisionStage {
            parallel: self.saved.parallel,
            current: self.saved.current_stage,
        }
    }

    async fn record_vote(&mut self, stage: i32, decision: Decision) -> Result<StageVotes, Error> {
        let (company, request) = (self.company, self.request);
        let approve = matches!(decision, Decision::Approve);
        let updated = sqlx::query(
            "UPDATE goal_creation_request_approvers SET approved=$5,decided_by=$6,decided_at=now()
             WHERE company_id=$1 AND request_id=$2 AND stage=$3 AND employee_id=$4 AND approved IS NULL
               AND EXISTS(SELECT 1 FROM goal_creation_request_stages
                          WHERE company_id=$1 AND request_id=$2 AND stage=$3 AND NOT passed)",
        ).bind(company).bind(request).bind(stage).bind(self.employee).bind(approve).bind(self.member)
            .execute(&mut *self.tx).await?;
        if updated.rows_affected() == 0 {
            return Err(Error::Forbidden);
        }
        let (all_required, approved, rejected, waiting) =
            sqlx::query_as::<_, (bool, bool, bool, bool)>(
                "SELECT s.all_required, bool_or(a.approved IS TRUE), bool_or(a.approved IS FALSE),
                    bool_or(a.approved IS NULL)
             FROM goal_creation_request_stages s
             JOIN goal_creation_request_approvers a USING(company_id,request_id,stage)
             WHERE s.company_id=$1 AND s.request_id=$2 AND s.stage=$3 GROUP BY s.all_required",
            )
            .bind(company)
            .bind(request)
            .bind(stage)
            .fetch_one(&mut *self.tx)
            .await?;
        Ok(StageVotes {
            all_required,
            approved,
            rejected,
            waiting,
        })
    }

    async fn pass_stage(&mut self, stage: i32) -> Result<Option<i32>, Error> {
        sqlx::query("UPDATE goal_creation_request_stages SET passed=true WHERE company_id=$1 AND request_id=$2 AND stage=$3")
            .bind(self.company).bind(self.request).bind(stage).execute(&mut *self.tx).await?;
        Ok(sqlx::query_scalar(
            "SELECT min(stage) FROM goal_creation_request_stages WHERE company_id=$1 AND request_id=$2 AND NOT passed",
        ).bind(self.company).bind(self.request).fetch_one(&mut *self.tx).await?)
    }

    async fn advance(&mut self, next: i32) -> Result<(), Error> {
        sqlx::query(
            "UPDATE goal_creation_requests SET current_stage=$3 WHERE company_id=$1 AND id=$2",
        )
        .bind(self.company)
        .bind(self.request)
        .bind(next)
        .execute(&mut *self.tx)
        .await?;
        enqueue_notifications(&mut self.tx, self.company, self.request, Some(next)).await?;
        Ok(())
    }

    async fn reject(&mut self) -> Result<(), Error> {
        sqlx::query(
            "UPDATE goal_creation_requests SET status='rejected' WHERE company_id=$1 AND id=$2",
        )
        .bind(self.company)
        .bind(self.request)
        .execute(&mut *self.tx)
        .await?;
        Ok(())
    }

    async fn finalize(&mut self) -> Result<Uuid, Error> {
        let (company, request) = (self.company, self.request);
        let saved = &mut self.saved;
        let payload = std::mem::take(&mut saved.definition.0);
        let submitter = load_membership(&mut *self.tx, saved.user_id, company)
            .await
            .map_err(Error::Storage)?
            .filter(|m| m.membership_id == saved.submitter_id)
            .ok_or(Error::Forbidden)?;
        let submitter_scope = actor_scope(&mut *self.tx, &submitter).await?;
        let goal = match Workflow::from_key(&saved.workflow) {
            Some(Workflow::GoalCreation) => {
                let definition = serde_json::from_value(payload)
                    .map_err(|error| Error::Storage(error.into()))?;
                insert_goal(&mut self.tx, &submitter, &submitter_scope, definition).await?
            }
            Some(Workflow::GoalEdit) => {
                let edit: GoalEdit = serde_json::from_value(payload)
                    .map_err(|error| Error::Storage(error.into()))?;
                let goal = edit.goal_id;
                apply_goal_edit(&mut self.tx, &submitter, &submitter_scope, edit).await?;
                goal
            }
            Some(Workflow::GoalProgress) => {
                let updates = progress_updates(payload)?;
                let goal = updates.first().ok_or(Error::Invalid)?.goal_id;
                let date = saved
                    .submitted_on
                    .ok_or_else(|| Error::Storage("missing progress submission date".into()))?;
                approval_progress::apply(&mut self.tx, &submitter, &submitter_scope, date, updates)
                    .await?;
                goal
            }
            _ => {
                return Err(Error::Storage("unknown goal approval workflow".into()));
            }
        };
        sqlx::query("UPDATE goal_creation_requests SET status='approved',goal_id=$3 WHERE company_id=$1 AND id=$2")
    .bind(company).bind(request).bind(goal).execute(&mut *self.tx).await?;
        Ok(goal)
    }

    async fn commit(self) -> Result<(), Error> {
        self.tx.commit().await?;
        Ok(())
    }
}

pub struct PostgresProgressTransaction<'a> {
    tx: Transaction<'static, Postgres>,
    actor: &'a CompanyContext,
    scope: ActorScope,
    progress: approval_progress::PreparedProgress,
}

impl ProgressApprovalRepository for PostgresApprovals {
    type Transaction<'a> = PostgresProgressTransaction<'a>;

    async fn begin_progress<'a>(
        &'a self,
        actor: &'a CompanyContext,
        updates: Vec<RecordProgress>,
    ) -> Result<Self::Transaction<'a>, Error> {
        let mut tx = self.pool.begin().await?;
        lock_company(&mut tx, actor.company_id).await?;
        let scope = actor_scope(&mut *tx, actor).await?;
        let progress = approval_progress::prepare(&mut tx, actor, &scope, updates).await?;
        Ok(PostgresProgressTransaction {
            tx,
            actor,
            scope,
            progress,
        })
    }
}

impl ProgressApprovalTransaction for PostgresProgressTransaction<'_> {
    async fn active_policy(&mut self) -> Result<Option<ProgressApprovalPolicy>, Error> {
        let policy = effective_approval_policy(
            &mut *self.tx,
            self.actor.company_id,
            Workflow::GoalProgress,
            self.progress.owner_branch,
        )
        .await?;
        Ok(policy.map(|policy| ProgressApprovalPolicy {
            id: policy.id,
            parallel: policy.parallel,
        }))
    }

    async fn apply(mut self) -> Result<Vec<i64>, Error> {
        let revisions = approval_progress::apply(
            &mut self.tx,
            self.actor,
            &self.scope,
            self.scope.today,
            self.progress.updates,
        )
        .await?;
        self.tx.commit().await?;
        Ok(revisions)
    }

    async fn request_approval(mut self, policy: ProgressApprovalPolicy) -> Result<Uuid, Error> {
        approval_progress::validate(
            &mut self.tx,
            self.actor,
            &self.scope,
            &self.progress.updates,
        )
        .await?;
        let request = save_request(
            &mut self.tx,
            self.actor,
            &self.scope,
            RequestProposal {
                workflow: Workflow::GoalProgress,
                owner: self.progress.owner,
                branch: self.progress.owner_branch,
                policy: policy.id,
                parallel: policy.parallel,
                payload: serde_json::to_value(ProgressBatch {
                    goal_id: self.progress.goal_id,
                    updates: self.progress.updates,
                })
                .map_err(|error| Error::Storage(error.into()))?,
            },
        )
        .await?;
        self.tx.commit().await?;
        Ok(request)
    }
}

pub(super) struct KpiStage {
    pub stage: i32,
    pub all_required: bool,
    pub approvers: Vec<Uuid>,
}

pub(super) async fn resolve_kpi_stages(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    policy: Uuid,
    branch: Uuid,
    assignees: &[Uuid],
    submitter: Option<Uuid>,
    today: NaiveDate,
) -> Result<Vec<KpiStage>, crate::application::kpis::KpiError> {
    use crate::application::kpis::KpiError;

    let rows = sqlx::query_as::<_, (i32, bool, Option<i32>, Vec<Option<Uuid>>)>(
        "WITH eligible AS (
            SELECT e.id FROM employees e JOIN company_memberships m
              ON m.company_id=e.company_id AND m.employee_id=e.id AND m.active
            JOIN users u ON u.id=m.user_id AND u.active
            WHERE e.company_id=$1 AND e.active AND e.id IS DISTINCT FROM $6
        ), current_work AS (
            SELECT employee_id,branch_id,position_id,manager_id FROM work_assignments
            WHERE company_id=$1 AND starts_on<=$5 AND (ends_on IS NULL OR ends_on>$5)
        )
        SELECT s.stage,s.all_required,r.ordinal,
            CASE r.kind
                WHEN 'manager' THEN ARRAY(
                    SELECT eligible.id FROM unnest($4::uuid[]) a(employee_id)
                    LEFT JOIN current_work w ON w.employee_id=a.employee_id
                    LEFT JOIN current_work manager ON manager.employee_id=w.manager_id AND manager.branch_id=$3
                    LEFT JOIN eligible ON eligible.id=manager.employee_id
                    ORDER BY a.employee_id)
                WHEN 'employee' THEN ARRAY(SELECT id FROM eligible WHERE id=r.employee_id)
                WHEN 'job' THEN ARRAY(
                    SELECT e.id FROM eligible e JOIN current_work w ON w.employee_id=e.id
                    JOIN positions p ON p.company_id=$1 AND p.id=w.position_id AND p.active
                    WHERE w.branch_id=$3 AND p.job_id=r.job_id)
                WHEN 'position' THEN ARRAY(
                    SELECT e.id FROM eligible e JOIN current_work w ON w.employee_id=e.id
                    JOIN positions p ON p.company_id=$1 AND p.id=w.position_id AND p.active
                    WHERE w.branch_id=$3 AND p.id=r.position_id)
                ELSE ARRAY[]::uuid[]
            END
        FROM approval_policy_stages s
        LEFT JOIN approval_policy_selectors r USING(company_id,policy_id,stage)
        WHERE s.company_id=$1 AND s.policy_id=$2 ORDER BY s.stage,r.ordinal",
    )
    .bind(company).bind(policy).bind(branch).bind(assignees).bind(today).bind(submitter)
    .fetch_all(&mut **tx).await?;
    // A missing manager is represented as a null array element so every assignee is checked.
    let mut stages = std::collections::BTreeMap::new();
    for (stage, all_required, selector, approvers) in rows {
        if approvers.is_empty() || approvers.iter().any(Option::is_none) {
            return Err(KpiError::InvalidApprovalRoute {
                branch,
                stage: Some(stage),
                selector,
            });
        }
        let entry = stages.entry(stage).or_insert_with(|| KpiStage {
            stage,
            all_required,
            approvers: Vec::new(),
        });
        entry.approvers.extend(approvers.into_iter().flatten());
    }
    if stages.is_empty() {
        return Err(KpiError::InvalidApprovalRoute {
            branch,
            stage: None,
            selector: None,
        });
    }
    Ok(stages
        .into_values()
        .map(|mut stage| {
            stage.approvers.sort_unstable();
            stage.approvers.dedup();
            stage
        })
        .collect())
}
