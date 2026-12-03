use std::future::Future;

use uuid::Uuid;

use super::access::{AccessError, CompanyContext};
use crate::domain::goal_assignments::{BulkGoalDraft, BulkGoalIssue};

#[derive(Debug)]
pub enum BulkGoalError {
    Forbidden,
    NotFound,
    Conflict,
    Invalid(BulkGoalIssue),
    InvalidEmployee,
    InvalidCycle,
    InvalidAlignment,
    LegacyMigrationBlocked,
    LegacyOverlap,
    LegacyIncompatibleGoal,
    LegacyHistoryConflict,
    LegacyInvalidScoring,
    LegacyInvalidCycle,
    NoRecipients,
    StageRequired,
    MissingBranch(Uuid),
    OutsidePeriod,
    InvalidApprovalRoute {
        branch: Uuid,
        stage: Option<i32>,
        selector: Option<i32>,
    },
    InvalidReviewer,
    Storage(AccessError),
}

#[derive(Clone, Copy)]
pub struct DraftVersion {
    pub id: Uuid,
    pub revision: i64,
}

pub struct BulkGoalRecord {
    pub version: DraftVersion,
    pub submitted: bool,
    pub draft: BulkGoalDraft,
}

pub trait BulkGoalDraftRepository {
    fn save(
        &self,
        actor: &CompanyContext,
        existing: Option<DraftVersion>,
        draft: BulkGoalDraft,
    ) -> impl Future<Output = Result<DraftVersion, BulkGoalError>> + Send;
    fn find(
        &self,
        actor: &CompanyContext,
        id: Uuid,
    ) -> impl Future<Output = Result<BulkGoalRecord, BulkGoalError>> + Send;
}

pub async fn save_draft(
    repo: &impl BulkGoalDraftRepository,
    actor: &CompanyContext,
    existing: Option<DraftVersion>,
    mut draft: BulkGoalDraft,
) -> Result<DraftVersion, BulkGoalError> {
    authorize(actor)?;
    draft.validate().map_err(BulkGoalError::Invalid)?;
    draft.title = draft.title.trim().to_owned();
    repo.save(actor, existing, draft).await
}

pub async fn read_draft(
    repo: &impl BulkGoalDraftRepository,
    actor: &CompanyContext,
    id: Uuid,
) -> Result<BulkGoalRecord, BulkGoalError> {
    authorize(actor)?;
    repo.find(actor, id).await
}

