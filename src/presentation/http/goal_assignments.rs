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
        goal_assignments::{self, BranchStatus, BulkGoalError, DraftVersion},
    },
    domain::{
        goal_assignments::{BulkGoalDraft, BulkGoalIssue, Recipient},
        goals::GoalPeriod,
    },
};

use super::{
    AuthState,
    goals::{GoalAlignmentDto, MeasurementDto},
    session::{company_context, internal_error, trusted_origin},
};

#[derive(Deserialize, Serialize, ToSchema)]
struct BulkRecipientDto {
    employee_id: Uuid,
    target_override: Option<String>,
    reviewer_override_id: Option<Uuid>,
    /// Omit to use the assignee, or send an empty list to grant nobody access.
    updater_ids: Option<Vec<Uuid>>,
}

#[derive(Deserialize, Serialize, ToSchema)]
pub(super) struct BulkDraftDto {
    alignment: Option<GoalAlignmentDto>,
    cycle_id: Option<Uuid>,
    title: String,
    description: String,
    starts_on: NaiveDate,
    ends_on: NaiveDate,
    measurement: MeasurementDto,
    reviewer_id: Option<Uuid>,
    recipients: Vec<BulkRecipientDto>,
}

impl TryFrom<BulkDraftDto> for BulkGoalDraft {
    type Error = BulkGoalError;

    fn try_from(input: BulkDraftDto) -> Result<Self, Self::Error> {
        let recipients = input
            .recipients
            .into_iter()
            .map(|row| {
                let target_override = row
                    .target_override
                    .as_deref()
                    .map(Decimal::from_str_exact)
                    .transpose()
                    .map_err(|_| {
                        BulkGoalError::Invalid(BulkGoalIssue::InvalidTarget(row.employee_id))
                    })?;
                Ok(Recipient {
                    employee_id: row.employee_id,
                    target_override,
                    reviewer_override_id: row.reviewer_override_id,
                    updater_ids: row.updater_ids,
                })
            })
            .collect::<Result<_, BulkGoalError>>()?;
        Ok(Self {
            alignment: input.alignment.map(|link| crate::domain::goals::Alignment {
                parent_goal_id: link.parent_goal_id,
                parent_result_id: link.parent_result_id,
            }),
            cycle_id: input.cycle_id,
            title: input.title,
            description: input.description,
            period: GoalPeriod {
                start: input.starts_on,
                end: input.ends_on,
            },
            measurement: input
                .measurement
                .try_into()
                .map_err(|_| BulkGoalError::Invalid(BulkGoalIssue::InvalidMeasurement))?,
            reviewer_id: input.reviewer_id,
            recipients,
        })
    }
}

