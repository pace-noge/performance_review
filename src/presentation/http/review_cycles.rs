use crate::domain::review_period_recurrence::PeriodRepeat;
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
        review_cycles::{ReviewCyclesRepository, save_review_cycle, save_review_period},
        review_period_series::{
            ReviewPeriodSeriesRepository, create_review_period_series, preview_repeat,
        },
    },
    domain::review_cycles::{
        CycleDefaults, GoalMode, PeerNominationWindow, PeriodConfig, ReviewCycleInput,
        ReviewPeriodInput, RoleSettings, RoleTemplate, Stage, SubmissionOrder,
    },
};

use super::{
    AuthState,
    review_template_schema::{ReviewerRoleSchema, ScoreBandSchema},
    reviews::{FieldIssue, HttpError, actor, problem},
};

#[derive(Deserialize, Serialize, ToSchema)]
struct RoleTemplateDto {
    role: ReviewerRoleSchema,
    template_id: Uuid,
    version: i32,
}
#[derive(Deserialize, Serialize, ToSchema)]
struct CycleDefaultsDto {
    employees: Vec<Uuid>,
}
#[derive(Deserialize, Serialize, ToSchema)]
struct ReviewCycleInputDto {
    name: String,
    defaults: CycleDefaultsDto,
}
impl From<ReviewCycleInput> for ReviewCycleInputDto {
    fn from(cycle: ReviewCycleInput) -> Self {
        Self {
            name: cycle.name,
            defaults: CycleDefaultsDto {
                employees: cycle.defaults.employees,
            },
        }
    }
}

impl From<ReviewCycleInputDto> for ReviewCycleInput {
    fn from(cycle: ReviewCycleInputDto) -> Self {
        Self {
            name: cycle.name,
            defaults: CycleDefaults {
                employees: cycle.defaults.employees,
            },
        }
    }
}

#[derive(Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
enum SubmissionOrderDto {
    Parallel,
    InOrder,
}
#[derive(Deserialize, Serialize, ToSchema)]
struct ReviewStageDto {
    opens_on: NaiveDate,
    due_on: NaiveDate,
    roles: Vec<ReviewerRoleSchema>,
}
#[derive(Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
enum ReviewGoalModeDto {
    Off,
    Context,
    Score,
}
#[derive(Deserialize, Serialize, ToSchema)]
struct ReviewRoleSettingsDto {
    role: ReviewerRoleSchema,
    opens_on: NaiveDate,
    due_on: NaiveDate,
    goal_mode: ReviewGoalModeDto,
    goal_cycle_id: Option<Uuid>,
    goal_weight: Option<Decimal>,
    role_weight: Option<Decimal>,
}
#[derive(Deserialize, Serialize, ToSchema)]
struct PeerNominationWindowDto {
    opens_on: NaiveDate,
    closes_on: NaiveDate,
    approve_by: NaiveDate,
    min_peers: u16,
    max_peers: u16,
}
#[derive(Deserialize, Serialize, ToSchema)]
struct PeriodConfigDto {
    employees: Vec<Uuid>,
    roles: Vec<RoleTemplateDto>,
    order: SubmissionOrderDto,
    stages: Vec<ReviewStageDto>,
    role_settings: Option<Vec<ReviewRoleSettingsDto>>,
    goal_cycle_id: Option<Uuid>,
    final_legend: Option<Vec<ScoreBandSchema>>,
    peer_nomination: Option<PeerNominationWindowDto>,
}
#[derive(Deserialize, Serialize, ToSchema)]
struct ReviewPeriodInputDto {
    name: String,
    evaluation_start: NaiveDate,
    evaluation_end: NaiveDate,
    config: PeriodConfigDto,
}

#[derive(Deserialize, ToSchema)]
pub(super) struct SaveCycle {
    data: ReviewCycleInputDto,
    revision: Option<i64>,
}
#[derive(Deserialize, Serialize, ToSchema)]
struct PeriodRepeatDto {
    months: u32,
    interval_days: u32,
    name_template: String,
    lead_days: u32,
}

