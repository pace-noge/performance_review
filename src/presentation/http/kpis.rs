use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    application::{
        access::CompanyContext,
        approvals::Decision,
        kpis::{
            self, BranchDecision, BranchRequestKey, ExistingDraft, KpiBranchApprovalRepository,
            KpiError, KpiTargetApprovalRepository, KpiWorkspaceReader, PendingApproval,
            TargetChange, TargetDecision, TargetSubmission,
        },
    },
    domain::kpis::{Assignment, Draft, DraftIssue},
};

use super::{
    AuthState,
    session::{company_context, internal_error, trusted_origin},
};

#[derive(Serialize, ToSchema)]
pub(super) struct KpiIssue {
    message: &'static str,
    branch_id: Option<Uuid>,
    employee_id: Option<Uuid>,
    stage: Option<i32>,
    selector: Option<i32>,
}
pub(super) type Failure = (StatusCode, Json<KpiIssue>);

pub(super) fn problem(error: KpiError) -> Failure {
    let mut issue = KpiIssue {
        message: "",
        branch_id: None,
        employee_id: None,
        stage: None,
        selector: None,
    };
    let status = match error {
        KpiError::Forbidden => {
            issue.message = "KPI access denied.";
            StatusCode::FORBIDDEN
        }
        KpiError::NotFound => {
            issue.message = "KPI record not found.";
            StatusCode::NOT_FOUND
        }
        KpiError::Conflict => {
            issue.message = "This KPI record has changed or is already finalized.";
            StatusCode::CONFLICT
        }
        KpiError::Storage(error) => {
            issue.message = "Could not save or read the KPI record.";
            internal_error(error)
        }
        validation => {
            issue.message = match validation {
                KpiError::Invalid(DraftIssue::NameRequired) => "Enter a KPI name.",
                KpiError::Invalid(DraftIssue::UnitRequired) => "Enter a measurement unit.",
                KpiError::Invalid(DraftIssue::InvalidPeriod) => {
                    "End date must be on or after start date."
                }
                KpiError::Invalid(DraftIssue::DuplicateEmployee(employee)) => {
                    issue.employee_id = Some(employee);
                    "An employee can be assigned only once."
                }
                KpiError::InvalidEmployee => "Select employees in this company.",
                KpiError::InvalidUpdater => {
                    "Select distinct employees with active linked accounts."
                }
                KpiError::InvalidCheckIn => "Check the note length and evidence link.",
                KpiError::InvalidCheckInDate => {
                    "Choose a date within the KPI period that is today or earlier."
                }
                KpiError::ActualOutOfRange => {
                    "The accumulated actual is outside the supported decimal range."
                }
                KpiError::InvalidReviewer => "Select an active employee with a linked account.",
                KpiError::NoAssignments => "Select at least one employee.",
                KpiError::StageRequired => "Select an approval stage.",
                KpiError::InvalidAssignment(employee) => {
                    issue.employee_id = Some(employee);
                    "The employee needs an active work assignment."
                }
                KpiError::InvalidApprovalRoute {
                    branch,
                    stage,
                    selector,
                } => {
                    issue.branch_id = Some(branch);
                    issue.stage = stage;
                    issue.selector = selector;
                    "No eligible approver was resolved for this branch and selector."
                }
                _ => unreachable!("status handled above"),
            };
            StatusCode::UNPROCESSABLE_ENTITY
        }
    };
    (status, Json(issue))
}

pub(super) async fn actor(
    state: &AuthState,
    headers: &HeaderMap,
    company: Uuid,
    write: bool,
) -> Result<CompanyContext, Failure> {
    if write && !trusted_origin(headers, state) {
        return Err(problem(KpiError::Forbidden));
    }
    company_context(state, headers, company)
        .await
        .map_err(|status| {
            (
                status,
                Json(KpiIssue {
                    message: "Company access is required.",
                    branch_id: None,
                    employee_id: None,
                    stage: None,
                    selector: None,
                }),
            )
        })
}