impl From<BulkGoalDraft> for BulkDraftDto {
    fn from(draft: BulkGoalDraft) -> Self {
        Self {
            alignment: draft.alignment.map(|link| GoalAlignmentDto {
                parent_goal_id: link.parent_goal_id,
                parent_result_id: link.parent_result_id,
            }),
            cycle_id: draft.cycle_id,
            title: draft.title,
            description: draft.description,
            starts_on: draft.period.start,
            ends_on: draft.period.end,
            measurement: draft.measurement.into(),
            reviewer_id: draft.reviewer_id,
            recipients: draft
                .recipients
                .into_iter()
                .map(|row| BulkRecipientDto {
                    employee_id: row.employee_id,
                    target_override: row
                        .target_override
                        .map(|value| value.normalize().to_string()),
                    reviewer_override_id: row.reviewer_override_id,
                    updater_ids: row.updater_ids,
                })
                .collect(),
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct BulkDraftVersionDto {
    id: Uuid,
    revision: String,
}

impl From<DraftVersion> for BulkDraftVersionDto {
    fn from(version: DraftVersion) -> Self {
        Self {
            id: version.id,
            revision: version.revision.to_string(),
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct BulkDraftDetailDto {
    version: BulkDraftVersionDto,
    submitted: bool,
    draft: BulkDraftDto,
}

#[derive(Deserialize, ToSchema)]
pub(super) struct BulkDraftUpdateDto {
    expected_revision: String,
    draft: BulkDraftDto,
}

#[derive(Deserialize, ToSchema)]
pub(super) struct BulkSubmitDto {
    expected_revision: String,
}

#[derive(Serialize, ToSchema)]
pub(super) struct BulkBranchSubmissionDto {
    branch_id: Uuid,
    requires_approval: bool,
    goal_ids: Vec<Uuid>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
enum BulkBranchStatusDto {
    Pending,
    Active,
    Rejected,
}

#[derive(Serialize, ToSchema)]
pub(super) struct BulkRecipientOutcomeDto {
    employee_id: Uuid,
    branch_id: Uuid,
    branch_name: String,
    status: BulkBranchStatusDto,
    goal_id: Option<Uuid>,
    goal_version: Option<String>,
    effective_target: String,
    pending_target_revision_id: Option<Uuid>,
}

#[derive(Serialize, ToSchema)]
pub(super) struct BulkAssignmentProblem {
    code: &'static str,
    employee_id: Option<Uuid>,
    branch_id: Option<Uuid>,
    stage: Option<i32>,
    selector: Option<i32>,
}

type Failure = (StatusCode, Json<BulkAssignmentProblem>);

fn issue(status: StatusCode, code: &'static str) -> Failure {
    (
        status,
        Json(BulkAssignmentProblem {
            code,
            employee_id: None,
            branch_id: None,
            stage: None,
            selector: None,
        }),
    )
}

fn problem(error: BulkGoalError) -> Failure {
    use StatusCode as S;
    match error {
        BulkGoalError::Forbidden => issue(S::FORBIDDEN, "access_denied"),
        BulkGoalError::NotFound => issue(S::NOT_FOUND, "not_found"),
        BulkGoalError::Conflict => issue(S::CONFLICT, "assignment_conflict"),
        BulkGoalError::Storage(error) => issue(internal_error(error), "storage_error"),
        BulkGoalError::Invalid(value) => {
            let (code, employee) = match value {
                BulkGoalIssue::InvalidTitle => ("invalid_title", None),
                BulkGoalIssue::InvalidDescription => ("invalid_description", None),
                BulkGoalIssue::InvalidPeriod => ("invalid_period", None),
                BulkGoalIssue::InvalidMeasurement => ("invalid_measurement", None),
                BulkGoalIssue::InvalidTarget(id) => ("invalid_target", Some(id)),
                BulkGoalIssue::DuplicateRecipient(id) => ("duplicate_recipient", Some(id)),
                BulkGoalIssue::DuplicateUpdater(id) => ("duplicate_updater", Some(id)),
            };
            let mut result = issue(S::UNPROCESSABLE_ENTITY, code);
            result.1.employee_id = employee;
            result
        }
        BulkGoalError::MissingBranch(employee) => {
            let mut result = issue(S::UNPROCESSABLE_ENTITY, "missing_branch");
            result.1.employee_id = Some(employee);
            result
        }
        BulkGoalError::InvalidApprovalRoute {
            branch,
            stage,
            selector,
        } => {
            let mut result = issue(S::UNPROCESSABLE_ENTITY, "invalid_approval_route");
            result.1.branch_id = Some(branch);
            result.1.stage = stage;
            result.1.selector = selector;
            result
        }
        BulkGoalError::InvalidAlignment => issue(S::UNPROCESSABLE_ENTITY, "invalid_alignment"),
        BulkGoalError::InvalidCycle => issue(S::UNPROCESSABLE_ENTITY, "invalid_cycle"),
        BulkGoalError::InvalidEmployee => issue(S::UNPROCESSABLE_ENTITY, "invalid_employee"),
        BulkGoalError::InvalidReviewer => issue(S::UNPROCESSABLE_ENTITY, "invalid_reviewer"),
        BulkGoalError::NoRecipients => issue(S::UNPROCESSABLE_ENTITY, "no_recipients"),
        BulkGoalError::StageRequired => issue(S::UNPROCESSABLE_ENTITY, "stage_required"),
        BulkGoalError::OutsidePeriod => issue(S::UNPROCESSABLE_ENTITY, "outside_period"),
        other => issue(internal_error(format!("{other:?}")), "storage_error"),
    }
}

async fn actor(
    state: &AuthState,
    headers: &HeaderMap,
    company: Uuid,
    write: bool,
) -> Result<CompanyContext, Failure> {
    if write && !trusted_origin(headers, state) {
        return Err(issue(StatusCode::FORBIDDEN, "access_denied"));
    }
    company_context(state, headers, company)
        .await
        .map_err(|status| issue(status, "access_denied"))
}

fn version(id: Uuid, revision: &str) -> Result<DraftVersion, Failure> {
    let revision = revision
        .parse::<i64>()
        .ok()
        .filter(|value| *value > 0)
        .ok_or_else(|| issue(StatusCode::UNPROCESSABLE_ENTITY, "invalid_revision"))?;
    Ok(DraftVersion { id, revision })
}

#[utoipa::path(operation_id="create_bulk_goal_draft",post,path="/api/companies/{company_id}/goals/assignments",
    params(("company_id"=Uuid,Path)),request_body=BulkDraftDto,
    responses((status=201,body=BulkDraftVersionDto),(status=403,body=BulkAssignmentProblem),(status=422,body=BulkAssignmentProblem)))]
pub(super) async fn create(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
    Json(input): Json<BulkDraftDto>,
) -> Result<(StatusCode, Json<BulkDraftVersionDto>), Failure> {
    let actor = actor(&state, &headers, company, true).await?;
    let result = goal_assignments::save_draft(
        state.goal_assignments(),
        &actor,
        None,
        input.try_into().map_err(problem)?,
    )
    .await
    .map_err(problem)?;
    Ok((StatusCode::CREATED, Json(result.into())))
}

#[utoipa::path(operation_id="get_bulk_goal_draft",get,path="/api/companies/{company_id}/goals/assignments/{batch_id}",
    params(("company_id"=Uuid,Path),("batch_id"=Uuid,Path)),
    responses((status=200,body=BulkDraftDetailDto),(status=403,body=BulkAssignmentProblem),(status=404,body=BulkAssignmentProblem)))]
pub(super) async fn detail(
    State(state): State<Arc<AuthState>>,
    Path((company, batch)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<BulkDraftDetailDto>, Failure> {
    let actor = actor(&state, &headers, company, false).await?;
    let row = goal_assignments::read_draft(state.goal_assignments(), &actor, batch)
        .await
        .map_err(problem)?;
    Ok(Json(BulkDraftDetailDto {
        version: row.version.into(),
        draft: row.draft.into(),
        submitted: row.submitted,
    }))
}

#[utoipa::path(operation_id="update_bulk_goal_draft",put,path="/api/companies/{company_id}/goals/assignments/{batch_id}",
    params(("company_id"=Uuid,Path),("batch_id"=Uuid,Path)),request_body=BulkDraftUpdateDto,
    responses((status=200,body=BulkDraftVersionDto),(status=403,body=BulkAssignmentProblem),(status=404,body=BulkAssignmentProblem),
        (status=409,body=BulkAssignmentProblem),(status=422,body=BulkAssignmentProblem)))]
pub(super) async fn update(
    State(state): State<Arc<AuthState>>,
    Path((company, batch)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<BulkDraftUpdateDto>,
) -> Result<Json<BulkDraftVersionDto>, Failure> {
    let actor = actor(&state, &headers, company, true).await?;
    let version = version(batch, &input.expected_revision)?;
    let result = goal_assignments::save_draft(
        state.goal_assignments(),
        &actor,
        Some(version),
        input.draft.try_into().map_err(problem)?,
    )
    .await
    .map_err(problem)?;
    Ok(Json(result.into()))
}

#[utoipa::path(operation_id="submit_bulk_goal_draft",post,path="/api/companies/{company_id}/goals/assignments/{batch_id}/submit",
    params(("company_id"=Uuid,Path),("batch_id"=Uuid,Path)),request_body=BulkSubmitDto,
    responses((status=200,body=Vec<BulkBranchSubmissionDto>),(status=403,body=BulkAssignmentProblem),(status=404,body=BulkAssignmentProblem),
        (status=409,body=BulkAssignmentProblem),(status=422,body=BulkAssignmentProblem)))]
pub(super) async fn submit(
    State(state): State<Arc<AuthState>>,
    Path((company, batch)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<BulkSubmitDto>,
) -> Result<Json<Vec<BulkBranchSubmissionDto>>, Failure> {
    let actor = actor(&state, &headers, company, true).await?;
    let version = version(batch, &input.expected_revision)?;
    let result = goal_assignments::submit_draft(state.goal_assignments(), &actor, version)
        .await
        .map_err(problem)?;
    Ok(Json(
        result
            .into_iter()
            .map(|row| BulkBranchSubmissionDto {
                branch_id: row.branch_id,
                requires_approval: row.requires_approval,
                goal_ids: row.goal_ids,
            })
            .collect(),
    ))
}

#[utoipa::path(operation_id="list_bulk_goal_outcomes",get,path="/api/companies/{company_id}/goals/assignments/{batch_id}/outcomes",
    params(("company_id"=Uuid,Path),("batch_id"=Uuid,Path)),
    responses((status=200,body=Vec<BulkRecipientOutcomeDto>),(status=403,body=BulkAssignmentProblem),(status=404,body=BulkAssignmentProblem)))]
pub(super) async fn outcomes(
    State(state): State<Arc<AuthState>>,
    Path((company, batch)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<Vec<BulkRecipientOutcomeDto>>, Failure> {
    let actor = actor(&state, &headers, company, false).await?;
    let rows = goal_assignments::read_outcomes(state.goal_assignments(), &actor, batch)
        .await
        .map_err(problem)?;
    Ok(Json(
        rows.into_iter()
            .map(|row| BulkRecipientOutcomeDto {
                employee_id: row.employee_id,
                branch_id: row.branch_id,
                branch_name: row.branch_name,
                status: match row.status {
                    BranchStatus::Pending => BulkBranchStatusDto::Pending,
                    BranchStatus::Active => BulkBranchStatusDto::Active,
                    BranchStatus::Rejected => BulkBranchStatusDto::Rejected,
                },
                goal_id: row.goal_id,
                goal_version: row.goal_version.map(|version| version.to_string()),
                effective_target: row.effective_target.normalize().to_string(),
                pending_target_revision_id: row.pending_target_revision_id,
            })
            .collect(),
    ))
}

#[derive(Deserialize)]
pub(super) struct BatchPageQuery {
    offset: Option<u32>,
}

#[derive(Serialize, ToSchema)]
struct BulkBatchSummaryDto {
    version: BulkDraftVersionDto,
    title: String,
    starts_on: NaiveDate,
    ends_on: NaiveDate,
    submitted: bool,
    recipient_count: i64,
}

#[derive(Serialize, ToSchema)]
pub(super) struct BulkBatchPageDto {
    items: Vec<BulkBatchSummaryDto>,
    has_more: bool,
}

#[utoipa::path(operation_id="list_bulk_goal_batches",get,path="/api/companies/{company_id}/goals/assignments",
    params(("company_id"=Uuid,Path),("offset"=Option<u32>,Query)),
    responses((status=200,body=BulkBatchPageDto),(status=403,body=BulkAssignmentProblem),
        (status=404,body=BulkAssignmentProblem)))]
pub(super) async fn list(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
    Query(query): Query<BatchPageQuery>,
) -> Result<Json<BulkBatchPageDto>, Failure> {
    let actor = actor(&state, &headers, company, false).await?;
    let page =
        goal_assignments::list_batches(state.goal_assignments(), &actor, query.offset.unwrap_or(0))
            .await
            .map_err(problem)?;
    Ok(Json(BulkBatchPageDto {
        has_more: page.has_more,
        items: page
            .items
            .into_iter()
            .map(|row| BulkBatchSummaryDto {
                version: row.version.into(),
                title: row.title,
                starts_on: row.period.start,
                ends_on: row.period.end,
                submitted: row.submitted,
                recipient_count: row.recipient_count,
            })
            .collect(),
    }))
}

#[derive(Serialize, ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum BulkInboxRequestDto {
    Branch,
    Target {
        revision_id: Uuid,
        employee_id: Uuid,
        employee_name: String,
        previous_target: String,
        proposed_target: String,
    },
}