fn authorize(actor: &CompanyContext) -> Result<(), BulkGoalError> {
    if actor.policy.can_manage_company() {
        Ok(())
    } else {
        Err(BulkGoalError::Forbidden)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct BranchSubmission {
    pub branch_id: Uuid,
    pub requires_approval: bool,
    pub goal_ids: Vec<Uuid>,
}

pub trait BulkGoalSubmissionRepository {
    fn submit(
        &self,
        actor: &CompanyContext,
        version: DraftVersion,
    ) -> impl Future<Output = Result<Vec<BranchSubmission>, BulkGoalError>> + Send;
}

pub async fn submit_draft(
    repo: &impl BulkGoalSubmissionRepository,
    actor: &CompanyContext,
    version: DraftVersion,
) -> Result<Vec<BranchSubmission>, BulkGoalError> {
    authorize(actor)?;
    repo.submit(actor, version).await
}

#[derive(Clone, Copy)]
pub struct BranchRequest {
    pub batch_id: Uuid,
    pub branch_id: Uuid,
}

#[derive(Debug, PartialEq, Eq)]
pub enum BranchDecision {
    Pending,
    Active(Vec<Uuid>),
    Rejected,
}

pub trait BulkGoalDecisionRepository {
    fn decide(
        &self,
        actor: &CompanyContext,
        request: BranchRequest,
        stage: Option<i32>,
        decision: super::approvals::Decision,
    ) -> impl Future<Output = Result<BranchDecision, BulkGoalError>> + Send;
}

#[derive(Clone, Copy)]
pub struct TargetChange {
    pub batch_id: Uuid,
    pub employee_id: Uuid,
    pub expected_version: i64,
    pub target_override: Option<rust_decimal::Decimal>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum TargetSubmission {
    Pending(Uuid),
    Applied(Uuid),
}

#[derive(Debug, PartialEq, Eq)]
pub enum TargetDecision {
    Pending,
    Applied,
    Rejected,
}

pub trait BulkGoalTargetRepository {
    fn propose(
        &self,
        actor: &CompanyContext,
        change: TargetChange,
    ) -> impl Future<Output = Result<TargetSubmission, BulkGoalError>> + Send;
    fn decide_target(
        &self,
        actor: &CompanyContext,
        id: Uuid,
        stage: Option<i32>,
        decision: super::approvals::Decision,
    ) -> impl Future<Output = Result<TargetDecision, BulkGoalError>> + Send;
}

pub async fn propose_target(
    repo: &impl BulkGoalTargetRepository,
    actor: &CompanyContext,
    change: TargetChange,
) -> Result<TargetSubmission, BulkGoalError> {
    authorize(actor)?;
    repo.propose(actor, change).await
}

#[derive(Debug)]
pub enum BranchStatus {
    Pending,
    Active,
    Rejected,
}

pub struct RecipientOutcome {
    pub employee_id: Uuid,
    pub branch_id: Uuid,
    pub branch_name: String,
    pub status: BranchStatus,
    pub goal_id: Option<Uuid>,
    pub goal_version: Option<i64>,
    pub effective_target: rust_decimal::Decimal,
    pub pending_target_revision_id: Option<Uuid>,
}

pub trait BulkGoalOutcomeRepository {
    fn outcomes(
        &self,
        actor: &CompanyContext,
        batch: Uuid,
    ) -> impl Future<Output = Result<Vec<RecipientOutcome>, BulkGoalError>> + Send;
}

pub async fn read_outcomes(
    repo: &impl BulkGoalOutcomeRepository,
    actor: &CompanyContext,
    id: Uuid,
) -> Result<Vec<RecipientOutcome>, BulkGoalError> {
    authorize(actor)?;
    repo.outcomes(actor, id).await
}

pub struct BulkGoalBatchSummary {
    pub version: DraftVersion,
    pub title: String,
    pub period: crate::domain::goals::GoalPeriod,
    pub submitted: bool,
    pub recipient_count: i64,
}

pub struct BulkGoalBatchPage {
    pub items: Vec<BulkGoalBatchSummary>,
    pub has_more: bool,
}

pub trait BulkGoalBatchListRepository {
    fn list_batches(
        &self,
        actor: &CompanyContext,
        offset: u32,
    ) -> impl Future<Output = Result<BulkGoalBatchPage, BulkGoalError>> + Send;
}

pub async fn list_batches(
    repo: &impl BulkGoalBatchListRepository,
    actor: &CompanyContext,
    offset: u32,
) -> Result<BulkGoalBatchPage, BulkGoalError> {
    authorize(actor)?;
    repo.list_batches(actor, offset).await
}

pub enum BulkApprovalRequest {
    Branch(BranchRequest),
    Target {
        revision_id: Uuid,
        employee_id: Uuid,
        employee_name: String,
        previous: rust_decimal::Decimal,
        proposed: rust_decimal::Decimal,
    },
}

pub struct BulkApprovalItem {
    pub request: BulkApprovalRequest,
    pub batch_id: Uuid,
    pub branch_id: Uuid,
    pub title: String,
    pub branch_name: String,
    pub stages: Vec<i32>,
}

pub trait BulkGoalInboxRepository {
    fn approval_inbox(
        &self,
        actor: &CompanyContext,
        offset: u32,
    ) -> impl Future<Output = Result<Vec<BulkApprovalItem>, BulkGoalError>> + Send;
}

pub struct BulkBranchApproval {
    pub title: String,
    pub description: String,
    pub period: crate::domain::goals::GoalPeriod,
    pub measurement: crate::domain::goals::Measurement,
    pub recipients: Vec<BulkBranchApprovalRecipient>,
}

pub struct BulkBranchApprovalRecipient {
    pub employee_id: Uuid,
    pub employee_name: String,
    pub company_employee_id: String,
    pub target: rust_decimal::Decimal,
}

pub trait BulkGoalBranchApprovalReader {
    fn branch_approval(
        &self,
        actor: &CompanyContext,
        request: BranchRequest,
    ) -> impl Future<Output = Result<BulkBranchApproval, BulkGoalError>> + Send;
}

pub trait BulkGoalCycleRepository {
    fn assign_cycle(
        &self,
        actor: &CompanyContext,
        batch: Uuid,
        employee: Uuid,
        cycle: Uuid,
    ) -> impl Future<Output = Result<(), BulkGoalError>> + Send;
}

pub async fn assign_bulk_cycle(
    repo: &impl BulkGoalCycleRepository,
    actor: &CompanyContext,
    batch: Uuid,
    employee: Uuid,
    cycle: Uuid,
) -> Result<(), BulkGoalError> {
    authorize(actor)?;
    repo.assign_cycle(actor, batch, employee, cycle).await
}
