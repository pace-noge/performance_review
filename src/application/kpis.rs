use std::future::Future;

use uuid::Uuid;

use super::access::{AccessError, CompanyContext};
use crate::domain::kpis::{Draft, DraftIssue};

#[derive(Debug)]
pub enum KpiError {
    Forbidden,
    NotFound,
    Conflict,
    Invalid(DraftIssue),
    InvalidEmployee,
    InvalidReviewer,
    InvalidUpdater,
    InvalidCheckIn,
    InvalidCheckInDate,
    ActualOutOfRange,
    NoAssignments,
    StageRequired,
    InvalidAssignment(Uuid),
    InvalidApprovalRoute {
        branch: Uuid,
        stage: Option<i32>,
        selector: Option<i32>,
    },
    Storage(AccessError),
}

#[derive(Debug)]
pub struct DraftRecord {
    pub id: Uuid,
    pub revision: i64,
    pub draft: Draft,
    pub submitted: bool,
}

#[derive(Clone, Copy)]
pub struct ExistingDraft {
    pub id: Uuid,
    pub revision: i64,
}

pub struct DraftSummary {
    pub id: Uuid,
    pub name: String,
    pub submitted: bool,
}

pub trait KpiDraftRepository {
    fn list(
        &self,
        company: Uuid,
        offset: u32,
    ) -> impl Future<Output = Result<Vec<DraftSummary>, KpiError>> + Send;
    fn save(
        &self,
        company: Uuid,
        existing: Option<ExistingDraft>,
        draft: Draft,
    ) -> impl Future<Output = Result<Uuid, KpiError>> + Send;

    fn find(
        &self,
        company: Uuid,
        id: Uuid,
    ) -> impl Future<Output = Result<DraftRecord, KpiError>> + Send;
}

pub async fn save_draft(
    repository: &impl KpiDraftRepository,
    actor: &CompanyContext,
    existing: Option<ExistingDraft>,
    draft: Draft,
) -> Result<Uuid, KpiError> {
    authorize(actor)?;
    draft.validate().map_err(KpiError::Invalid)?;
    repository.save(actor.company_id, existing, draft).await
}

pub async fn read_draft(
    repository: &impl KpiDraftRepository,
    actor: &CompanyContext,
    id: Uuid,
) -> Result<DraftRecord, KpiError> {
    authorize(actor)?;
    repository.find(actor.company_id, id).await
}

pub async fn list_drafts(
    repository: &impl KpiDraftRepository,
    actor: &CompanyContext,
    offset: u32,
) -> Result<Vec<DraftSummary>, KpiError> {
    authorize(actor)?;
    repository.list(actor.company_id, offset).await
}