#[derive(Serialize, ToSchema)]
struct BulkInboxItemDto {
    request: BulkInboxRequestDto,
    batch_id: Uuid,
    branch_id: Uuid,
    title: String,
    branch_name: String,
    stages: Vec<i32>,
}

#[derive(Serialize, ToSchema)]
pub(super) struct BulkInboxPageDto {
    items: Vec<BulkInboxItemDto>,
    has_more: bool,
}

#[utoipa::path(operation_id="list_bulk_goal_approval_inbox",get,path="/api/companies/{company_id}/goals/assignment-approvals",
    params(("company_id"=Uuid,Path),("offset"=Option<u32>,Query)),
    responses((status=200,body=BulkInboxPageDto),(status=403,body=BulkAssignmentProblem)))]
pub(super) async fn inbox(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
    Query(page): Query<BatchPageQuery>,
) -> Result<Json<BulkInboxPageDto>, Failure> {
    use goal_assignments::{BulkApprovalRequest, BulkGoalInboxRepository};

    let actor = actor(&state, &headers, company, false).await?;
    let rows = state
        .goal_assignments()
        .approval_inbox(&actor, page.offset.unwrap_or(0))
        .await
        .map_err(problem)?;
    Ok(Json(BulkInboxPageDto {
        has_more: rows.len() > 50,
        items: rows
            .into_iter()
            .take(50)
            .map(|row| BulkInboxItemDto {
                request: match row.request {
                    BulkApprovalRequest::Branch(_) => BulkInboxRequestDto::Branch,
                    BulkApprovalRequest::Target {
                        revision_id,
                        employee_id,
                        employee_name,
                        previous,
                        proposed,
                    } => BulkInboxRequestDto::Target {
                        revision_id,
                        employee_id,
                        employee_name,
                        previous_target: previous.normalize().to_string(),
                        proposed_target: proposed.normalize().to_string(),
                    },
                },
                batch_id: row.batch_id,
                branch_id: row.branch_id,
                title: row.title,
                branch_name: row.branch_name,
                stages: row.stages,
            })
            .collect(),
    }))
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
enum BulkVoteDto {
    Approve,
    Reject,
}

#[derive(Deserialize, ToSchema)]
pub(super) struct BulkDecisionInput {
    stage: Option<i32>,
    decision: BulkVoteDto,
}

impl From<BulkVoteDto> for crate::application::approvals::Decision {
    fn from(value: BulkVoteDto) -> Self {
        match value {
            BulkVoteDto::Approve => Self::Approve,
            BulkVoteDto::Reject => Self::Reject,
        }
    }
}

#[derive(Serialize, ToSchema)]
#[serde(tag = "status", rename_all = "snake_case")]
pub(super) enum BulkDecisionDto {
    Pending,
    Active { goal_ids: Vec<Uuid> },
    Applied,
    Rejected,
}

#[utoipa::path(operation_id="decide_bulk_goal_branch",post,path="/api/companies/{company_id}/goals/assignments/{batch_id}/branches/{branch_id}/decision",
    params(("company_id"=Uuid,Path),("batch_id"=Uuid,Path),("branch_id"=Uuid,Path)),request_body=BulkDecisionInput,
    responses((status=200,body=BulkDecisionDto),(status=403,body=BulkAssignmentProblem),(status=404,body=BulkAssignmentProblem),
        (status=409,body=BulkAssignmentProblem),(status=422,body=BulkAssignmentProblem)))]
