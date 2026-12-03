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

use crate::application::{
    access::CompanyContext,
    goal_assignments::BulkGoalError,
    kpis::KpiError,
    legacy_kpi_migration::{
        ImportClearedKpi, LegacyKpiScoring, LegacyKpiStatus, configure_imported_scoring,
        import_cleared, preview,
    },
};

use super::{
    AuthState,
    kpi_check_ins::KpiProgressModeDto,
    kpis::{Failure, KpiIssue, actor, problem},
    session::{company_context, internal_error, trusted_origin},
};

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
enum LegacyKpiStatusDto {
    Draft,
    Cleared,
    PendingApproval,
    Rejected,
}

#[derive(Serialize, ToSchema)]
struct LegacyKpiOverlapDto {
    goal_id: Uuid,
    title: String,
    starts_on: NaiveDate,
    ends_on: NaiveDate,
}

#[derive(Serialize, ToSchema)]
struct LegacyKpiMigrationItemDto {
    kpi_id: Uuid,
    name: String,
    employee_id: Option<Uuid>,
    employee_name: Option<String>,
    branch_id: Option<Uuid>,
    branch_name: Option<String>,
    status: LegacyKpiStatusDto,
    starts_on: NaiveDate,
    ends_on: NaiveDate,
    unit: String,
    target: Decimal,
    actual: Option<Decimal>,
    mode: KpiProgressModeDto,
    check_in_count: i64,
    pending_target_revision_id: Option<Uuid>,
    linked_goal_id: Option<Uuid>,
    overlaps: Vec<LegacyKpiOverlapDto>,
}

#[derive(Serialize, ToSchema)]
pub(super) struct LegacyKpiMigrationPreviewDto {
    items: Vec<LegacyKpiMigrationItemDto>,
    has_more: bool,
}

#[derive(Deserialize)]
pub(super) struct Paging {
    offset: Option<u32>,
}