#[derive(Deserialize, ToSchema)]
pub(super) struct SavePeriod {
    data: ReviewPeriodInputDto,
    repeat: Option<PeriodRepeatDto>,
    revision: Option<i64>,
}
impl From<RoleTemplate> for RoleTemplateDto {
    fn from(value: RoleTemplate) -> Self {
        Self {
            role: value.role.into(),
            template_id: value.template_id,
            version: value.version,
        }
    }
}

impl From<RoleTemplateDto> for RoleTemplate {
    fn from(value: RoleTemplateDto) -> Self {
        Self {
            role: value.role.into(),
            template_id: value.template_id,
            version: value.version,
        }
    }
}

impl From<SubmissionOrder> for SubmissionOrderDto {
    fn from(value: SubmissionOrder) -> Self {
        match value {
            SubmissionOrder::Parallel => Self::Parallel,
            SubmissionOrder::InOrder => Self::InOrder,
        }
    }
}

impl From<SubmissionOrderDto> for SubmissionOrder {
    fn from(value: SubmissionOrderDto) -> Self {
        match value {
            SubmissionOrderDto::Parallel => Self::Parallel,
            SubmissionOrderDto::InOrder => Self::InOrder,
        }
    }
}

impl From<Stage> for ReviewStageDto {
    fn from(value: Stage) -> Self {
        Self {
            opens_on: value.opens_on,
            due_on: value.due_on,
            roles: value.roles.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<ReviewStageDto> for Stage {
    fn from(value: ReviewStageDto) -> Self {
        Self {
            opens_on: value.opens_on,
            due_on: value.due_on,
            roles: value.roles.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<GoalMode> for ReviewGoalModeDto {
    fn from(value: GoalMode) -> Self {
        match value {
            GoalMode::Off => Self::Off,
            GoalMode::Context => Self::Context,
            GoalMode::Score => Self::Score,
        }
    }
}

impl From<ReviewGoalModeDto> for GoalMode {
    fn from(value: ReviewGoalModeDto) -> Self {
        match value {
            ReviewGoalModeDto::Off => Self::Off,
            ReviewGoalModeDto::Context => Self::Context,
            ReviewGoalModeDto::Score => Self::Score,
        }
    }
}

impl From<RoleSettings> for ReviewRoleSettingsDto {
    fn from(value: RoleSettings) -> Self {
        Self {
            role: value.role.into(),
            opens_on: value.opens_on,
            due_on: value.due_on,
            goal_mode: value.goal_mode.into(),
            goal_cycle_id: value.goal_cycle_id,
            goal_weight: value.goal_weight,
            role_weight: value.role_weight,
        }
    }
}

impl From<ReviewRoleSettingsDto> for RoleSettings {
    fn from(value: ReviewRoleSettingsDto) -> Self {
        Self {
            role: value.role.into(),
            opens_on: value.opens_on,
            due_on: value.due_on,
            goal_mode: value.goal_mode.into(),
            goal_cycle_id: value.goal_cycle_id,
            goal_weight: value.goal_weight,
            role_weight: value.role_weight,
        }
    }
}

impl From<PeerNominationWindow> for PeerNominationWindowDto {
    fn from(value: PeerNominationWindow) -> Self {
        Self {
            opens_on: value.opens_on,
            closes_on: value.closes_on,
            approve_by: value.approve_by,
            min_peers: value.min_peers,
            max_peers: value.max_peers,
        }
    }
}

impl From<PeerNominationWindowDto> for PeerNominationWindow {
    fn from(value: PeerNominationWindowDto) -> Self {
        Self {
            opens_on: value.opens_on,
            closes_on: value.closes_on,
            approve_by: value.approve_by,
            min_peers: value.min_peers,
            max_peers: value.max_peers,
        }
    }
}

impl From<PeriodConfig> for PeriodConfigDto {
    fn from(value: PeriodConfig) -> Self {
        Self {
            employees: value.employees,
            roles: value.roles.into_iter().map(Into::into).collect(),
            order: value.order.into(),
            stages: value.stages.into_iter().map(Into::into).collect(),
            role_settings: value
                .role_settings
                .map(|rows| rows.into_iter().map(Into::into).collect()),
            goal_cycle_id: value.goal_cycle_id,
            final_legend: value
                .final_legend
                .map(|rows| rows.into_iter().map(Into::into).collect()),
            peer_nomination: value.peer_nomination.map(Into::into),
        }
    }
}

impl From<PeriodConfigDto> for PeriodConfig {
    fn from(value: PeriodConfigDto) -> Self {
        Self {
            employees: value.employees,
            roles: value.roles.into_iter().map(Into::into).collect(),
            order: value.order.into(),
            stages: value.stages.into_iter().map(Into::into).collect(),
            role_settings: value
                .role_settings
                .map(|rows| rows.into_iter().map(Into::into).collect()),
            goal_cycle_id: value.goal_cycle_id,
            final_legend: value
                .final_legend
                .map(|rows| rows.into_iter().map(Into::into).collect()),
            peer_nomination: value.peer_nomination.map(Into::into),
        }
    }
}

impl From<ReviewPeriodInput> for ReviewPeriodInputDto {
    fn from(value: ReviewPeriodInput) -> Self {
        Self {
            name: value.name,
            evaluation_start: value.evaluation_start,
            evaluation_end: value.evaluation_end,
            config: value.config.into(),
        }
    }
}

impl From<ReviewPeriodInputDto> for ReviewPeriodInput {
    fn from(value: ReviewPeriodInputDto) -> Self {
        Self {
            name: value.name,
            evaluation_start: value.evaluation_start,
            evaluation_end: value.evaluation_end,
            config: value.config.into(),
        }
    }
}

impl From<PeriodRepeat> for PeriodRepeatDto {
    fn from(value: PeriodRepeat) -> Self {
        Self {
            months: value.months,
            interval_days: value.interval_days,
            name_template: value.name_template,
            lead_days: value.lead_days,
        }
    }
}

impl From<PeriodRepeatDto> for PeriodRepeat {
    fn from(value: PeriodRepeatDto) -> Self {
        Self {
            months: value.months,
            interval_days: value.interval_days,
            name_template: value.name_template,
            lead_days: value.lead_days,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct CycleRowDto {
    id: Uuid,
    revision: i64,
    data: ReviewCycleInputDto,
}
#[derive(Serialize, ToSchema)]
pub(super) struct PeriodRowDto {
    id: Uuid,
    revision: i64,
    state: String,
    data: ReviewPeriodInputDto,
}
#[derive(Serialize, ToSchema)]
pub(super) struct CycleRows {
    items: Vec<CycleRowDto>,
    has_more: bool,
}
#[derive(Serialize, ToSchema)]
pub(super) struct PeriodRows {
    items: Vec<PeriodRowDto>,
    has_more: bool,
}
#[derive(Serialize, ToSchema)]
struct EmployeeOption {
    id: Uuid,
    name: String,
}
#[derive(Serialize, ToSchema)]
struct TemplateOption {
    id: Uuid,
    version: i32,
    name: String,
}
#[derive(Serialize, ToSchema)]
pub(super) struct CycleOptionsDto {
    employees: Vec<EmployeeOption>,
    templates: Vec<TemplateOption>,
    goal_cycles: Vec<EmployeeOption>,
}
#[derive(Serialize, ToSchema)]
pub(super) struct SavedReviewId {
    id: Uuid,
}
#[derive(Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in=Query)]
pub(super) struct Offset {
    offset: Option<u32>,
}

fn expected(revision: Option<i64>) -> Result<i64, HttpError> {
    revision
        .filter(|revision| *revision > 0)
        .ok_or((StatusCode::BAD_REQUEST, Json(vec![])))
}

#[utoipa::path(operation_id="list_review_cycles",get,path="/api/companies/{company_id}/review-cycles",params(("company_id"=Uuid,Path),Offset),responses((status=200,body=CycleRows)))]
pub(super) async fn list(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
    Query(query): Query<Offset>,
) -> Result<Json<CycleRows>, HttpError> {
    let actor = actor(&state, &headers, company, false).await?;
    let rows = state
        .review_drafts()
        .review_cycles(&actor, query.offset.unwrap_or(0))
        .await
        .map_err(problem)?;
    Ok(Json(CycleRows {
        has_more: rows.len() > 50,
        items: rows
            .into_iter()
            .take(50)
            .map(|r| CycleRowDto {
                id: r.id,
                revision: r.revision,
                data: r.data.into(),
            })
            .collect(),
    }))
}

#[utoipa::path(operation_id="get_review_cycle_options",get,path="/api/companies/{company_id}/review-cycles/options",params(("company_id"=Uuid,Path)),responses((status=200,body=CycleOptionsDto)))]
pub(super) async fn options(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<CycleOptionsDto>, HttpError> {
    let actor = actor(&state, &headers, company, false).await?;
    let data = state
        .review_drafts()
        .review_cycle_options(&actor)
        .await
        .map_err(problem)?;
    Ok(Json(CycleOptionsDto {
        goal_cycles: data
            .goal_cycles
            .into_iter()
            .map(|(id, name)| EmployeeOption { id, name })
            .collect(),
        employees: data
            .employees
            .into_iter()
            .map(|(id, name)| EmployeeOption { id, name })
            .collect(),
        templates: data
            .templates
            .into_iter()
            .map(|(id, version, name)| TemplateOption { id, version, name })
            .collect(),
    }))
}

#[utoipa::path(operation_id="create_review_cycle",post,path="/api/companies/{company_id}/review-cycles",params(("company_id"=Uuid,Path)),request_body=SaveCycle,responses((status=201,body=SavedReviewId),(status=409),(status=422,body=Vec<FieldIssue>)))]
pub(super) async fn create(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
    Json(input): Json<SaveCycle>,
) -> Result<(StatusCode, Json<SavedReviewId>), HttpError> {
    let actor = actor(&state, &headers, company, true).await?;
    let id = save_review_cycle(state.review_drafts(), &actor, None, input.data.into())
        .await
        .map_err(problem)?;
    Ok((StatusCode::CREATED, Json(SavedReviewId { id })))
}

#[utoipa::path(operation_id="update_review_cycle",put,path="/api/companies/{company_id}/review-cycles/{cycle_id}",params(("company_id"=Uuid,Path),("cycle_id"=Uuid,Path)),request_body=SaveCycle,responses((status=204),(status=409),(status=422,body=Vec<FieldIssue>)))]
pub(super) async fn save(
    State(state): State<Arc<AuthState>>,
    Path((company, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<SaveCycle>,
) -> Result<StatusCode, HttpError> {
    let actor = actor(&state, &headers, company, true).await?;
    save_review_cycle(
        state.review_drafts(),
        &actor,
        Some((id, expected(input.revision)?)),
        input.data.into(),
    )
    .await
    .map_err(problem)?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(operation_id="list_review_periods",get,path="/api/companies/{company_id}/review-cycles/{cycle_id}/periods",params(("company_id"=Uuid,Path),("cycle_id"=Uuid,Path),Offset),responses((status=200,body=PeriodRows)))]
pub(super) async fn periods(
    State(state): State<Arc<AuthState>>,
    Path((company, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Query(query): Query<Offset>,
) -> Result<Json<PeriodRows>, HttpError> {
    let actor = actor(&state, &headers, company, false).await?;
    let rows = state
        .review_drafts()
        .review_periods(&actor, id, query.offset.unwrap_or(0))
        .await
        .map_err(problem)?;
    Ok(Json(PeriodRows {
        has_more: rows.len() > 50,
        items: rows
            .into_iter()
            .take(50)
            .map(|r| PeriodRowDto {
                id: r.id,
                revision: r.revision,
                state: r.state,
                data: r.data.into(),
            })
            .collect(),
    }))
}

#[utoipa::path(operation_id="create_review_period",post,path="/api/companies/{company_id}/review-cycles/{cycle_id}/periods",params(("company_id"=Uuid,Path),("cycle_id"=Uuid,Path)),request_body=SavePeriod,responses((status=201,body=SavedReviewId),(status=409),(status=422,body=Vec<FieldIssue>)))]
pub(super) async fn create_period(
    State(state): State<Arc<AuthState>>,
    Path((company, cycle)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<SavePeriod>,
) -> Result<(StatusCode, Json<SavedReviewId>), HttpError> {
    let actor = actor(&state, &headers, company, true).await?;
    let id = match input.repeat {
        Some(repeat) => {
            create_review_period_series(
                state.review_series(),
                &actor,
                cycle,
                input.data.into(),
                repeat.into(),
            )
            .await
        }
        None => {
            save_review_period(
                state.review_drafts(),
                &actor,
                cycle,
                None,
                input.data.into(),
            )
            .await
        }
    }
    .map_err(problem)?;
    Ok((StatusCode::CREATED, Json(SavedReviewId { id })))
}

#[utoipa::path(operation_id="update_review_period",put,path="/api/companies/{company_id}/review-cycles/{cycle_id}/periods/{period_id}",params(("company_id"=Uuid,Path),("cycle_id"=Uuid,Path),("period_id"=Uuid,Path)),request_body=SavePeriod,responses((status=204),(status=409),(status=422,body=Vec<FieldIssue>)))]
pub(super) async fn save_period(
    State(state): State<Arc<AuthState>>,
    Path((company, cycle, id)): Path<(Uuid, Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<SavePeriod>,
) -> Result<StatusCode, HttpError> {
    let actor = actor(&state, &headers, company, true).await?;
    save_review_period(
        state.review_drafts(),
        &actor,
        cycle,
        Some((id, expected(input.revision)?)),
        input.data.into(),
    )
    .await
    .map_err(problem)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize, ToSchema)]
pub(super) struct ReviewPeriodPreviewDto {
    period: ReviewPeriodInputDto,
    generate_on: NaiveDate,
}
#[derive(Serialize, ToSchema)]
pub(super) struct ReviewPeriodSeriesDto {
    id: Uuid,
    repeat: PeriodRepeatDto,
    next_generation: NaiveDate,
    paused: bool,
    error: Option<String>,
}
#[derive(Deserialize, ToSchema)]
pub(super) struct ReviewSeriesChange {
    name_template: String,
    paused: bool,
}

#[utoipa::path(operation_id="preview_review_period_repeat",post,path="/api/companies/{company_id}/review-cycles/repeat-preview",params(("company_id"=Uuid,Path)),request_body=SavePeriod,responses((status=200,body=Vec<ReviewPeriodPreviewDto>),(status=422,body=Vec<FieldIssue>)))]
pub(super) async fn repeat_preview(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
    Json(input): Json<SavePeriod>,
) -> Result<Json<Vec<ReviewPeriodPreviewDto>>, HttpError> {
    actor(&state, &headers, company, true).await?;
    let rows = preview_repeat(&input.data.into(), input.repeat.map(Into::into)).map_err(problem)?;
    Ok(Json(
        rows.into_iter()
            .map(|row| ReviewPeriodPreviewDto {
                period: row.period.into(),
                generate_on: row.generate_on,
            })
            .collect(),
    ))
}

#[utoipa::path(operation_id="list_review_period_series",get,path="/api/companies/{company_id}/review-cycles/{cycle_id}/period-series",params(("company_id"=Uuid,Path),("cycle_id"=Uuid,Path)),responses((status=200,body=Vec<ReviewPeriodSeriesDto>)))]
pub(super) async fn series(
    State(state): State<Arc<AuthState>>,
    Path((company, cycle)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<Vec<ReviewPeriodSeriesDto>>, HttpError> {
    let actor = actor(&state, &headers, company, false).await?;
    let rows = state
        .review_series()
        .review_period_series(&actor, cycle)
        .await
        .map_err(problem)?;
    Ok(Json(
        rows.into_iter()
            .map(|row| ReviewPeriodSeriesDto {
                id: row.id,
                repeat: row.repeat.into(),
                next_generation: row.next_generation,
                paused: row.paused,
                error: row.error,
            })
            .collect(),
    ))
}

#[utoipa::path(operation_id="update_review_period_series",put,path="/api/companies/{company_id}/review-cycles/{cycle_id}/period-series/{series_id}",params(("company_id"=Uuid,Path),("cycle_id"=Uuid,Path),("series_id"=Uuid,Path)),request_body=ReviewSeriesChange,responses((status=204),(status=422,body=Vec<FieldIssue>)))]
pub(super) async fn update_series(
    State(state): State<Arc<AuthState>>,
    Path((company, cycle, series)): Path<(Uuid, Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<ReviewSeriesChange>,
) -> Result<StatusCode, HttpError> {
    let actor = actor(&state, &headers, company, true).await?;
    state
        .review_series()
        .update_review_period_series(&actor, cycle, series, input.name_template, input.paused)
        .await
        .map_err(problem)?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod wire_tests {
    use serde_json::{Value, json};

    use super::{
        PeriodRepeat, PeriodRepeatDto, PeriodRowDto, ReviewPeriodInput, ReviewPeriodInputDto,
        SavePeriod, Uuid,
    };

    #[test]
    fn cycle_draft_preserves_default_employee_ids_and_revision() {
        use super::{CycleRowDto, ReviewCycleInput, SaveCycle};

        for employees in [vec![], vec![Uuid::from_u128(2), Uuid::from_u128(1)]] {
            let fixture = json!({
                "data": {"name": "Annual review", "defaults": {"employees": employees}},
                "revision": 4
            });
            let input: SaveCycle = serde_json::from_value(fixture.clone()).unwrap();
            let cycle: ReviewCycleInput = input.data.into();
            assert_eq!(cycle.defaults.employees, employees);
            let output = serde_json::to_value(CycleRowDto {
                id: Uuid::nil(),
                revision: input.revision.unwrap(),
                data: cycle.into(),
            })
            .unwrap();
            assert_eq!(output["data"], fixture["data"]);
            assert_eq!(output["revision"], fixture["revision"]);
        }
    }

    #[test]
    fn period_dtos_preserve_scoring_nomination_and_repeat_configuration() {
        let fixture = json!({
            "data": {
                "name": "January", "evaluation_start": "2026-01-01", "evaluation_end": "2026-01-31",
                "config": {
                    "employees": [Uuid::nil()],
                    "roles": [{"role": "peer", "template_id": Uuid::from_u128(1), "version": 2}],
                    "order": "parallel",
                    "stages": [],
                    "role_settings": [{
                        "role": "peer", "opens_on": "2026-02-01", "due_on": "2026-02-10",
                        "goal_mode": "score", "goal_cycle_id": Uuid::from_u128(2),
                        "goal_weight": "25.00", "role_weight": "100.00"
                    }],
                    "goal_cycle_id": null,
                    "final_legend": [{"minimum": "75.50", "label": "Meets", "description": "", "color": "teal"}],
                    "peer_nomination": {
                        "opens_on": "2026-01-25", "closes_on": "2026-01-28",
                        "approve_by": "2026-01-31", "min_peers": 1, "max_peers": 3
                    }
                }
            },
            "repeat": {"months": 1, "interval_days": 0, "name_template": "{month}", "lead_days": 1}
        });
        let input: SavePeriod = serde_json::from_value(fixture.clone()).unwrap();
        let period = ReviewPeriodInputDto::from(ReviewPeriodInput::from(input.data));
        let repeat = PeriodRepeatDto::from(PeriodRepeat::from(input.repeat.unwrap()));

        assert_eq!(serde_json::to_value(period).unwrap(), fixture["data"]);
        assert_eq!(serde_json::to_value(repeat).unwrap(), fixture["repeat"]);
    }

    #[test]
    fn period_wire_format_keeps_order_tags_dates_and_nullable_legacy_fields() {
        let input: SavePeriod = serde_json::from_value(json!({
            "data": {
                "name": "January", "evaluation_start": "2026-01-01", "evaluation_end": "2026-01-31",
                "config": {
                    "employees": [Uuid::nil()],
                    "roles": [{"role": "manager", "template_id": Uuid::from_u128(1), "version": 1}],
                    "order": "in_order",
                    "stages": [{"opens_on": "2026-02-01", "due_on": "2026-02-10", "roles": ["manager"]}]
                }
            },
            "repeat": null
        }))
        .unwrap();
        assert!(input.repeat.is_none());
        assert!(input.revision.is_none());
        let output = serde_json::to_value(PeriodRowDto {
            id: Uuid::from_u128(2),
            revision: 4,
            state: "draft".into(),
            data: ReviewPeriodInput::from(input.data).into(),
        })
        .unwrap();
        let config = &output["data"]["config"];
        assert_eq!(output["data"]["evaluation_start"], "2026-01-01");
        assert_eq!(config["order"], "in_order");
        assert_eq!(config["roles"][0]["role"], "manager");
        assert_eq!(config["stages"][0]["opens_on"], "2026-02-01");
        for field in [
            "role_settings",
            "goal_cycle_id",
            "final_legend",
            "peer_nomination",
        ] {
            assert_eq!(config.get(field), Some(&Value::Null), "field {field}");
        }
    }
}