pub(super) async fn decide_branch(
    State(state): State<Arc<AuthState>>,
    Path((company, batch_id, branch_id)): Path<(Uuid, Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<BulkDecisionInput>,
) -> Result<Json<BulkDecisionDto>, Failure> {
    use goal_assignments::{BranchDecision, BranchRequest, BulkGoalDecisionRepository};

    let actor = actor(&state, &headers, company, true).await?;
    let result = state
        .goal_assignments()
        .decide(
            &actor,
            BranchRequest {
                batch_id,
                branch_id,
            },
            input.stage,
            input.decision.into(),
        )
        .await
        .map_err(problem)?;
    Ok(Json(match result {
        BranchDecision::Pending => BulkDecisionDto::Pending,
        BranchDecision::Active(goal_ids) => BulkDecisionDto::Active { goal_ids },
        BranchDecision::Rejected => BulkDecisionDto::Rejected,
    }))
}

#[utoipa::path(operation_id="decide_bulk_goal_target",post,path="/api/companies/{company_id}/goals/assignment-target-revisions/{revision_id}/decision",
    params(("company_id"=Uuid,Path),("revision_id"=Uuid,Path)),request_body=BulkDecisionInput,
    responses((status=200,body=BulkDecisionDto),(status=403,body=BulkAssignmentProblem),(status=404,body=BulkAssignmentProblem),
        (status=409,body=BulkAssignmentProblem),(status=422,body=BulkAssignmentProblem)))]
