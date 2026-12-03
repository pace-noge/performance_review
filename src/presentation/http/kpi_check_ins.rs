use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
};
use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    application::kpi_check_ins::{
        AssignmentKey, CheckInInput, KpiCheckInRepository, KpiUpdaterRepository, record,
    },
    domain::kpi_check_ins::ProgressMode,
};

use super::{
    AuthState,
    kpi_reviewers::KpiReviewerOptionDto,
    kpis::{Failure, KpiIssue, actor, problem},
};

#[derive(Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(super) enum KpiProgressModeDto {
    LatestValue,
    Accumulate,
}

impl From<ProgressMode> for KpiProgressModeDto {
    fn from(mode: ProgressMode) -> Self {
        match mode {
            ProgressMode::LatestValue => Self::LatestValue,
            ProgressMode::Accumulate => Self::Accumulate,
        }
    }
}
impl From<KpiProgressModeDto> for ProgressMode {
    fn from(mode: KpiProgressModeDto) -> Self {
        match mode {
            KpiProgressModeDto::LatestValue => Self::LatestValue,
            KpiProgressModeDto::Accumulate => Self::Accumulate,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct KpiUpdaterConfigurationDto {
    revision: i64,
    updater_ids: Vec<Uuid>,
    candidates: Vec<KpiReviewerOptionDto>,
}

#[derive(Deserialize, ToSchema)]
pub(super) struct KpiUpdaterChangeDto {
    revision: i64,
    updater_ids: Vec<Uuid>,
}

#[derive(Deserialize, ToSchema)]
pub(super) struct KpiCheckInInputDto {
    actual: Decimal,
    effective_on: NaiveDate,
    note: Option<String>,
    evidence_url: Option<String>,
}

#[derive(Serialize, ToSchema)]
struct KpiCheckInEntryDto {
    id: i64,
    author: KpiReviewerOptionDto,
    actual: Decimal,
    effective_on: NaiveDate,
    recorded_at: DateTime<Utc>,
    target_revision: i64,
    target: Decimal,
    note: Option<String>,
    evidence_url: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub(super) struct KpiCheckInHistoryDto {
    linked_goal_id: Option<Uuid>,
    name: String,
    unit: String,
    mode: KpiProgressModeDto,
    starts_on: NaiveDate,
    ends_on: NaiveDate,
    today: NaiveDate,
    target: Decimal,
    current_actual: Option<Decimal>,
    can_submit: bool,
    entries: Vec<KpiCheckInEntryDto>,
    has_more: bool,
}

#[derive(Serialize, ToSchema)]
struct KpiUpdatableAssignmentDto {
    kpi_id: Uuid,
    name: String,
    employee: KpiReviewerOptionDto,
}
#[derive(Serialize, ToSchema)]
pub(super) struct KpiUpdaterWorkPageDto {
    items: Vec<KpiUpdatableAssignmentDto>,
    has_more: bool,
}
#[derive(Deserialize)]
pub(super) struct Paging {
    offset: Option<u32>,
}

#[utoipa::path(operation_id="get_kpi_progress_updaters",get,path="/api/companies/{company_id}/kpis/{kpi_id}/employees/{employee_id}/updaters",params(("company_id"=Uuid,Path),("kpi_id"=Uuid,Path),("employee_id"=Uuid,Path)),responses((status=200,body=KpiUpdaterConfigurationDto),(status=403,body=KpiIssue),(status=404,body=KpiIssue)))]
pub(super) async fn updaters(
    State(state): State<Arc<AuthState>>,
    Path((company, kpi_id, employee_id)): Path<(Uuid, Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<KpiUpdaterConfigurationDto>, Failure> {
    let actor = actor(&state, &headers, company, false).await?;
    let row = state
        .kpi_check_ins()
        .updaters(
            &actor,
            AssignmentKey {
                kpi_id,
                employee_id,
            },
        )
        .await
        .map_err(problem)?;
    Ok(Json(KpiUpdaterConfigurationDto {
        revision: row.revision,
        updater_ids: row.updater_ids,
        candidates: row.candidates.into_iter().map(Into::into).collect(),
    }))
}

#[utoipa::path(operation_id="replace_kpi_progress_updaters",put,path="/api/companies/{company_id}/kpis/{kpi_id}/employees/{employee_id}/updaters",params(("company_id"=Uuid,Path),("kpi_id"=Uuid,Path),("employee_id"=Uuid,Path)),request_body=KpiUpdaterChangeDto,responses((status=204),(status=403,body=KpiIssue),(status=404,body=KpiIssue),(status=409,body=KpiIssue),(status=422,body=KpiIssue)))]
pub(super) async fn replace(
    State(state): State<Arc<AuthState>>,
    Path((company, kpi_id, employee_id)): Path<(Uuid, Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<KpiUpdaterChangeDto>,
) -> Result<StatusCode, Failure> {
    let actor = actor(&state, &headers, company, true).await?;
    state
        .kpi_check_ins()
        .replace_updaters(
            &actor,
            AssignmentKey {
                kpi_id,
                employee_id,
            },
            input.revision,
            input.updater_ids,
        )
        .await
        .map_err(problem)?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(operation_id="get_kpi_check_in_history",get,path="/api/companies/{company_id}/kpis/{kpi_id}/employees/{employee_id}/check-ins",params(("company_id"=Uuid,Path),("kpi_id"=Uuid,Path),("employee_id"=Uuid,Path),("offset"=Option<u32>,Query)),responses((status=200,body=KpiCheckInHistoryDto),(status=403,body=KpiIssue),(status=404,body=KpiIssue)))]
pub(super) async fn history(
    State(state): State<Arc<AuthState>>,
    Path((company, kpi_id, employee_id)): Path<(Uuid, Uuid, Uuid)>,
    headers: HeaderMap,
    Query(page): Query<Paging>,
) -> Result<Json<KpiCheckInHistoryDto>, Failure> {
    let actor = actor(&state, &headers, company, false).await?;
    let row = state
        .kpi_check_ins()
        .history(
            &actor,
            AssignmentKey {
                kpi_id,
                employee_id,
            },
            page.offset.unwrap_or(0),
        )
        .await
        .map_err(problem)?;
    Ok(Json(KpiCheckInHistoryDto {
        linked_goal_id: row.linked_goal_id,
        name: row.name,
        unit: row.unit,
        mode: row.mode.into(),
        starts_on: row.starts_on,
        ends_on: row.ends_on,
        today: row.today,
        target: row.target,
        current_actual: row.current_actual,
        can_submit: row.can_submit,
        has_more: row.entries.len() > 50,
        entries: row
            .entries
            .into_iter()
            .take(50)
            .map(|entry| KpiCheckInEntryDto {
                id: entry.id,
                author: entry.author.into(),
                actual: entry.actual,
                effective_on: entry.effective_on,
                recorded_at: entry.recorded_at,
                target_revision: entry.target_revision,
                target: entry.target,
                note: entry.note,
                evidence_url: entry.evidence_url,
            })
            .collect(),
    }))
}

#[utoipa::path(operation_id="record_kpi_check_in",post,path="/api/companies/{company_id}/kpis/{kpi_id}/employees/{employee_id}/check-ins",params(("company_id"=Uuid,Path),("kpi_id"=Uuid,Path),("employee_id"=Uuid,Path)),request_body=KpiCheckInInputDto,responses((status=204),(status=403,body=KpiIssue),(status=404,body=KpiIssue),(status=422,body=KpiIssue)))]
pub(super) async fn append(
    State(state): State<Arc<AuthState>>,
    Path((company, kpi_id, employee_id)): Path<(Uuid, Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<KpiCheckInInputDto>,
) -> Result<StatusCode, Failure> {
    let actor = actor(&state, &headers, company, true).await?;
    record(
        state.kpi_check_ins(),
        &actor,
        AssignmentKey {
            kpi_id,
            employee_id,
        },
        CheckInInput {
            actual: input.actual,
            effective_on: input.effective_on,
            note: input.note,
            evidence_url: input.evidence_url,
        },
    )
    .await
    .map_err(problem)?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(operation_id="list_my_kpi_progress_assignments",get,path="/api/companies/{company_id}/kpi-progress-updates",params(("company_id"=Uuid,Path),("offset"=Option<u32>,Query)),responses((status=200,body=KpiUpdaterWorkPageDto),(status=403,body=KpiIssue)))]
pub(super) async fn updatable(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
    Query(page): Query<Paging>,
) -> Result<Json<KpiUpdaterWorkPageDto>, Failure> {
    let actor = actor(&state, &headers, company, false).await?;
    let rows = state
        .kpi_check_ins()
        .updatable(&actor, page.offset.unwrap_or(0))
        .await
        .map_err(problem)?;
    Ok(Json(KpiUpdaterWorkPageDto {
        has_more: rows.len() > 50,
        items: rows
            .into_iter()
            .take(50)
            .map(|row| KpiUpdatableAssignmentDto {
                kpi_id: row.key.kpi_id,
                name: row.name,
                employee: row.employee.into(),
            })
            .collect(),
    }))
}