fn authorize(actor: &CompanyContext) -> Result<(), KpiError> {
    if actor.policy.can_manage_company() {
        Ok(())
    } else {
        Err(KpiError::Forbidden)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct BranchSubmission {
    pub branch_id: Uuid,
    pub requires_approval: bool,
}

pub trait KpiSubmissionRepository {
    fn submit(
        &self,
        actor: &CompanyContext,
        existing: ExistingDraft,
    ) -> impl Future<Output = Result<Vec<BranchSubmission>, KpiError>> + Send;
}

pub async fn submit_draft(
    repository: &impl KpiSubmissionRepository,
    actor: &CompanyContext,
    existing: ExistingDraft,
) -> Result<Vec<BranchSubmission>, KpiError> {
    authorize(actor)?;
    repository.submit(actor, existing).await
}

#[derive(Clone, Copy)]
pub struct BranchRequestKey {
    pub kpi_id: Uuid,
    pub branch_id: Uuid,
}

#[derive(Debug, PartialEq, Eq)]
pub enum BranchDecision {
    Pending,
    Active,
    Rejected,
}

#[derive(Debug)]
pub struct BranchApproval {
    pub name: String,
    pub status: BranchDecision,
    pub eligible_stages: Vec<i32>,
    pub targets: Vec<SubmittedTarget>,
}

#[derive(Debug)]
pub struct SubmittedTarget {
    pub employee_id: Uuid,
    pub employee_name: String,
    pub company_employee_id: String,
    pub target: rust_decimal::Decimal,
}

pub trait KpiBranchApprovalRepository {
    fn branch_approval(
        &self,
        actor: &CompanyContext,
        key: BranchRequestKey,
    ) -> impl Future<Output = Result<BranchApproval, KpiError>> + Send;

    fn decide_branch(
        &self,
        actor: &CompanyContext,
        key: BranchRequestKey,
        stage: Option<i32>,
        decision: super::approvals::Decision,
    ) -> impl Future<Output = Result<BranchDecision, KpiError>> + Send;
}

#[derive(Clone, Copy)]
pub struct TargetChange {
    pub kpi_id: Uuid,
    pub employee_id: Uuid,
    pub expected_revision: i64,
    pub target_override: Option<rust_decimal::Decimal>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum TargetSubmission {
    Applied(Uuid),
    Pending(Uuid),
}

pub trait KpiTargetRepository {
    fn propose(
        &self,
        actor: &CompanyContext,
        change: TargetChange,
    ) -> impl Future<Output = Result<TargetSubmission, KpiError>> + Send;
}

pub async fn propose_target(
    repository: &impl KpiTargetRepository,
    actor: &CompanyContext,
    change: TargetChange,
) -> Result<TargetSubmission, KpiError> {
    authorize(actor)?;
    repository.propose(actor, change).await
}

#[derive(Debug, PartialEq, Eq)]
pub enum TargetDecision {
    Pending,
    Applied,
    Rejected,
}

#[derive(Debug)]
pub struct TargetApproval {
    pub kpi_id: Uuid,
    pub branch_id: Uuid,
    pub employee_id: Uuid,
    pub employee_name: String,
    pub company_employee_id: String,
    pub previous_target: rust_decimal::Decimal,
    pub proposed_target: rust_decimal::Decimal,
    pub status: TargetDecision,
    pub eligible_stages: Vec<i32>,
}

pub trait KpiTargetApprovalRepository {
    fn target_approval(
        &self,
        actor: &CompanyContext,
        id: Uuid,
    ) -> impl Future<Output = Result<TargetApproval, KpiError>> + Send;

    fn decide_target(
        &self,
        actor: &CompanyContext,
        id: Uuid,
        stage: Option<i32>,
        decision: super::approvals::Decision,
    ) -> impl Future<Output = Result<TargetDecision, KpiError>> + Send;
}

pub struct AssignmentTarget {
    pub employee_id: Uuid,
    pub effective_target: rust_decimal::Decimal,
    pub target_revision: i64,
    pub pending_revision_id: Option<Uuid>,
}

pub struct BranchOutcome {
    pub branch_id: Uuid,
    pub branch_name: String,
    pub status: BranchDecision,
    pub assignments: Vec<AssignmentTarget>,
}

pub struct EmployeeKpi {
    pub employee_id: Uuid,
    pub id: Uuid,
    pub name: String,
    pub unit: String,
    pub effective_target: rust_decimal::Decimal,
    pub starts_on: chrono::NaiveDate,
    pub ends_on: chrono::NaiveDate,
}

pub enum PendingApproval {
    Branch(BranchRequestKey),
    TargetRevision(Uuid),
}

pub struct InboxItem {
    pub approval: PendingApproval,
    pub name: String,
    pub branch_name: String,
    pub stages: Vec<i32>,
}

pub trait KpiWorkspaceReader {
    fn branch_outcomes(
        &self,
        actor: &CompanyContext,
        kpi: Uuid,
    ) -> impl Future<Output = Result<Vec<BranchOutcome>, KpiError>> + Send;

    fn my_assignments(
        &self,
        actor: &CompanyContext,
        offset: u32,
    ) -> impl Future<Output = Result<Vec<EmployeeKpi>, KpiError>> + Send;

    fn approval_inbox(
        &self,
        actor: &CompanyContext,
        offset: u32,
    ) -> impl Future<Output = Result<Vec<InboxItem>, KpiError>> + Send;
}