pub(super) async fn decide_target(
    State(state): State<Arc<AuthState>>,
    Path((company, revision)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<BulkDecisionInput>,
) -> Result<Json<BulkDecisionDto>, Failure> {
    use goal_assignments::{BulkGoalTargetRepository, TargetDecision};

    let actor = actor(&state, &headers, company, true).await?;
    let result = state
        .goal_assignment_targets()
        .decide_target(&actor, revision, input.stage, input.decision.into())
        .await
        .map_err(problem)?;
    Ok(Json(match result {
        TargetDecision::Pending => BulkDecisionDto::Pending,
        TargetDecision::Applied => BulkDecisionDto::Applied,
        TargetDecision::Rejected => BulkDecisionDto::Rejected,
    }))
}

#[derive(Serialize, ToSchema)]
struct BulkBranchApprovalRecipientDto {
    employee_id: Uuid,
    employee_name: String,
    company_employee_id: String,
    target: String,
}

#[derive(Serialize, ToSchema)]
pub(super) struct BulkBranchApprovalDto {
    title: String,
    description: String,
    starts_on: NaiveDate,
    ends_on: NaiveDate,
    measurement: MeasurementDto,
    recipients: Vec<BulkBranchApprovalRecipientDto>,
}

#[utoipa::path(operation_id="get_bulk_goal_branch_approval",get,
    path="/api/companies/{company_id}/goals/assignments/{batch_id}/branches/{branch_id}/approval",
    params(("company_id"=Uuid,Path),("batch_id"=Uuid,Path),("branch_id"=Uuid,Path)),
    responses((status=200,body=BulkBranchApprovalDto),(status=403,body=BulkAssignmentProblem),(status=404,body=BulkAssignmentProblem)))]