#[utoipa::path(operation_id="preview_legacy_kpi_migration",get,path="/api/companies/{company_id}/goals/legacy-kpi-migration/preview",params(("company_id"=Uuid,Path),("offset"=Option<u32>,Query)),responses((status=200,body=LegacyKpiMigrationPreviewDto),(status=403,body=KpiIssue)))]
pub(super) async fn list(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
    Query(page): Query<Paging>,
) -> Result<Json<LegacyKpiMigrationPreviewDto>, Failure> {
    let actor = actor(&state, &headers, company, false).await?;
    let result = preview(
        state.legacy_kpi_migration(),
        &actor,
        page.offset.unwrap_or(0),
    )
    .await
    .map_err(|error| match error {
        BulkGoalError::Forbidden => problem(KpiError::Forbidden),
        BulkGoalError::Storage(error) => problem(KpiError::Storage(error)),
        unexpected => problem(KpiError::Storage(
            format!("unexpected migration preview error: {unexpected:?}").into(),
        )),
    })?;
    Ok(Json(LegacyKpiMigrationPreviewDto {
        has_more: result.has_more,
        items: result
            .items
            .into_iter()
            .map(|row| LegacyKpiMigrationItemDto {
                kpi_id: row.kpi_id,
                name: row.name,
                employee_id: row.employee_id,
                employee_name: row.employee_name,
                branch_id: row.branch_id,
                branch_name: row.branch_name,
                starts_on: row.starts_on,
                ends_on: row.ends_on,
                unit: row.unit,
                target: row.target,
                actual: row.actual,
                mode: row.mode.into(),
                check_in_count: row.check_in_count,
                pending_target_revision_id: row.pending_target_revision_id,
                linked_goal_id: row.linked_goal_id,
                status: match row.status {
                    LegacyKpiStatus::Draft => LegacyKpiStatusDto::Draft,
                    LegacyKpiStatus::Cleared => LegacyKpiStatusDto::Cleared,
                    LegacyKpiStatus::PendingApproval => LegacyKpiStatusDto::PendingApproval,
                    LegacyKpiStatus::Rejected => LegacyKpiStatusDto::Rejected,
                },
                overlaps: row
                    .overlaps
                    .into_iter()
                    .map(|goal| LegacyKpiOverlapDto {
                        goal_id: goal.goal_id,
                        title: goal.title,
                        starts_on: goal.starts_on,
                        ends_on: goal.ends_on,
                    })
                    .collect(),
            })
            .collect(),
    }))
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
enum LegacyKpiDirectionDto {
    Increase,
    Decrease,
}

#[derive(Deserialize, ToSchema)]
pub(super) struct LegacyKpiScoringDto {
    direction: LegacyKpiDirectionDto,
    baseline: Decimal,
}

impl From<LegacyKpiScoringDto> for LegacyKpiScoring {
    fn from(value: LegacyKpiScoringDto) -> Self {
        use crate::domain::goals::Direction;
        Self {
            direction: match value.direction {
                LegacyKpiDirectionDto::Increase => Direction::Increase,
                LegacyKpiDirectionDto::Decrease => Direction::Decrease,
            },
            baseline: value.baseline,
        }
    }
}

#[derive(Deserialize, ToSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
enum LegacyKpiDestinationDto {
    NewGoal {
        #[serde(default)]
        confirm_overlap: bool,
        scoring: Option<LegacyKpiScoringDto>,
    },
    ExistingGoal {
        goal_id: Uuid,
    },
}

#[derive(Deserialize, ToSchema)]
pub(super) struct ImportLegacyKpiDto {
    kpi_id: Uuid,
    employee_id: Uuid,
    destination: LegacyKpiDestinationDto,
}

#[derive(Serialize, ToSchema)]
pub(super) struct ImportedKpiDto {
    goal_id: Uuid,
    target: Decimal,
    actual: Option<Decimal>,
    check_in_count: i64,
}

#[derive(Serialize, ToSchema)]
pub(super) struct LegacyKpiMigrationIssue {
    code: &'static str,
}

type WriteFailure = (StatusCode, Json<LegacyKpiMigrationIssue>);

fn issue(status: StatusCode, code: &'static str) -> WriteFailure {
    (status, Json(LegacyKpiMigrationIssue { code }))
}

fn write_problem(error: BulkGoalError) -> WriteFailure {
    use BulkGoalError::*;
    match error {
        Forbidden => issue(StatusCode::FORBIDDEN, "access_denied"),
        NotFound => issue(StatusCode::NOT_FOUND, "not_found"),
        Conflict => issue(StatusCode::CONFLICT, "migration_conflict"),
        LegacyMigrationBlocked => issue(StatusCode::CONFLICT, "migration_blocked"),
        LegacyOverlap => issue(StatusCode::CONFLICT, "confirm_overlap"),
        LegacyHistoryConflict => issue(StatusCode::CONFLICT, "history_conflict"),
        LegacyIncompatibleGoal => issue(StatusCode::UNPROCESSABLE_ENTITY, "incompatible_goal"),
        LegacyInvalidScoring => issue(StatusCode::UNPROCESSABLE_ENTITY, "invalid_scoring"),
        LegacyInvalidCycle => issue(StatusCode::UNPROCESSABLE_ENTITY, "invalid_cycle"),
        Storage(error) => issue(internal_error(error), "storage_error"),
        unexpected => issue(internal_error(format!("{unexpected:?}")), "storage_error"),
    }
}

async fn write_actor(
    state: &AuthState,
    headers: &HeaderMap,
    company: Uuid,
) -> Result<CompanyContext, WriteFailure> {
    if !trusted_origin(headers, state) {
        return Err(issue(StatusCode::FORBIDDEN, "access_denied"));
    }
    company_context(state, headers, company)
        .await
        .map_err(|status| issue(status, "access_denied"))
}

#[utoipa::path(operation_id="import_legacy_kpi_assignment",post,
    path="/api/companies/{company_id}/goals/legacy-kpi-migration/import",
    params(("company_id"=Uuid,Path)),request_body=ImportLegacyKpiDto,
    responses((status=200,body=ImportedKpiDto),(status=401,body=LegacyKpiMigrationIssue),
        (status=403,body=LegacyKpiMigrationIssue),(status=404,body=LegacyKpiMigrationIssue),
        (status=409,body=LegacyKpiMigrationIssue),(status=422,body=LegacyKpiMigrationIssue)))]
