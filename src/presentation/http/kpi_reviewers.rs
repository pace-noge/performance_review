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

use crate::application::kpi_reviewers::{
    self, KpiReviewerRepository, ReviewerChange, ReviewerOption,
};

use super::{
    AuthState,
    kpis::{Failure, KpiIssue, actor, problem},
};

#[derive(Serialize, ToSchema)]
pub(super) struct KpiReviewerOptionDto {
    id: Uuid,
    name: String,
    company_employee_id: String,
}

impl From<ReviewerOption> for KpiReviewerOptionDto {
    fn from(value: ReviewerOption) -> Self {
        Self {
            id: value.id,
            name: value.name,
            company_employee_id: value.company_employee_id,
        }
    }
}

#[derive(Serialize, ToSchema)]
struct KpiReviewerAssignmentDto {
    employee: KpiReviewerOptionDto,
    override_id: Option<Uuid>,
}

#[derive(Serialize, ToSchema)]
pub(super) struct KpiReviewerConfigurationDto {
    revision: i64,
    shared_reviewer_id: Option<Uuid>,
    assignments: Vec<KpiReviewerAssignmentDto>,
    candidates: Vec<KpiReviewerOptionDto>,
}

#[derive(Deserialize, ToSchema)]
struct KpiReviewerOverrideDto {
    employee_id: Uuid,
    reviewer_id: Uuid,
}

#[derive(Deserialize, ToSchema)]
pub(super) struct KpiReviewerChangeDto {
    revision: i64,
    shared_reviewer_id: Option<Uuid>,
    overrides: Vec<KpiReviewerOverrideDto>,
}

#[derive(Serialize, ToSchema)]
struct KpiReviewItemDto {
    kpi_id: Uuid,
    name: String,
    employee: KpiReviewerOptionDto,
    effective_target: Decimal,
    unit: String,
    starts_on: NaiveDate,
    ends_on: NaiveDate,
}

#[derive(Serialize, ToSchema)]
pub(super) struct KpiReviewPageDto {
    items: Vec<KpiReviewItemDto>,
    has_more: bool,
}

#[derive(Deserialize)]
pub(super) struct KpiReviewPaging {
    offset: Option<u32>,
}

#[utoipa::path(operation_id="get_kpi_reviewers",get,path="/api/companies/{company_id}/kpis/{kpi_id}/reviewers",params(("company_id"=Uuid,Path),("kpi_id"=Uuid,Path)),responses((status=200,body=KpiReviewerConfigurationDto),(status=403,body=KpiIssue),(status=404,body=KpiIssue)))]
pub(super) async fn get(
    State(state): State<Arc<AuthState>>,
    Path((company, kpi)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<KpiReviewerConfigurationDto>, Failure> {
    let actor = actor(&state, &headers, company, false).await?;
    let result = kpi_reviewers::configuration(state.kpi_reviewers(), &actor, kpi)
        .await
        .map_err(problem)?;
    Ok(Json(KpiReviewerConfigurationDto {
        revision: result.revision,
        shared_reviewer_id: result.shared_reviewer_id,
        assignments: result
            .assignments
            .into_iter()
            .map(|row| KpiReviewerAssignmentDto {
                employee: row.employee.into(),
                override_id: row.override_id,
            })
            .collect(),
        candidates: result.candidates.into_iter().map(Into::into).collect(),
    }))
}

#[utoipa::path(operation_id="update_kpi_reviewers",put,path="/api/companies/{company_id}/kpis/{kpi_id}/reviewers",params(("company_id"=Uuid,Path),("kpi_id"=Uuid,Path)),request_body=KpiReviewerChangeDto,responses((status=204),(status=403,body=KpiIssue),(status=404,body=KpiIssue),(status=409,body=KpiIssue),(status=422,body=KpiIssue)))]
pub(super) async fn update(
    State(state): State<Arc<AuthState>>,
    Path((company, kpi)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<KpiReviewerChangeDto>,
) -> Result<StatusCode, Failure> {
    let actor = actor(&state, &headers, company, true).await?;
    kpi_reviewers::save(
        state.kpi_reviewers(),
        &actor,
        kpi,
        ReviewerChange {
            revision: input.revision,
            shared_reviewer_id: input.shared_reviewer_id,
            overrides: input
                .overrides
                .into_iter()
                .map(|row| (row.employee_id, row.reviewer_id))
                .collect(),
        },
    )
    .await
    .map_err(problem)?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(operation_id="list_my_kpi_reviews",get,path="/api/companies/{company_id}/my-kpi-reviews",params(("company_id"=Uuid,Path),("offset"=Option<u32>,Query)),responses((status=200,body=KpiReviewPageDto),(status=403,body=KpiIssue)))]
pub(super) async fn assigned(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
    Query(page): Query<KpiReviewPaging>,
) -> Result<Json<KpiReviewPageDto>, Failure> {
    let actor = actor(&state, &headers, company, false).await?;
    let rows = state
        .kpi_reviewers()
        .assigned(&actor, page.offset.unwrap_or(0))
        .await
        .map_err(problem)?;
    Ok(Json(KpiReviewPageDto {
        has_more: rows.len() > 50,
        items: rows
            .into_iter()
            .take(50)
            .map(|row| KpiReviewItemDto {
                kpi_id: row.kpi_id,
                name: row.name,
                employee: row.employee.into(),
                effective_target: row.effective_target,
                unit: row.unit,
                starts_on: row.starts_on,
                ends_on: row.ends_on,
            })
            .collect(),
    }))
}
