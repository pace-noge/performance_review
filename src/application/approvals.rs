use std::{collections::HashSet, future::Future};

use uuid::Uuid;

use crate::domain::approval_stages::{
    PassedStage, StageOutcome, StageSelectionError, after_pass, evaluate_votes, select_stage,
};

use super::{
    access::CompanyContext,
    goals::{
        GoalDefinition, GoalEdit, GoalWriteError, RecordProgress, validate_definition,
        validate_edit, validate_progress,
    },
};

#[derive(Debug, PartialEq, Eq)]
pub enum SubmissionOutcome {
    Applied(Uuid),
    Pending(Uuid),
}

#[derive(Debug, PartialEq, Eq)]
pub enum ProgressSubmission {
    Applied(i64),
    Pending(Uuid),
}

#[derive(Clone, Copy)]
pub enum Decision {
    Approve,
    Reject,
}

#[derive(Debug, PartialEq, Eq)]
pub enum DecisionOutcome {
    Pending,
    Approved(Uuid),
    Rejected,
}

pub enum GoalRequestChange {
    Creation(Box<GoalDefinition>),
    Edit(Box<GoalEdit>),
    Progress(Vec<(Option<String>, RecordProgress)>),
}

pub struct GoalRequestItem {
    pub id: Uuid,
    pub title: String,
    pub owner_name: Option<String>,
    pub cycle_name: Option<String>,
    pub parent_title: Option<String>,
    pub parent_result_title: Option<String>,
    pub result_title: Option<String>,
    pub status: String,
    pub stage: Option<i32>,
    pub change: GoalRequestChange,
}

pub trait ApprovalRequestReader {
    fn requests(
        &self,
        actor: &CompanyContext,
        for_approval: bool,
        offset: u32,
    ) -> impl Future<Output = Result<Vec<GoalRequestItem>, GoalWriteError>> + Send;
}

pub trait GoalProposalRepository {
    fn submit_creation(
        &self,
        actor: &CompanyContext,
        definition: GoalDefinition,
    ) -> impl Future<Output = Result<SubmissionOutcome, GoalWriteError>> + Send;

    fn submit_edit(
        &self,
        actor: &CompanyContext,
        edit: GoalEdit,
    ) -> impl Future<Output = Result<SubmissionOutcome, GoalWriteError>> + Send;
}

pub async fn submit_goal_creation(
    repo: &impl GoalProposalRepository,
    actor: &CompanyContext,
    definition: GoalDefinition,
) -> Result<SubmissionOutcome, GoalWriteError> {
    repo.submit_creation(actor, validate_definition(definition)?)
        .await
}

pub struct DecisionStage {
    pub parallel: bool,
    pub current: i32,
}

pub struct StageVotes {
    pub all_required: bool,
    pub approved: bool,
    pub rejected: bool,
    pub waiting: bool,
}

/// A decision, its stage changes and its goal write share this transaction.
pub trait ApprovalDecisionTransaction: Send {
    fn stage(&self) -> DecisionStage;

    fn record_vote(
        &mut self,
        stage: i32,
        decision: Decision,
    ) -> impl Future<Output = Result<StageVotes, GoalWriteError>> + Send;

    fn pass_stage(
        &mut self,
        stage: i32,
    ) -> impl Future<Output = Result<Option<i32>, GoalWriteError>> + Send;

    fn advance(&mut self, next: i32) -> impl Future<Output = Result<(), GoalWriteError>> + Send;

    fn reject(&mut self) -> impl Future<Output = Result<(), GoalWriteError>> + Send;

    fn finalize(&mut self) -> impl Future<Output = Result<Uuid, GoalWriteError>> + Send;

    fn commit(self) -> impl Future<Output = Result<(), GoalWriteError>> + Send;
}

pub trait ApprovalDecisionRepository {
    type Transaction<'a>: ApprovalDecisionTransaction
    where
        Self: 'a;

    fn begin_decision<'a>(
        &'a self,
        actor: &'a CompanyContext,
        request: Uuid,
    ) -> impl Future<Output = Result<Self::Transaction<'a>, GoalWriteError>> + Send + 'a;
}

pub async fn decide_goal_creation(
    repo: &impl ApprovalDecisionRepository,
    actor: &CompanyContext,
    request: Uuid,
    decision: Decision,
) -> Result<DecisionOutcome, GoalWriteError> {
    decide_goal_request(repo, actor, request, decision, None).await
}

pub async fn decide_goal_creation_stage(
    repo: &impl ApprovalDecisionRepository,
    actor: &CompanyContext,
    request: Uuid,
    stage: i32,
    decision: Decision,
) -> Result<DecisionOutcome, GoalWriteError> {
    decide_goal_request(repo, actor, request, decision, Some(stage)).await
}

