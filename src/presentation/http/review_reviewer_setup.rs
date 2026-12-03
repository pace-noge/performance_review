use super::{
    AuthState,
    review_template_schema::ReviewerRoleSchema,
    reviews::{HttpError, actor, problem},
    session::{company_context, trusted_origin},
};
use crate::application::{access::CompanyContext, review_reviewer_setup::*, reviews::ReviewError};
use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Serialize, ToSchema)]
pub(super) struct ReviewChoiceDto {
    reviewer_id: Uuid,
    name: String,
    required: bool,
    status: String,
    available: bool,
}
impl From<ReviewChoice> for ReviewChoiceDto {
    fn from(value: ReviewChoice) -> Self {
        Self {
            reviewer_id: value.reviewer_id,
            name: value.name,
            required: value.required,
            status: value.status,
            available: value.available,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct PreviewRoleDto {
    role: &'static str,
    template: Option<String>,
    version: i32,
    opens_on: Option<NaiveDate>,
    due_on: Option<NaiveDate>,
    reviewers: Vec<ReviewChoiceDto>,
    needs_reviewers: bool,
    goals_eligible: Option<i64>,
    goals_needing_closeout: Option<i64>,
    goals_excluded: Option<i64>,
    score_input_missing: bool,
}
impl From<PreviewRole> for PreviewRoleDto {
    fn from(value: PreviewRole) -> Self {
        Self {
            role: value.role,
            template: value.template,
            version: value.version,
            opens_on: value.opens_on,
            due_on: value.due_on,
            reviewers: value.reviewers.into_iter().map(Into::into).collect(),
            needs_reviewers: value.needs_reviewers,
            goals_eligible: value.goals_eligible,
            goals_needing_closeout: value.goals_needing_closeout,
            goals_excluded: value.goals_excluded,
            score_input_missing: value.score_input_missing,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct PreviewEmployeeDto {
    id: Uuid,
    name: String,
    active: bool,
    available: bool,
    roles: Vec<PreviewRoleDto>,
}
impl From<PreviewEmployee> for PreviewEmployeeDto {
    fn from(value: PreviewEmployee) -> Self {
        Self {
            id: value.id,
            name: value.name,
            active: value.active,
            available: value.available,
            roles: value.roles.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct LaunchPreviewDto {
    employees: Vec<PreviewEmployeeDto>,
    blockers: Vec<&'static str>,
    has_more: bool,
}
impl From<LaunchPreview> for LaunchPreviewDto {
    fn from(value: LaunchPreview) -> Self {
        Self {
            employees: value.employees.into_iter().map(Into::into).collect(),
            blockers: value.blockers,
            has_more: value.has_more,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct NominationTaskDto {
    period_id: Uuid,
    period: String,
    opens_on: NaiveDate,
    closes_on: NaiveDate,
    min_peers: u16,
    max_peers: u16,
    can_edit: bool,
    choices: Vec<ReviewChoiceDto>,
}
impl From<NominationTask> for NominationTaskDto {
    fn from(value: NominationTask) -> Self {
        Self {
            period_id: value.period_id,
            period: value.period,
            opens_on: value.opens_on,
            closes_on: value.closes_on,
            min_peers: value.min_peers,
            max_peers: value.max_peers,
            can_edit: value.can_edit,
            choices: value.choices.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Deserialize)]
pub(super) struct PreviewQuery {
    offset: Option<u32>,
}
#[derive(Deserialize)]
pub(super) struct CandidateQuery {
    q: Option<String>,
}
#[derive(Serialize, ToSchema)]
pub(super) struct CandidateDto {
    id: Uuid,
    name: String,
}
#[derive(Deserialize, ToSchema)]
pub(super) struct ReviewerPickDto {
    id: Uuid,
    required: bool,
}
#[derive(Deserialize, ToSchema)]
pub(super) struct AssignReviewersDto {
    role: ReviewerRoleSchema,
    reviewers: Vec<ReviewerPickDto>,
}
#[derive(Deserialize, ToSchema)]
pub(super) struct PeerNominationsDto {
    peers: Vec<Uuid>,
}
#[derive(Deserialize, ToSchema)]
pub(super) struct NominationDecisionDto {
    approve: bool,
}

async fn employee_actor(
    state: &AuthState,
    headers: &HeaderMap,
    company: Uuid,
    mutation: bool,
) -> Result<CompanyContext, HttpError> {
    if mutation && !trusted_origin(headers, state) {
        return Err(problem(ReviewError::Forbidden));
    }
    company_context(state, headers, company)
        .await
        .map_err(|status| (status, Json(vec![])))
}

#[utoipa::path(get, path = "/api/companies/{company_id}/review-periods/{period_id}/launch-preview",
    params(("company_id" = Uuid, Path), ("period_id" = Uuid, Path), ("offset" = Option<u32>, Query)),
    responses((status = 200, body = LaunchPreviewDto)))]
pub(super) async fn preview(
    State(state): State<Arc<AuthState>>,
    headers: HeaderMap,
    Path((company, period)): Path<(Uuid, Uuid)>,
    Query(query): Query<PreviewQuery>,
) -> Result<Json<LaunchPreviewDto>, HttpError> {
    let actor = actor(&state, &headers, company, false).await?;
    let preview = state
        .reviewer_setup()
        .launch_preview(&actor, period, query.offset.unwrap_or(0))
        .await
        .map_err(problem)?;
    Ok(Json(preview.into()))
}

#[utoipa::path(put, path = "/api/companies/{company_id}/review-periods/{period_id}/reviewers/{employee_id}",
    params(("company_id" = Uuid, Path), ("period_id" = Uuid, Path), ("employee_id" = Uuid, Path)),
    request_body = AssignReviewersDto, responses((status = 204)))]
pub(super) async fn assign(
    State(state): State<Arc<AuthState>>,
    headers: HeaderMap,
    Path((company, period, employee)): Path<(Uuid, Uuid, Uuid)>,
    Json(input): Json<AssignReviewersDto>,
) -> Result<StatusCode, HttpError> {
    let actor = actor(&state, &headers, company, true).await?;
    let picks = input
        .reviewers
        .into_iter()
        .map(|pick| ReviewerPick {
            id: pick.id,
            required: pick.required,
        })
        .collect();
    assign_reviewers(
        state.reviewer_setup(),
        &actor,
        period,
        employee,
        input.role.into(),
        picks,
    )
    .await
    .map_err(problem)?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(get, path = "/api/companies/{company_id}/review-peer-nominations",
    params(("company_id" = Uuid, Path)), responses((status = 200, body = Vec<NominationTaskDto>)))]
pub(super) async fn tasks(
    State(state): State<Arc<AuthState>>,
    headers: HeaderMap,
    Path(company): Path<Uuid>,
) -> Result<Json<Vec<NominationTaskDto>>, HttpError> {
    let actor = employee_actor(&state, &headers, company, false).await?;
    let tasks = state
        .reviewer_setup()
        .nomination_tasks(&actor)
        .await
        .map_err(problem)?;
    Ok(Json(tasks.into_iter().map(Into::into).collect()))
}

#[utoipa::path(get, path = "/api/companies/{company_id}/review-periods/{period_id}/peer-candidates",
    params(("company_id" = Uuid, Path), ("period_id" = Uuid, Path), ("q" = Option<String>, Query)),
    responses((status = 200, body = Vec<CandidateDto>)))]
pub(super) async fn candidates(
    State(state): State<Arc<AuthState>>,
    headers: HeaderMap,
    Path((company, period)): Path<(Uuid, Uuid)>,
    Query(query): Query<CandidateQuery>,
) -> Result<Json<Vec<CandidateDto>>, HttpError> {
    let actor = employee_actor(&state, &headers, company, false).await?;
    let candidates = state
        .reviewer_setup()
        .nomination_candidates(&actor, period, query.q.unwrap_or_default())
        .await
        .map_err(problem)?;
    Ok(Json(
        candidates
            .into_iter()
            .map(|(id, name)| CandidateDto { id, name })
            .collect(),
    ))
}

#[utoipa::path(put, path = "/api/companies/{company_id}/review-periods/{period_id}/peer-nominations",
    params(("company_id" = Uuid, Path), ("period_id" = Uuid, Path)),
    request_body = PeerNominationsDto, responses((status = 204)))]
pub(super) async fn submit(
    State(state): State<Arc<AuthState>>,
    headers: HeaderMap,
    Path((company, period)): Path<(Uuid, Uuid)>,
    Json(input): Json<PeerNominationsDto>,
) -> Result<StatusCode, HttpError> {
    let actor = employee_actor(&state, &headers, company, true).await?;
    state
        .reviewer_setup()
        .submit_nominations(&actor, period, input.peers)
        .await
        .map_err(problem)?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(put, path = "/api/companies/{company_id}/review-periods/{period_id}/peer-nominations/{employee_id}/{peer_id}",
    params(("company_id" = Uuid, Path), ("period_id" = Uuid, Path), ("employee_id" = Uuid, Path), ("peer_id" = Uuid, Path)),
    request_body = NominationDecisionDto, responses((status = 204)))]
pub(super) async fn decide(
    State(state): State<Arc<AuthState>>,
    headers: HeaderMap,
    Path((company, period, employee, peer)): Path<(Uuid, Uuid, Uuid, Uuid)>,
    Json(input): Json<NominationDecisionDto>,
) -> Result<StatusCode, HttpError> {
    let actor = employee_actor(&state, &headers, company, true).await?;
    state
        .reviewer_setup()
        .decide_nomination(&actor, period, employee, peer, input.approve)
        .await
        .map_err(problem)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize, ToSchema)]
pub(super) struct PendingNominationDto {
    period_id: Uuid,
    period: String,
    employee_id: Uuid,
    employee: String,
    peer_id: Uuid,
    peer: String,
    approve_by: NaiveDate,
}

#[utoipa::path(get, path = "/api/companies/{company_id}/review-peer-nomination-approvals",
    params(("company_id" = Uuid, Path), ("offset" = Option<u32>, Query)), responses((status = 200, body = Vec<PendingNominationDto>)))]
pub(super) async fn pending(
    State(state): State<Arc<AuthState>>,
    headers: HeaderMap,
    Path(company): Path<Uuid>,
    Query(query): Query<PreviewQuery>,
) -> Result<Json<Vec<PendingNominationDto>>, HttpError> {
    let actor = employee_actor(&state, &headers, company, false).await?;
    let tasks = state
        .reviewer_setup()
        .pending_nominations(&actor, query.offset.unwrap_or(0))
        .await
        .map_err(problem)?;
    Ok(Json(
        tasks
            .into_iter()
            .map(|task| PendingNominationDto {
                period_id: task.period_id,
                period: task.period,
                employee_id: task.employee_id,
                employee: task.employee,
                peer_id: task.peer_id,
                peer: task.peer,
                approve_by: task.approve_by,
            })
            .collect(),
    ))
}