pub(super) async fn branch_approval(
    State(state): State<Arc<AuthState>>,
    Path((company, batch_id, branch_id)): Path<(Uuid, Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<BulkBranchApprovalDto>, Failure> {
    use goal_assignments::{BranchRequest, BulkGoalBranchApprovalReader};
    let actor = actor(&state, &headers, company, false).await?;
    let row = state
        .goal_assignments()
        .branch_approval(
            &actor,
            BranchRequest {
                batch_id,
                branch_id,
            },
        )
        .await
        .map_err(problem)?;
    Ok(Json(BulkBranchApprovalDto {
        title: row.title,
        description: row.description,
        starts_on: row.period.start,
        ends_on: row.period.end,
        measurement: row.measurement.into(),
        recipients: row
            .recipients
            .into_iter()
            .map(|recipient| BulkBranchApprovalRecipientDto {
                employee_id: recipient.employee_id,
                employee_name: recipient.employee_name,
                company_employee_id: recipient.company_employee_id,
                target: recipient.target.normalize().to_string(),
            })
            .collect(),
    }))
}

#[derive(Deserialize, ToSchema)]
pub(super) struct BulkTargetInput {
    expected_version: String,
    /// A null value restores the batch's shared target.
    target_override: Option<String>,
}

#[derive(Serialize, ToSchema)]
#[serde(tag = "status", rename_all = "snake_case")]
pub(super) enum BulkTargetSubmissionDto {
    Applied { revision_id: Uuid },
    Pending { revision_id: Uuid },
}

#[utoipa::path(operation_id="propose_bulk_goal_target",post,
    path="/api/companies/{company_id}/goals/assignments/{batch_id}/recipients/{employee_id}/target",
    params(("company_id"=Uuid,Path),("batch_id"=Uuid,Path),("employee_id"=Uuid,Path)),request_body=BulkTargetInput,
    responses((status=200,body=BulkTargetSubmissionDto),(status=202,body=BulkTargetSubmissionDto),
        (status=403,body=BulkAssignmentProblem),(status=404,body=BulkAssignmentProblem),
        (status=409,body=BulkAssignmentProblem),(status=422,body=BulkAssignmentProblem)))]