async fn decide_goal_request(
    repo: &impl ApprovalDecisionRepository,
    actor: &CompanyContext,
    request: Uuid,
    decision: Decision,
    requested_stage: Option<i32>,
) -> Result<DecisionOutcome, GoalWriteError> {
    let mut transaction = repo.begin_decision(actor, request).await?;
    let context = transaction.stage();
    let stage =
        select_stage(context.parallel, context.current, requested_stage).map_err(|error| {
            match error {
                StageSelectionError::Required => GoalWriteError::Invalid,
                StageSelectionError::NotCurrent => GoalWriteError::Forbidden,
            }
        })?;
    let votes = transaction.record_vote(stage, decision).await?;
    let outcome = match evaluate_votes(
        votes.all_required,
        votes.approved,
        votes.rejected,
        votes.waiting,
    ) {
        StageOutcome::Waiting => DecisionOutcome::Pending,
        StageOutcome::Failed => {
            transaction.reject().await?;
            DecisionOutcome::Rejected
        }
        StageOutcome::Passed => {
            match after_pass(context.parallel, transaction.pass_stage(stage).await?) {
                PassedStage::WaitForParallelStages => DecisionOutcome::Pending,
                PassedStage::AdvanceTo(next) => {
                    transaction.advance(next).await?;
                    DecisionOutcome::Pending
                }
                PassedStage::Finalize => DecisionOutcome::Approved(transaction.finalize().await?),
            }
        }
    };
    transaction.commit().await?;
    Ok(outcome)
}

pub struct ProgressApprovalPolicy {
    pub id: Uuid,
    pub parallel: bool,
}

/// All operations for one submission share a transaction owned by the adapter.
pub trait ProgressApprovalTransaction: Send {
    fn active_policy(
        &mut self,
    ) -> impl Future<Output = Result<Option<ProgressApprovalPolicy>, GoalWriteError>> + Send;

    fn apply(self) -> impl Future<Output = Result<Vec<i64>, GoalWriteError>> + Send;

    fn request_approval(
        self,
        policy: ProgressApprovalPolicy,
    ) -> impl Future<Output = Result<Uuid, GoalWriteError>> + Send;
}

pub trait ProgressApprovalRepository {
    type Transaction<'a>: ProgressApprovalTransaction
    where
        Self: 'a;

    fn begin_progress<'a>(
        &'a self,
        actor: &'a CompanyContext,
        updates: Vec<RecordProgress>,
    ) -> impl Future<Output = Result<Self::Transaction<'a>, GoalWriteError>> + Send + 'a;
}

pub async fn submit_goal_progress(
    repo: &impl ProgressApprovalRepository,
    actor: &CompanyContext,
    update: RecordProgress,
) -> Result<ProgressSubmission, GoalWriteError> {
    match submit_goal_progress_batch(repo, actor, vec![update]).await? {
        BatchProgressSubmission::Applied(revisions) => Ok(ProgressSubmission::Applied(
            *revisions.first().ok_or(GoalWriteError::Invalid)?,
        )),
        BatchProgressSubmission::Pending(id) => Ok(ProgressSubmission::Pending(id)),
    }
}

pub enum BatchProgressSubmission {
    Applied(Vec<i64>),
    Pending(Uuid),
}

pub async fn submit_goal_progress_batch(
    repo: &impl ProgressApprovalRepository,
    actor: &CompanyContext,
    updates: Vec<RecordProgress>,
) -> Result<BatchProgressSubmission, GoalWriteError> {
    let goal = updates.first().ok_or(GoalWriteError::Invalid)?.goal_id;
    if updates.len() > 100 {
        return Err(GoalWriteError::Invalid);
    }
    let mut ids = HashSet::new();
    for update in &updates {
        validate_progress(update)?;
        if update.goal_id != goal || !ids.insert(update.key_result_id) {
            return Err(GoalWriteError::Invalid);
        }
    }
    let mut transaction = repo.begin_progress(actor, updates).await?;
    match transaction.active_policy().await? {
        Some(policy) => transaction
            .request_approval(policy)
            .await
            .map(BatchProgressSubmission::Pending),
        None => transaction
            .apply()
            .await
            .map(BatchProgressSubmission::Applied),
    }
}

pub async fn submit_goal_edit(
    repo: &impl GoalProposalRepository,
    actor: &CompanyContext,
    edit: GoalEdit,
) -> Result<SubmissionOutcome, GoalWriteError> {
    repo.submit_edit(actor, validate_edit(edit)?).await
}
