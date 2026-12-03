use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::application::{
    goal_reports::{
        GoalReportFilter, GoalReportOutput, GoalReportReader, GoalReportRow, WorkbookOptions,
        export_workbook,
    },
    goals::GoalWriteError,
};

use super::{AuthState, session::company_context};

#[derive(Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub(super) struct GoalReportQuery {
    cycle: Option<String>,
    goal_type: Option<String>,
    owner: Option<String>,
    category: Option<String>,
    branch: Option<String>,
    status: Option<String>,
    starts_from: Option<NaiveDate>,
    ends_through: Option<NaiveDate>,
    offset: Option<u32>,
    include_results: Option<bool>,
    include_notes: Option<bool>,
}

impl GoalReportQuery {
    fn filter(&self) -> Result<GoalReportFilter, StatusCode> {
        let text = |s: &Option<String>| {
            s.as_ref()
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty())
        };
        let (cycle, no_cycle) = match self.cycle.as_deref() {
            None => (None, false),
            Some("none") => (None, true),
            Some(id) => (
                Some(id.parse().map_err(|_| StatusCode::BAD_REQUEST)?),
                false,
            ),
        };
        if matches!(self.starts_from.zip(self.ends_through), Some((start, end)) if start > end) {
            return Err(StatusCode::BAD_REQUEST);
        }
        Ok(GoalReportFilter {
            cycle,
            no_cycle,
            goal_type: text(&self.goal_type),
            owner: text(&self.owner),
            category: text(&self.category),
            branch: text(&self.branch),
            status: text(&self.status),
            starts_from: self.starts_from,
            ends_through: self.ends_through,
            offset: self.offset.unwrap_or(0),
        })
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct GoalReportDto {
    as_of: NaiveDate,
    total: i64,
    has_more: bool,
    counts: Vec<ReportCountDto>,
    rows: Vec<ReportRowDto>,
}

#[derive(Serialize, ToSchema)]
struct ReportCountDto {
    key: String,
    count: i64,
}

#[derive(Serialize, ToSchema)]
struct ReportRowDto {
    id: Uuid,
    title: String,
    goal_type: String,
    owner: String,
    branch: Option<String>,
    cycle: Option<String>,
    category: Option<String>,
    subcategory: Option<String>,
    parent: Option<String>,
    starts_on: NaiveDate,
    ends_on: NaiveDate,
    progress: Option<String>,
    expected: Option<String>,
    lifecycle: String,
    health: Option<String>,
    health_source: Option<String>,
    check_in_at: Option<DateTime<Utc>>,
    outcome: Option<String>,
}

impl From<GoalReportRow> for ReportRowDto {
    fn from(row: GoalReportRow) -> Self {
        Self {
            id: row.id,
            title: row.title,
            goal_type: row.goal_type,
            owner: row.owner,
            branch: row.branch,
            cycle: row.cycle,
            category: row.category,
            subcategory: row.subcategory,
            parent: row.parent,
            starts_on: row.starts_on,
            ends_on: row.ends_on,
            progress: row.progress.map(|value| value.normalize().to_string()),
            expected: row.expected.map(|value| value.normalize().to_string()),
            lifecycle: row.lifecycle,
            health: row.health,
            health_source: row.health_source,
            check_in_at: row.check_in_at,
            outcome: row.outcome,
        }
    }
}

#[utoipa::path(get,path="/api/companies/{company_id}/goals/report",
    params(("company_id"=Uuid,Path),GoalReportQuery),responses((status=200,body=GoalReportDto),(status=403)))]
pub(super) async fn report(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
    Query(query): Query<GoalReportQuery>,
) -> Result<Json<GoalReportDto>, StatusCode> {
    let actor = company_context(&state, &headers, company).await?;
    let filter = query.filter()?;
    let report = state
        .goal_reports()
        .goal_report(&actor, &filter, GoalReportOutput::Page)
        .await
        .map_err(error_status)?;
    let has_more = i64::from(filter.offset) + (report.rows.len() as i64) < report.total;
    Ok(Json(GoalReportDto {
        as_of: report.as_of,
        total: report.total,
        has_more,
        counts: report
            .counts
            .into_iter()
            .map(|(key, count)| ReportCountDto { key, count })
            .collect(),
        rows: report.rows.into_iter().map(Into::into).collect(),
    }))
}

#[utoipa::path(get,path="/api/companies/{company_id}/goals/report.xlsx",
    params(("company_id"=Uuid,Path),GoalReportQuery),
    responses((status=200,description="Goals report workbook",content_type="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"),(status=403),(status=422)))]
pub(super) async fn export(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
    Query(query): Query<GoalReportQuery>,
) -> Result<Response, StatusCode> {
    let actor = company_context(&state, &headers, company).await?;
    let filter = query.filter()?;
    let workbook = export_workbook(
        state.goal_reports(),
        state.goal_workbook(),
        &actor,
        filter,
        WorkbookOptions {
            include_results: query.include_results.unwrap_or(false),
            include_notes: query.include_notes.unwrap_or(false),
        },
    )
    .await
    .map_err(error_status)?;
    let filename = format!("attachment; filename=\"goals-{}.xlsx\"", workbook.as_of);
    Ok((
        [
            (
                header::CONTENT_TYPE,
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet".to_owned(),
            ),
            (header::CONTENT_DISPOSITION, filename),
            (header::CACHE_CONTROL, "private, no-store".into()),
        ],
        workbook.content,
    )
        .into_response())
}

fn error_status(error: GoalWriteError) -> StatusCode {
    match error {
        GoalWriteError::Forbidden => StatusCode::FORBIDDEN,
        GoalWriteError::Invalid => StatusCode::UNPROCESSABLE_ENTITY,
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    }
}