#[derive(Deserialize, Serialize, ToSchema)]
pub(super) struct KpiDraftDto {
    progress_mode: Option<super::kpi_check_ins::KpiProgressModeDto>,
    name: String,
    description: String,
    unit: String,
    default_target: Decimal,
    starts_on: NaiveDate,
    ends_on: NaiveDate,
    assignments: Vec<KpiAssignmentDto>,
}
#[derive(Deserialize, Serialize, ToSchema)]
struct KpiAssignmentDto {
    employee_id: Uuid,
    target_override: Option<Decimal>,
}

impl From<KpiDraftDto> for Draft {
    fn from(value: KpiDraftDto) -> Self {
        Self {
            progress_mode: value.progress_mode.map(Into::into),
            name: value.name,
            description: value.description,
            unit: value.unit,
            default_target: value.default_target,
            starts_on: value.starts_on,
            ends_on: value.ends_on,
            assignments: value
                .assignments
                .into_iter()
                .map(|row| Assignment {
                    employee_id: row.employee_id,
                    target_override: row.target_override,
                })
                .collect(),
        }
    }
}
impl From<Draft> for KpiDraftDto {
    fn from(value: Draft) -> Self {
        Self {
            progress_mode: value.progress_mode.map(Into::into),
            name: value.name,
            description: value.description,
            unit: value.unit,
            default_target: value.default_target,
            starts_on: value.starts_on,
            ends_on: value.ends_on,
            assignments: value
                .assignments
                .into_iter()
                .map(|row| KpiAssignmentDto {
                    employee_id: row.employee_id,
                    target_override: row.target_override,
                })
                .collect(),
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct KpiDetailDto {
    id: Uuid,
    revision: i64,
    submitted: bool,
    draft: KpiDraftDto,
}
#[derive(Serialize, ToSchema)]
struct KpiSummaryDto {
    id: Uuid,
    name: String,
    submitted: bool,
}
#[derive(Serialize, ToSchema)]
pub(super) struct KpiListDto {
    items: Vec<KpiSummaryDto>,
    has_more: bool,
}
#[derive(Deserialize)]
pub(super) struct Paging {
    offset: Option<u32>,
}
#[derive(Serialize, ToSchema)]
pub(super) struct KpiIdDto {
    id: Uuid,
}
#[derive(Deserialize, ToSchema)]
pub(super) struct KpiRevisionDto {
    revision: i64,
}
#[derive(Deserialize, ToSchema)]
pub(super) struct KpiUpdateDto {
    revision: i64,
    draft: KpiDraftDto,
}
#[derive(Serialize, ToSchema)]
pub(super) struct KpiBranchSubmissionDto {
    branch_id: Uuid,
    requires_approval: bool,
}
#[derive(Deserialize, ToSchema)]
pub(super) struct KpiTargetChangeDto {
    revision: i64,
    target_override: Option<Decimal>,
}
#[derive(Serialize, ToSchema)]
pub(super) struct KpiTargetSubmissionDto {
    id: Uuid,
    pending: bool,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
enum KpiVoteDto {
    Approve,
    Reject,
}
#[derive(Deserialize, ToSchema)]
pub(super) struct KpiDecisionInput {
    stage: Option<i32>,
    decision: KpiVoteDto,
}
impl From<KpiVoteDto> for Decision {
    fn from(value: KpiVoteDto) -> Self {
        match value {
            KpiVoteDto::Approve => Self::Approve,
            KpiVoteDto::Reject => Self::Reject,
        }
    }
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(super) enum KpiBranchStatusDto {
    Pending,
    Active,
    Rejected,
}
impl From<BranchDecision> for KpiBranchStatusDto {
    fn from(value: BranchDecision) -> Self {
        match value {
            BranchDecision::Pending => Self::Pending,
            BranchDecision::Active => Self::Active,
            BranchDecision::Rejected => Self::Rejected,
        }
    }
}
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(super) enum KpiTargetStatusDto {
    Pending,
    Applied,
    Rejected,
}
impl From<TargetDecision> for KpiTargetStatusDto {
    fn from(value: TargetDecision) -> Self {
        match value {
            TargetDecision::Pending => Self::Pending,
            TargetDecision::Applied => Self::Applied,
            TargetDecision::Rejected => Self::Rejected,
        }
    }
}
#[derive(Serialize, ToSchema)]
struct KpiSubmittedTargetDto {
    employee_id: Uuid,
    employee_name: String,
    company_employee_id: String,
    target: Decimal,
}
#[derive(Serialize, ToSchema)]
pub(super) struct KpiBranchApprovalDto {
    name: String,
    status: KpiBranchStatusDto,
    eligible_stages: Vec<i32>,
    targets: Vec<KpiSubmittedTargetDto>,
}
#[derive(Serialize, ToSchema)]
pub(super) struct KpiTargetApprovalDto {
    kpi_id: Uuid,
    branch_id: Uuid,
    employee_id: Uuid,
    employee_name: String,
    company_employee_id: String,
    previous_target: Decimal,
    proposed_target: Decimal,
    status: KpiTargetStatusDto,
    eligible_stages: Vec<i32>,
}

#[utoipa::path(operation_id="list_kpis",get,path="/api/companies/{company_id}/kpis",params(("company_id"=Uuid,Path),("offset"=Option<u32>,Query)),responses((status=200,body=KpiListDto),(status=403,body=KpiIssue)))]
pub(super) async fn list(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
    Query(page): Query<Paging>,
) -> Result<Json<KpiListDto>, Failure> {
    let actor = actor(&state, &headers, company, false).await?;
    let rows = kpis::list_drafts(state.kpis(), &actor, page.offset.unwrap_or(0))
        .await
        .map_err(problem)?;
    Ok(Json(KpiListDto {
        has_more: rows.len() > 50,
        items: rows
            .into_iter()
            .take(50)
            .map(|row| KpiSummaryDto {
                id: row.id,
                name: row.name,
                submitted: row.submitted,
            })
            .collect(),
    }))
}

#[utoipa::path(operation_id="create_kpi",post,path="/api/companies/{company_id}/kpis",params(("company_id"=Uuid,Path)),request_body=KpiDraftDto,responses((status=201,body=KpiIdDto),(status=403,body=KpiIssue),(status=422,body=KpiIssue)))]
pub(super) async fn create(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
    Json(input): Json<KpiDraftDto>,
) -> Result<(StatusCode, Json<KpiIdDto>), Failure> {
    let actor = actor(&state, &headers, company, true).await?;
    let id = kpis::save_draft(state.kpis(), &actor, None, input.into())
        .await
        .map_err(problem)?;
    Ok((StatusCode::CREATED, Json(KpiIdDto { id })))
}

#[utoipa::path(operation_id="read_kpi",get,path="/api/companies/{company_id}/kpis/{kpi_id}",params(("company_id"=Uuid,Path),("kpi_id"=Uuid,Path)),responses((status=200,body=KpiDetailDto),(status=403,body=KpiIssue),(status=404,body=KpiIssue)))]
pub(super) async fn detail(
    State(state): State<Arc<AuthState>>,
    Path((company, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<KpiDetailDto>, Failure> {
    let actor = actor(&state, &headers, company, false).await?;
    let row = kpis::read_draft(state.kpis(), &actor, id)
        .await
        .map_err(problem)?;
    Ok(Json(KpiDetailDto {
        id: row.id,
        revision: row.revision,
        submitted: row.submitted,
        draft: row.draft.into(),
    }))
}

#[utoipa::path(operation_id="update_kpi",put,path="/api/companies/{company_id}/kpis/{kpi_id}",params(("company_id"=Uuid,Path),("kpi_id"=Uuid,Path)),request_body=KpiUpdateDto,responses((status=204),(status=403,body=KpiIssue),(status=404,body=KpiIssue),(status=409,body=KpiIssue),(status=422,body=KpiIssue)))]
pub(super) async fn update(
    State(state): State<Arc<AuthState>>,
    Path((company, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<KpiUpdateDto>,
) -> Result<StatusCode, Failure> {
    let actor = actor(&state, &headers, company, true).await?;
    kpis::save_draft(
        state.kpis(),
        &actor,
        Some(ExistingDraft {
            id,
            revision: input.revision,
        }),
        input.draft.into(),
    )
    .await
    .map_err(problem)?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(operation_id="submit_kpi",post,path="/api/companies/{company_id}/kpis/{kpi_id}/submit",params(("company_id"=Uuid,Path),("kpi_id"=Uuid,Path)),request_body=KpiRevisionDto,responses((status=200,body=Vec<KpiBranchSubmissionDto>),(status=403,body=KpiIssue),(status=404,body=KpiIssue),(status=409,body=KpiIssue),(status=422,body=KpiIssue)))]
pub(super) async fn submit(
    State(state): State<Arc<AuthState>>,
    Path((company, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<KpiRevisionDto>,
) -> Result<Json<Vec<KpiBranchSubmissionDto>>, Failure> {
    let actor = actor(&state, &headers, company, true).await?;
    let rows = kpis::submit_draft(
        state.kpis(),
        &actor,
        ExistingDraft {
            id,
            revision: input.revision,
        },
    )
    .await
    .map_err(problem)?;
    Ok(Json(
        rows.into_iter()
            .map(|row| KpiBranchSubmissionDto {
                branch_id: row.branch_id,
                requires_approval: row.requires_approval,
            })
            .collect(),
    ))
}

#[utoipa::path(operation_id="read_kpi_branch_approval",get,path="/api/companies/{company_id}/kpis/{kpi_id}/branches/{branch_id}/approval",params(("company_id"=Uuid,Path),("kpi_id"=Uuid,Path),("branch_id"=Uuid,Path)),responses((status=200,body=KpiBranchApprovalDto),(status=403,body=KpiIssue),(status=404,body=KpiIssue)))]
pub(super) async fn branch_approval(
    State(state): State<Arc<AuthState>>,
    Path((company, kpi_id, branch_id)): Path<(Uuid, Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<KpiBranchApprovalDto>, Failure> {
    let actor = actor(&state, &headers, company, false).await?;
    let row = state
        .kpi_approvals()
        .branch_approval(&actor, BranchRequestKey { kpi_id, branch_id })
        .await
        .map_err(problem)?;
    Ok(Json(KpiBranchApprovalDto {
        name: row.name,
        status: row.status.into(),
        eligible_stages: row.eligible_stages,
        targets: row
            .targets
            .into_iter()
            .map(|row| KpiSubmittedTargetDto {
                employee_id: row.employee_id,
                employee_name: row.employee_name,
                company_employee_id: row.company_employee_id,
                target: row.target,
            })
            .collect(),
    }))
}

#[utoipa::path(operation_id="decide_kpi_branch_approval",post,path="/api/companies/{company_id}/kpis/{kpi_id}/branches/{branch_id}/approval",params(("company_id"=Uuid,Path),("kpi_id"=Uuid,Path),("branch_id"=Uuid,Path)),request_body=KpiDecisionInput,responses((status=200,body=KpiBranchStatusDto),(status=403,body=KpiIssue),(status=404,body=KpiIssue),(status=409,body=KpiIssue),(status=422,body=KpiIssue)))]
pub(super) async fn decide_branch(
    State(state): State<Arc<AuthState>>,
    Path((company, kpi_id, branch_id)): Path<(Uuid, Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<KpiDecisionInput>,
) -> Result<Json<KpiBranchStatusDto>, Failure> {
    let actor = actor(&state, &headers, company, true).await?;
    let status = state
        .kpi_approvals()
        .decide_branch(
            &actor,
            BranchRequestKey { kpi_id, branch_id },
            input.stage,
            input.decision.into(),
        )
        .await
        .map_err(problem)?;
    Ok(Json(status.into()))
}

#[utoipa::path(operation_id="propose_kpi_target_change",post,path="/api/companies/{company_id}/kpis/{kpi_id}/employees/{employee_id}/target",params(("company_id"=Uuid,Path),("kpi_id"=Uuid,Path),("employee_id"=Uuid,Path)),request_body=KpiTargetChangeDto,responses((status=201,body=KpiTargetSubmissionDto),(status=403,body=KpiIssue),(status=404,body=KpiIssue),(status=409,body=KpiIssue),(status=422,body=KpiIssue)))]
pub(super) async fn change_target(
    State(state): State<Arc<AuthState>>,
    Path((company, kpi_id, employee_id)): Path<(Uuid, Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<KpiTargetChangeDto>,
) -> Result<(StatusCode, Json<KpiTargetSubmissionDto>), Failure> {
    let actor = actor(&state, &headers, company, true).await?;
    let result = kpis::propose_target(
        state.kpi_targets(),
        &actor,
        TargetChange {
            kpi_id,
            employee_id,
            expected_revision: input.revision,
            target_override: input.target_override,
        },
    )
    .await
    .map_err(problem)?;
    let (id, pending) = match result {
        TargetSubmission::Applied(id) => (id, false),
        TargetSubmission::Pending(id) => (id, true),
    };
    Ok((
        StatusCode::CREATED,
        Json(KpiTargetSubmissionDto { id, pending }),
    ))
}

#[utoipa::path(operation_id="read_kpi_target_revision",get,path="/api/companies/{company_id}/kpi-target-revisions/{revision_id}",params(("company_id"=Uuid,Path),("revision_id"=Uuid,Path)),responses((status=200,body=KpiTargetApprovalDto),(status=403,body=KpiIssue),(status=404,body=KpiIssue)))]
pub(super) async fn target_approval(
    State(state): State<Arc<AuthState>>,
    Path((company, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<KpiTargetApprovalDto>, Failure> {
    let actor = actor(&state, &headers, company, false).await?;
    let row = state
        .kpi_targets()
        .target_approval(&actor, id)
        .await
        .map_err(problem)?;
    Ok(Json(KpiTargetApprovalDto {
        kpi_id: row.kpi_id,
        branch_id: row.branch_id,
        employee_id: row.employee_id,
        employee_name: row.employee_name,
        company_employee_id: row.company_employee_id,
        previous_target: row.previous_target,
        proposed_target: row.proposed_target,
        status: row.status.into(),
        eligible_stages: row.eligible_stages,
    }))
}

#[utoipa::path(operation_id="decide_kpi_target_revision",post,path="/api/companies/{company_id}/kpi-target-revisions/{revision_id}",params(("company_id"=Uuid,Path),("revision_id"=Uuid,Path)),request_body=KpiDecisionInput,responses((status=200,body=KpiTargetStatusDto),(status=403,body=KpiIssue),(status=404,body=KpiIssue),(status=409,body=KpiIssue),(status=422,body=KpiIssue)))]
pub(super) async fn decide_target(
    State(state): State<Arc<AuthState>>,
    Path((company, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<KpiDecisionInput>,
) -> Result<Json<KpiTargetStatusDto>, Failure> {
    let actor = actor(&state, &headers, company, true).await?;
    let status = state
        .kpi_targets()
        .decide_target(&actor, id, input.stage, input.decision.into())
        .await
        .map_err(problem)?;
    Ok(Json(status.into()))
}

#[derive(Serialize, ToSchema)]
struct AssignmentTargetDto {
    employee_id: Uuid,
    effective_target: Decimal,
    target_revision: i64,
    pending_revision_id: Option<Uuid>,
}

#[derive(Serialize, ToSchema)]
pub(super) struct BranchOutcomeDto {
    branch_id: Uuid,
    branch_name: String,
    status: KpiBranchStatusDto,
    assignments: Vec<AssignmentTargetDto>,
}

#[derive(Serialize, ToSchema)]
struct EmployeeKpiDto {
    employee_id: Uuid,
    id: Uuid,
    name: String,
    unit: String,
    effective_target: Decimal,
    starts_on: NaiveDate,
    ends_on: NaiveDate,
}

#[derive(Serialize, ToSchema)]
pub(super) struct EmployeeKpiPageDto {
    items: Vec<EmployeeKpiDto>,
    has_more: bool,
}

#[derive(Serialize, ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum KpiInboxRequestDto {
    Branch { kpi_id: Uuid, branch_id: Uuid },
    TargetRevision { revision_id: Uuid },
}

#[derive(Serialize, ToSchema)]
struct KpiInboxItemDto {
    request: KpiInboxRequestDto,
    name: String,
    branch_name: String,
    stages: Vec<i32>,
}

#[derive(Serialize, ToSchema)]
pub(super) struct KpiInboxPageDto {
    items: Vec<KpiInboxItemDto>,
    has_more: bool,
}

#[utoipa::path(operation_id="list_kpi_branch_outcomes",get,path="/api/companies/{company_id}/kpis/{kpi_id}/branches",params(("company_id"=Uuid,Path),("kpi_id"=Uuid,Path)),responses((status=200,body=Vec<BranchOutcomeDto>),(status=403,body=KpiIssue),(status=404,body=KpiIssue)))]
pub(super) async fn outcomes(
    State(state): State<Arc<AuthState>>,
    Path((company, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<Vec<BranchOutcomeDto>>, Failure> {
    let actor = actor(&state, &headers, company, false).await?;
    let rows = state
        .kpi_workspace()
        .branch_outcomes(&actor, id)
        .await
        .map_err(problem)?;
    Ok(Json(
        rows.into_iter()
            .map(|row| BranchOutcomeDto {
                branch_id: row.branch_id,
                branch_name: row.branch_name,
                status: row.status.into(),
                assignments: row
                    .assignments
                    .into_iter()
                    .map(|assignment| AssignmentTargetDto {
                        employee_id: assignment.employee_id,
                        effective_target: assignment.effective_target,
                        target_revision: assignment.target_revision,
                        pending_revision_id: assignment.pending_revision_id,
                    })
                    .collect(),
            })
            .collect(),
    ))
}

#[utoipa::path(operation_id="list_my_kpi_assignments",get,path="/api/companies/{company_id}/my-kpis",params(("company_id"=Uuid,Path),("offset"=Option<u32>,Query)),responses((status=200,body=EmployeeKpiPageDto),(status=403,body=KpiIssue)))]
pub(super) async fn my_assignments(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
    Query(page): Query<Paging>,
) -> Result<Json<EmployeeKpiPageDto>, Failure> {
    let actor = actor(&state, &headers, company, false).await?;
    let rows = state
        .kpi_workspace()
        .my_assignments(&actor, page.offset.unwrap_or(0))
        .await
        .map_err(problem)?;
    Ok(Json(EmployeeKpiPageDto {
        has_more: rows.len() > 50,
        items: rows
            .into_iter()
            .take(50)
            .map(|row| EmployeeKpiDto {
                employee_id: row.employee_id,
                id: row.id,
                name: row.name,
                unit: row.unit,
                effective_target: row.effective_target,
                starts_on: row.starts_on,
                ends_on: row.ends_on,
            })
            .collect(),
    }))
}

#[utoipa::path(operation_id="list_kpi_approval_inbox",get,path="/api/companies/{company_id}/kpi-approval-inbox",params(("company_id"=Uuid,Path),("offset"=Option<u32>,Query)),responses((status=200,body=KpiInboxPageDto),(status=403,body=KpiIssue)))]
pub(super) async fn approval_inbox(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
    Query(page): Query<Paging>,
) -> Result<Json<KpiInboxPageDto>, Failure> {
    let actor = actor(&state, &headers, company, false).await?;
    let rows = state
        .kpi_workspace()
        .approval_inbox(&actor, page.offset.unwrap_or(0))
        .await
        .map_err(problem)?;
    Ok(Json(KpiInboxPageDto {
        has_more: rows.len() > 50,
        items: rows
            .into_iter()
            .take(50)
            .map(|row| KpiInboxItemDto {
                request: match row.approval {
                    PendingApproval::Branch(key) => KpiInboxRequestDto::Branch {
                        kpi_id: key.kpi_id,
                        branch_id: key.branch_id,
                    },
                    PendingApproval::TargetRevision(revision_id) => {
                        KpiInboxRequestDto::TargetRevision { revision_id }
                    }
                },
                name: row.name,
                branch_name: row.branch_name,
                stages: row.stages,
            })
            .collect(),
    }))
}