pub(super) async fn propose_target(
    State(state): State<Arc<AuthState>>,
    Path((company, batch_id, employee_id)): Path<(Uuid, Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<BulkTargetInput>,
) -> Result<(StatusCode, Json<BulkTargetSubmissionDto>), Failure> {
    use goal_assignments::{TargetChange, TargetSubmission};
    let actor = actor(&state, &headers, company, true).await?;
    let expected_version = version(batch_id, &input.expected_version)?.revision;
    let target_override = input
        .target_override
        .as_deref()
        .map(Decimal::from_str_exact)
        .transpose()
        .map_err(|_| {
            problem(BulkGoalError::Invalid(BulkGoalIssue::InvalidTarget(
                employee_id,
            )))
        })?;
    let result = goal_assignments::propose_target(
        state.goal_assignment_targets(),
        &actor,
        TargetChange {
            batch_id,
            employee_id,
            expected_version,
            target_override,
        },
    )
    .await
    .map_err(problem)?;
    Ok(match result {
        TargetSubmission::Applied(revision_id) => (
            StatusCode::OK,
            Json(BulkTargetSubmissionDto::Applied { revision_id }),
        ),
        TargetSubmission::Pending(revision_id) => (
            StatusCode::ACCEPTED,
            Json(BulkTargetSubmissionDto::Pending { revision_id }),
        ),
    })
}

#[derive(Deserialize, ToSchema)]
pub(super) struct BulkCycleInput {
    cycle_id: Uuid,
}

#[utoipa::path(operation_id="assign_bulk_goal_cycle",put,
    path="/api/companies/{company_id}/goals/assignments/{batch_id}/recipients/{employee_id}/cycle",
    params(("company_id"=Uuid,Path),("batch_id"=Uuid,Path),("employee_id"=Uuid,Path)),request_body=BulkCycleInput,
    responses((status=204),(status=403,body=BulkAssignmentProblem),(status=404,body=BulkAssignmentProblem),
        (status=409,body=BulkAssignmentProblem),(status=422,body=BulkAssignmentProblem)))]
pub(super) async fn assign_cycle(
    State(state): State<Arc<AuthState>>,
    Path((company, batch, employee)): Path<(Uuid, Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<BulkCycleInput>,
) -> Result<StatusCode, Failure> {
    let actor = actor(&state, &headers, company, true).await?;
    goal_assignments::assign_bulk_cycle(
        state.goal_assignments(),
        &actor,
        batch,
        employee,
        input.cycle_id,
    )
    .await
    .map_err(problem)?;
    Ok(StatusCode::NO_CONTENT)
}