pub(super) async fn import(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
    Json(input): Json<ImportLegacyKpiDto>,
) -> Result<Json<ImportedKpiDto>, WriteFailure> {
    let actor = write_actor(&state, &headers, company).await?;
    let (existing_goal_id, confirm_new_goal, scoring) = match input.destination {
        LegacyKpiDestinationDto::NewGoal {
            confirm_overlap,
            scoring,
        } => (None, confirm_overlap, scoring.map(Into::into)),
        LegacyKpiDestinationDto::ExistingGoal { goal_id } => (Some(goal_id), false, None),
    };
    let imported = import_cleared(
        state.legacy_kpi_migration(),
        &actor,
        ImportClearedKpi {
            kpi_id: input.kpi_id,
            employee_id: input.employee_id,
            confirm_new_goal,
            existing_goal_id,
            scoring,
        },
    )
    .await
    .map_err(write_problem)?;
    Ok(Json(ImportedKpiDto {
        goal_id: imported.goal_id,
        target: imported.target,
        actual: imported.actual,
        check_in_count: imported.check_in_count,
    }))
}

#[utoipa::path(operation_id="configure_imported_goal_scoring",put,
    path="/api/companies/{company_id}/goals/legacy-kpi-migration/{goal_id}/scoring",
    params(("company_id"=Uuid,Path),("goal_id"=Uuid,Path)),request_body=LegacyKpiScoringDto,
    responses((status=204),(status=401,body=LegacyKpiMigrationIssue),
        (status=403,body=LegacyKpiMigrationIssue),(status=404,body=LegacyKpiMigrationIssue),
        (status=409,body=LegacyKpiMigrationIssue),(status=422,body=LegacyKpiMigrationIssue)))]
pub(super) async fn configure_scoring(
    State(state): State<Arc<AuthState>>,
    Path((company, goal_id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<LegacyKpiScoringDto>,
) -> Result<StatusCode, WriteFailure> {
    let actor = write_actor(&state, &headers, company).await?;
    configure_imported_scoring(state.legacy_kpi_migration(), &actor, goal_id, input.into())
        .await
        .map_err(write_problem)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
pub(super) struct ImportedCycleDto {
    cycle_id: Uuid,
}

#[utoipa::path(operation_id="assign_imported_goal_cycle",put,
    path="/api/companies/{company_id}/goals/legacy-kpi-migration/{goal_id}/cycle",
    params(("company_id"=Uuid,Path),("goal_id"=Uuid,Path)),request_body=ImportedCycleDto,
    responses((status=204),(status=401,body=LegacyKpiMigrationIssue),
        (status=403,body=LegacyKpiMigrationIssue),(status=404,body=LegacyKpiMigrationIssue),
        (status=409,body=LegacyKpiMigrationIssue),(status=422,body=LegacyKpiMigrationIssue)))]
pub(super) async fn assign_cycle(
    State(state): State<Arc<AuthState>>,
    Path((company, goal_id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<ImportedCycleDto>,
) -> Result<StatusCode, WriteFailure> {
    let actor = write_actor(&state, &headers, company).await?;
    crate::application::legacy_kpi_migration::assign_imported_cycle(
        state.legacy_kpi_migration(),
        &actor,
        goal_id,
        input.cycle_id,
    )
    .await
    .map_err(write_problem)?;
    Ok(StatusCode::NO_CONTENT)
}
