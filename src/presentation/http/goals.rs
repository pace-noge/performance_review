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
        approvals::{
            ApprovalRequestReader, BatchProgressSubmission, Decision, DecisionOutcome,
            GoalRequestChange, ProgressSubmission, SubmissionOutcome, decide_goal_creation_stage,
            submit_goal_creation, submit_goal_edit, submit_goal_progress,
            submit_goal_progress_batch,
        },
        goal_cycle_series::GoalCycleSeriesRepository,
        goals::{
            Alignment, GoalCategory, GoalClassification, GoalDefinition, GoalEdit, GoalListFilter,
            GoalOutcome, GoalReadRepository, GoalResultEdit, GoalWriteError, GoalWriteRepository,
            KeyResultDefinition, RecordProgress,
        },
    },
    domain::goals::{
        DateDirection, Direction, GoalPeriod, GoalType, MeasureValue, Measurement, NumericKind,
        ProgressUpdateMethod, RepeatFrequency,
    },
};

use crate::domain::goal_health::{GoalHealth, HealthStatus, HealthThresholds};

use super::{
    AuthState,
    session::{company_context, trusted_origin},
};

#[derive(Clone, Copy, Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
enum GoalTypeDto {
    Individual,
    Team,
    Organization,
    Company,
}

impl From<GoalTypeDto> for GoalType {
    fn from(value: GoalTypeDto) -> Self {
        match value {
            GoalTypeDto::Individual => Self::Individual,
            GoalTypeDto::Team => Self::Team,
            GoalTypeDto::Organization => Self::Organization,
            GoalTypeDto::Company => Self::Company,
        }
    }
}

impl From<GoalType> for GoalTypeDto {
    fn from(value: GoalType) -> Self {
        match value {
            GoalType::Individual => Self::Individual,
            GoalType::Team => Self::Team,
            GoalType::Organization => Self::Organization,
            GoalType::Company => Self::Company,
        }
    }
}

#[derive(Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(super) enum NumericDirectionDto {
    Increase,
    Decrease,
}

#[derive(Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(super) enum DateDirectionDto {
    OnOrBefore,
    OnOrAfter,
}

#[derive(Deserialize, Serialize, ToSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(super) enum NumericKindDto {
    Number,
    Percentage,
    Rating { min: String, max: String },
    Currency { code: String },
}

#[derive(Default, Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(super) enum ProgressUpdateMethodDto {
    #[default]
    SetCurrentValue,
    AddChange,
}

impl From<ProgressUpdateMethodDto> for ProgressUpdateMethod {
    fn from(method: ProgressUpdateMethodDto) -> Self {
        match method {
            ProgressUpdateMethodDto::SetCurrentValue => Self::SetCurrentValue,
            ProgressUpdateMethodDto::AddChange => Self::AddChange,
        }
    }
}

impl From<ProgressUpdateMethod> for ProgressUpdateMethodDto {
    fn from(method: ProgressUpdateMethod) -> Self {
        match method {
            ProgressUpdateMethod::SetCurrentValue => Self::SetCurrentValue,
            ProgressUpdateMethod::AddChange => Self::AddChange,
        }
    }
}

#[derive(Deserialize, Serialize, ToSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(super) enum MeasurementDto {
    Numeric {
        kind: NumericKindDto,
        #[serde(default)]
        update_method: ProgressUpdateMethodDto,
        direction: NumericDirectionDto,
        baseline: String,
        target: String,
    },
    Boolean {
        target: bool,
    },
    Date {
        #[schema(value_type = String, format = Date)]
        target: NaiveDate,
        direction: DateDirectionDto,
    },
}

fn decimal(value: &str) -> Result<Decimal, GoalWriteError> {
    Decimal::from_str_exact(value).map_err(|_| GoalWriteError::Invalid)
}

impl TryFrom<MeasurementDto> for Measurement {
    type Error = GoalWriteError;

    fn try_from(value: MeasurementDto) -> Result<Self, Self::Error> {
        Ok(match value {
            MeasurementDto::Numeric {
                kind,
                update_method,
                direction,
                baseline,
                target,
            } => Self::Numeric {
                update_method: update_method.into(),
                kind: match kind {
                    NumericKindDto::Number => NumericKind::Number,
                    NumericKindDto::Percentage => NumericKind::Percentage,
                    NumericKindDto::Rating { min, max } => NumericKind::Rating {
                        min: decimal(&min)?,
                        max: decimal(&max)?,
                    },
                    NumericKindDto::Currency { code } => NumericKind::Currency { code },
                },
                direction: match direction {
                    NumericDirectionDto::Increase => Direction::Increase,
                    NumericDirectionDto::Decrease => Direction::Decrease,
                },
                baseline: decimal(&baseline)?,
                target: decimal(&target)?,
            },
            MeasurementDto::Boolean { target } => Self::Boolean { target },
            MeasurementDto::Date { target, direction } => Self::Date {
                target,
                direction: match direction {
                    DateDirectionDto::OnOrBefore => DateDirection::OnOrBefore,
                    DateDirectionDto::OnOrAfter => DateDirection::OnOrAfter,
                },
            },
        })
    }
}

#[derive(Deserialize, Serialize, ToSchema)]
struct GoalClassificationDto {
    category_id: Uuid,
    subcategory_id: Option<Uuid>,
}

impl From<GoalClassificationDto> for GoalClassification {
    fn from(value: GoalClassificationDto) -> Self {
        Self {
            category_id: value.category_id,
            subcategory_id: value.subcategory_id,
        }
    }
}

impl From<GoalClassification> for GoalClassificationDto {
    fn from(value: GoalClassification) -> Self {
        Self {
            category_id: value.category_id,
            subcategory_id: value.subcategory_id,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct GoalCategoryDto {
    id: Uuid,
    parent_id: Option<Uuid>,
    name: String,
}

impl From<GoalCategory> for GoalCategoryDto {
    fn from(value: GoalCategory) -> Self {
        Self {
            id: value.id,
            parent_id: value.parent_id,
            name: value.name,
        }
    }
}

#[derive(Deserialize, Serialize, ToSchema)]
pub(super) struct GoalAlignmentDto {
    pub(super) parent_goal_id: Uuid,
    pub(super) parent_result_id: Option<Uuid>,
}

#[derive(Deserialize, ToSchema)]
struct GoalResultInput {
    title: String,
    measurement: Option<MeasurementDto>,
    updater_employee_id: Option<Uuid>,
    #[serde(default)]
    updater_employee_ids: Vec<Uuid>,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
enum GoalRepeatDto {
    Custom,
    Daily,
    Monthly,
    Semiannual,
    Yearly,
}

impl From<GoalRepeatDto> for RepeatFrequency {
    fn from(value: GoalRepeatDto) -> Self {
        match value {
            GoalRepeatDto::Custom => Self::Custom,
            GoalRepeatDto::Daily => Self::Daily,
            GoalRepeatDto::Monthly => Self::Monthly,
            GoalRepeatDto::Semiannual => Self::Semiannual,
            GoalRepeatDto::Yearly => Self::Yearly,
        }
    }
}

#[derive(Deserialize, ToSchema)]
pub(super) struct GoalCreateInput {
    cycle_id: Option<Uuid>,
    classification: Option<GoalClassificationDto>,
    #[serde(default)]
    updater_employee_ids: Vec<Uuid>,
    measurement: Option<MeasurementDto>,
    repeat: Option<GoalRepeatDto>,
    owner_id: Uuid,
    goal_type: GoalTypeDto,
    title: String,
    description: String,
    #[schema(value_type = String, format = Date)]
    starts_on: NaiveDate,
    #[schema(value_type = String, format = Date)]
    ends_on: NaiveDate,
    alignment: Option<GoalAlignmentDto>,
    results: Vec<GoalResultInput>,
}

impl TryFrom<GoalCreateInput> for GoalDefinition {
    type Error = GoalWriteError;

    fn try_from(input: GoalCreateInput) -> Result<Self, Self::Error> {
        if input.results.is_empty() && input.measurement.is_none() {
            return Err(GoalWriteError::Invalid);
        }
        Ok(Self {
            cycle_id: input.cycle_id,
            classification: input.classification.map(Into::into),
            measurement: input.measurement.map(Measurement::try_from).transpose()?,
            updater_employee_ids: input.updater_employee_ids,
            repeat: input.repeat.map(RepeatFrequency::from),
            owner_id: input.owner_id,
            goal_type: input.goal_type.into(),
            title: input.title,
            description: input.description,
            period: GoalPeriod {
                start: input.starts_on,
                end: input.ends_on,
            },
            alignment: input.alignment.map(|a| Alignment {
                parent_goal_id: a.parent_goal_id,
                parent_result_id: a.parent_result_id,
            }),
            results: input
                .results
                .into_iter()
                .map(|r| {
                    Ok(KeyResultDefinition {
                        title: r.title,
                        measurement: r.measurement.map(Measurement::try_from).transpose()?,
                        updater_employee_id: r.updater_employee_id,
                        updater_employee_ids: r.updater_employee_ids,
                    })
                })
                .collect::<Result<_, Self::Error>>()?,
        })
    }
}

#[derive(Serialize, ToSchema)]
#[serde(tag = "status", rename_all = "snake_case")]
pub(super) enum GoalCreateResponse {
    Created { goal_id: Uuid },
    PendingApproval { request_id: Uuid },
}

#[derive(Serialize, ToSchema)]
struct GoalEmployeeOption {
    id: Uuid,
    name: String,
    can_be_owner: bool,
}

#[derive(Serialize, ToSchema)]
struct GoalResultOption {
    id: Uuid,
    title: String,
}

#[derive(Serialize, ToSchema)]
struct GoalParentOption {
    id: Uuid,
    title: String,
    goal_type: GoalTypeDto,
    #[schema(value_type = String, format = Date)]
    starts_on: NaiveDate,
    #[schema(value_type = String, format = Date)]
    ends_on: NaiveDate,
    results: Vec<GoalResultOption>,
}

#[derive(Serialize, ToSchema)]
pub(super) struct GoalCreateOptionsDto {
    categories: Vec<GoalCategoryDto>,
    employee_id: Option<Uuid>,
    employees: Vec<GoalEmployeeOption>,
    parents: Vec<GoalParentOption>,
}

#[derive(Serialize, ToSchema)]
pub(super) struct GoalProblem {
    code: &'static str,
}

fn problem(error: GoalWriteError) -> (StatusCode, Json<GoalProblem>) {
    use GoalWriteError::*;
    let (status, code) = match error {
        Forbidden => (StatusCode::FORBIDDEN, "forbidden"),
        NotFound => (StatusCode::NOT_FOUND, "not_found"),
        Invalid => (StatusCode::UNPROCESSABLE_ENTITY, "invalid_goal"),
        EffectiveDateRequired => (StatusCode::UNPROCESSABLE_ENTITY, "effective_date_required"),
        InvalidEffectiveDate => (StatusCode::UNPROCESSABLE_ENTITY, "invalid_effective_date"),
        ProgressFromChildren => (StatusCode::CONFLICT, "progress_from_children"),
        ResultInUse => (StatusCode::UNPROCESSABLE_ENTITY, "result_in_use"),
        InvalidCategory => (StatusCode::UNPROCESSABLE_ENTITY, "invalid_category"),
        InvalidAlignment => (StatusCode::UNPROCESSABLE_ENTITY, "invalid_alignment"),
        InvalidApprovalPolicy => (StatusCode::UNPROCESSABLE_ENTITY, "invalid_approval_policy"),
        OutsidePeriod => (StatusCode::UNPROCESSABLE_ENTITY, "outside_period"),
        CloseoutConflict => (StatusCode::CONFLICT, "closeout_conflict"),
        VersionConflict => (StatusCode::CONFLICT, "version_conflict"),
        Measurement(_) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_measurement_or_dates",
        ),
        Storage(_) => (StatusCode::INTERNAL_SERVER_ERROR, "storage_error"),
    };
    (status, Json(GoalProblem { code }))
}

#[derive(Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub(super) struct GoalListQuery {
    cycle_id: Option<Uuid>,
    needs_closeout: Option<bool>,
    goal_type: Option<GoalTypeDto>,
    parent_goal_id: Option<Uuid>,
    q: Option<String>,
    mine: Option<bool>,
    responsibilities: Option<bool>,
    needs_update: Option<bool>,
    offset: Option<u32>,
}

#[derive(Serialize, ToSchema)]
struct GoalListItemDto {
    health: Option<GoalHealthDto>,
    has_children: bool,
    id: Uuid,
    title: String,
    owner: String,
    goal_type: GoalTypeDto,
    #[schema(value_type = String, format = Date)]
    ends_on: NaiveDate,
    progress: Option<String>,
    status: &'static str,
    can_update: bool,
    can_edit: bool,
}

#[derive(Serialize, ToSchema)]
pub(super) struct GoalListDto {
    items: Vec<GoalListItemDto>,
    has_more: bool,
}

#[utoipa::path(operation_id="list_goals",get,path="/api/companies/{company_id}/goals",
    params(("company_id"=Uuid,Path),GoalListQuery),
    responses((status=200,body=GoalListDto),(status=403,description="Goal access required")))]
pub(super) async fn list(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
    Query(query): Query<GoalListQuery>,
) -> Result<Json<GoalListDto>, StatusCode> {
    let actor = company_context(&state, &headers, company).await?;
    let goals = state
        .goal_reads()
        .list(
            &actor,
            GoalListFilter {
                cycle_id: query.cycle_id,
                needs_closeout: query.needs_closeout.unwrap_or(false),
                goal_type: query.goal_type.map(Into::into),
                parent_goal_id: query.parent_goal_id,
                search: query.q.unwrap_or_default(),
                mine: query.mine.unwrap_or(false),
                responsibilities: query.responsibilities.unwrap_or(false),
                needs_update: query.needs_update.unwrap_or(false),
                offset: query.offset.unwrap_or(0),
            },
        )
        .await
        .map_err(|error| problem(error).0)?;
    Ok(Json(GoalListDto {
        has_more: goals.has_more,
        items: goals
            .items
            .into_iter()
            .map(|item| GoalListItemDto {
                health: item.health.map(Into::into),
                has_children: item.has_children,
                id: item.id,
                title: item.title,
                owner: item.owner_name,
                can_update: item.can_update,
                can_edit: item.can_edit,
                goal_type: item.goal_type.into(),
                ends_on: item.period.end,
                progress: item
                    .progress
                    .map(|progress| progress.normalize().to_string()),
                status: if item.closed {
                    "Closed"
                } else if goals.today < item.period.start {
                    "Upcoming"
                } else if goals.today > item.period.end {
                    "Needs closeout"
                } else {
                    "Active"
                },
            })
            .collect(),
    }))
}

#[utoipa::path(operation_id="goal_creation_options",get,path="/api/companies/{company_id}/goals/creation-options",params(("company_id"=Uuid,Path)),
    responses((status=200,body=GoalCreateOptionsDto),(status=403,description="Goal creation access required")))]
pub(super) async fn options(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<GoalCreateOptionsDto>, StatusCode> {
    let actor = company_context(&state, &headers, company).await?;
    let choices = state
        .goal_reads()
        .creation_options(&actor)
        .await
        .map_err(|error| problem(error).0)?;
    Ok(Json(GoalCreateOptionsDto {
        categories: choices.categories.into_iter().map(Into::into).collect(),
        employee_id: choices.employee_id,
        employees: choices
            .employees
            .into_iter()
            .map(|e| GoalEmployeeOption {
                id: e.id,
                name: e.name,
                can_be_owner: e.can_be_owner,
            })
            .collect(),
        parents: choices
            .parents
            .into_iter()
            .map(|p| GoalParentOption {
                id: p.id,
                title: p.title,
                goal_type: p.goal_type.into(),
                starts_on: p.period.start,
                ends_on: p.period.end,
                results: p
                    .results
                    .into_iter()
                    .map(|(id, title)| GoalResultOption { id, title })
                    .collect(),
            })
            .collect(),
    }))
}

#[utoipa::path(operation_id="create_goal",post,path="/api/companies/{company_id}/goals",params(("company_id"=Uuid,Path)),
    request_body=GoalCreateInput,responses((status=201,body=GoalCreateResponse),(status=202,body=GoalCreateResponse),
        (status=403,description="Goal creation access required"),(status=404,body=GoalProblem),(status=422,body=GoalProblem)))]
pub(super) async fn create(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
    Json(input): Json<GoalCreateInput>,
) -> Result<(StatusCode, Json<GoalCreateResponse>), (StatusCode, Json<GoalProblem>)> {
    if !trusted_origin(&headers, &state) {
        return Err(problem(GoalWriteError::Forbidden));
    }
    let actor = company_context(&state, &headers, company)
        .await
        .map_err(|status| {
            (
                status,
                Json(GoalProblem {
                    code: "access_denied",
                }),
            )
        })?;
    let outcome = submit_goal_creation(
        state.goal_proposals(),
        &actor,
        input.try_into().map_err(problem)?,
    )
    .await
    .map_err(problem)?;
    Ok(match outcome {
        SubmissionOutcome::Applied(goal_id) => (
            StatusCode::CREATED,
            Json(GoalCreateResponse::Created { goal_id }),
        ),
        SubmissionOutcome::Pending(request_id) => (
            StatusCode::ACCEPTED,
            Json(GoalCreateResponse::PendingApproval { request_id }),
        ),
    })
}

impl From<Measurement> for MeasurementDto {
    fn from(value: Measurement) -> Self {
        match value {
            Measurement::Numeric {
                kind,
                update_method,
                direction,
                baseline,
                target,
            } => Self::Numeric {
                update_method: update_method.into(),
                kind: match kind {
                    NumericKind::Number => NumericKindDto::Number,
                    NumericKind::Percentage => NumericKindDto::Percentage,
                    NumericKind::Rating { min, max } => NumericKindDto::Rating {
                        min: min.to_string(),
                        max: max.to_string(),
                    },
                    NumericKind::Currency { code } => NumericKindDto::Currency { code },
                },
                direction: match direction {
                    Direction::Increase => NumericDirectionDto::Increase,
                    Direction::Decrease => NumericDirectionDto::Decrease,
                },
                baseline: baseline.to_string(),
                target: target.to_string(),
            },
            Measurement::Boolean { target } => Self::Boolean { target },
            Measurement::Date { target, direction } => Self::Date {
                target,
                direction: match direction {
                    DateDirection::OnOrBefore => DateDirectionDto::OnOrBefore,
                    DateDirection::OnOrAfter => DateDirectionDto::OnOrAfter,
                },
            },
        }
    }
}

#[derive(Deserialize, Serialize, ToSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ProgressValueDto {
    Decimal {
        value: String,
    },
    Money {
        value: String,
        currency: String,
    },
    Boolean {
        value: bool,
    },
    Date {
        #[schema(value_type = String, format = Date)]
        value: NaiveDate,
    },
}

impl From<MeasureValue> for ProgressValueDto {
    fn from(value: MeasureValue) -> Self {
        match value {
            MeasureValue::Decimal(value) => Self::Decimal {
                value: value.to_string(),
            },
            MeasureValue::Money { value, currency } => Self::Money {
                value: value.to_string(),
                currency,
            },
            MeasureValue::Boolean(value) => Self::Boolean { value },
            MeasureValue::Date(value) => Self::Date { value },
        }
    }
}

impl TryFrom<ProgressValueDto> for MeasureValue {
    type Error = GoalWriteError;

    fn try_from(input: ProgressValueDto) -> Result<Self, Self::Error> {
        Ok(match input {
            ProgressValueDto::Decimal { value } => Self::Decimal(decimal(&value)?),
            ProgressValueDto::Money { value, currency } => Self::Money {
                value: decimal(&value)?,
                currency,
            },
            ProgressValueDto::Boolean { value } => Self::Boolean(value),
            ProgressValueDto::Date { value } => Self::Date(value),
        })
    }
}

#[derive(Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub(super) struct ProgressOptionsQuery {
    goal_id: Option<Uuid>,
}

#[derive(Serialize, ToSchema)]
pub(super) struct EditableMeasurementDto {
    legacy_measurement: Option<LegacyGoalMeasurementDto>,
    requires_effective_date: bool,
    #[schema(value_type = String, format = Date)]
    starts_on: NaiveDate,
    #[schema(value_type = String, format = Date)]
    today: NaiveDate,
    goal_id: Uuid,
    result_id: Uuid,
    goal_title: String,
    result_title: Option<String>,
    measurement: Option<MeasurementDto>,
    current: Option<ProgressValueDto>,
    progress: Option<String>,
    #[schema(value_type = String)]
    revision: String,
}

#[derive(Deserialize, ToSchema)]
pub(super) struct ProgressInput {
    #[schema(value_type = Option<String>, format = Date)]
    effective_date: Option<NaiveDate>,
    #[serde(default)]
    update_method: ProgressUpdateMethodDto,
    goal_id: Uuid,
    result_id: Uuid,
    expected_revision: String,
    value: ProgressValueDto,
    #[serde(default)]
    note: String,
}

#[derive(Serialize, ToSchema)]
#[serde(tag = "status", rename_all = "snake_case")]
pub(super) enum ProgressResponse {
    Updated { revision: String },
    PendingApproval { request_id: Uuid },
}

#[utoipa::path(operation_id="list_editable_goal_measurements",get,path="/api/companies/{company_id}/goals/progress",
    params(("company_id"=Uuid,Path),ProgressOptionsQuery),responses((status=200,body=Vec<EditableMeasurementDto>)))]
pub(super) async fn editable_progress(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
    Query(query): Query<ProgressOptionsQuery>,
) -> Result<Json<Vec<EditableMeasurementDto>>, StatusCode> {
    let actor = company_context(&state, &headers, company).await?;
    let rows = state
        .goal_reads()
        .editable_measurements(&actor, query.goal_id)
        .await
        .map_err(|error| problem(error).0)?;
    Ok(Json(
        rows.into_iter()
            .map(|item| EditableMeasurementDto {
                legacy_measurement: item.legacy_measurement.map(Into::into),
                requires_effective_date: item.requires_effective_date,
                starts_on: item.starts_on,
                today: item.today,
                goal_id: item.goal_id,
                result_id: item.result_id,
                goal_title: item.goal_title,
                result_title: item.result_title,
                measurement: item.measurement.map(Into::into),
                current: item.current.map(Into::into),
                progress: item
                    .progress
                    .map(|progress| progress.normalize().to_string()),
                revision: item.revision.to_string(),
            })
            .collect(),
    ))
}

#[utoipa::path(operation_id="submit_goal_progress",post,path="/api/companies/{company_id}/goals/progress",
    params(("company_id"=Uuid,Path)),request_body=ProgressInput,
    responses((status=200,body=ProgressResponse),(status=202,body=ProgressResponse),
        (status=403,body=GoalProblem),(status=404,body=GoalProblem),(status=409,body=GoalProblem),(status=422,body=GoalProblem)))]
pub(super) async fn update_progress(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
    Json(input): Json<ProgressInput>,
) -> Result<(StatusCode, Json<ProgressResponse>), (StatusCode, Json<GoalProblem>)> {
    if !trusted_origin(&headers, &state) {
        return Err(problem(GoalWriteError::Forbidden));
    }
    let actor = company_context(&state, &headers, company)
        .await
        .map_err(|status| {
            (
                status,
                Json(GoalProblem {
                    code: "access_denied",
                }),
            )
        })?;
    let update = RecordProgress {
        effective_date: input.effective_date,
        update_method: input.update_method.into(),
        goal_id: input.goal_id,
        key_result_id: input.result_id,
        expected_revision: input
            .expected_revision
            .parse()
            .map_err(|_| problem(GoalWriteError::Invalid))?,
        value: input.value.try_into().map_err(problem)?,
        note: input.note,
    };
    let result = submit_goal_progress(state.progress_approvals(), &actor, update)
        .await
        .map_err(problem)?;
    Ok(match result {
        ProgressSubmission::Applied(revision) => (
            StatusCode::OK,
            Json(ProgressResponse::Updated {
                revision: revision.to_string(),
            }),
        ),
        ProgressSubmission::Pending(request_id) => (
            StatusCode::ACCEPTED,
            Json(ProgressResponse::PendingApproval { request_id }),
        ),
    })
}

#[derive(Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub(super) struct GoalRequestQuery {
    for_approval: Option<bool>,
    offset: Option<u32>,
}

#[derive(Serialize, ToSchema)]
struct RequestedResultDto {
    title: String,
    measurement: Option<MeasurementDto>,
}

#[derive(Serialize, ToSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
enum GoalRequestChangeDto {
    Creation {
        cycle_name: Option<String>,
        goal_type: GoalTypeDto,
        description: String,
        #[schema(value_type = String, format = Date)]
        starts_on: NaiveDate,
        #[schema(value_type = String, format = Date)]
        ends_on: NaiveDate,
        direct_measurement: Option<MeasurementDto>,
        results: Vec<RequestedResultDto>,
    },
    Edit {
        cycle_name: Option<String>,
        title: String,
        results: Option<Vec<GoalResultEditDto>>,
        parent_title: Option<String>,
        parent_result_title: Option<String>,
        description: String,
        #[schema(value_type = String, format = Date)]
        starts_on: NaiveDate,
        #[schema(value_type = String, format = Date)]
        ends_on: NaiveDate,
    },
    Progress {
        updates: Vec<RequestedProgressDto>,
    },
}

#[derive(Serialize, ToSchema)]
struct RequestedProgressDto {
    #[schema(value_type = Option<String>, format = Date)]
    effective_date: Option<NaiveDate>,
    update_method: ProgressUpdateMethodDto,
    result_title: Option<String>,
    value: ProgressValueDto,
    note: String,
}

#[derive(Serialize, ToSchema)]
struct GoalRequestDto {
    id: Uuid,
    title: String,
    owner_name: Option<String>,
    result_title: Option<String>,
    status: String,
    stage: Option<i32>,
    change: GoalRequestChangeDto,
}

#[derive(Serialize, ToSchema)]
pub(super) struct GoalRequestsDto {
    items: Vec<GoalRequestDto>,
    has_more: bool,
}

#[utoipa::path(operation_id="list_goal_requests",get,path="/api/companies/{company_id}/goals/requests",
    params(("company_id"=Uuid,Path),GoalRequestQuery),responses((status=200,body=GoalRequestsDto)))]
pub(super) async fn requests(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
    Query(query): Query<GoalRequestQuery>,
) -> Result<Json<GoalRequestsDto>, StatusCode> {
    let actor = company_context(&state, &headers, company).await?;
    let rows = state
        .approval_requests()
        .requests(
            &actor,
            query.for_approval.unwrap_or(false),
            query.offset.unwrap_or(0),
        )
        .await
        .map_err(|error| problem(error).0)?;
    Ok(Json(GoalRequestsDto {
        has_more: rows.len() > 50,
        items: rows
            .into_iter()
            .take(50)
            .map(|row| GoalRequestDto {
                id: row.id,
                title: row.title,
                owner_name: row.owner_name,
                result_title: row.result_title,
                status: row.status,
                stage: row.stage,
                change: match row.change {
                    GoalRequestChange::Creation(goal) => GoalRequestChangeDto::Creation {
                        cycle_name: row.cycle_name,
                        goal_type: goal.goal_type.into(),
                        description: goal.description,
                        starts_on: goal.period.start,
                        ends_on: goal.period.end,
                        direct_measurement: goal.measurement.map(Into::into),
                        results: goal
                            .results
                            .into_iter()
                            .map(|r| RequestedResultDto {
                                title: r.title,
                                measurement: r.measurement.map(Into::into),
                            })
                            .collect(),
                    },
                    GoalRequestChange::Edit(edit) => GoalRequestChangeDto::Edit {
                        cycle_name: row.cycle_name,
                        parent_title: row.parent_title,
                        parent_result_title: row.parent_result_title,
                        title: edit.title,
                        results: edit.results.map(|results| {
                            results.into_iter().map(GoalResultEditDto::from).collect()
                        }),
                        description: edit.description,
                        starts_on: edit.period.start,
                        ends_on: edit.period.end,
                    },
                    GoalRequestChange::Progress(updates) => GoalRequestChangeDto::Progress {
                        updates: updates
                            .into_iter()
                            .map(|(result_title, progress)| RequestedProgressDto {
                                result_title,
                                value: progress.value.into(),
                                effective_date: progress.effective_date,
                                update_method: progress.update_method.into(),
                                note: progress.note,
                            })
                            .collect(),
                    },
                },
            })
            .collect(),
    }))
}

#[derive(Deserialize, ToSchema)]
pub(super) struct GoalDecisionInput {
    stage: i32,
    approve: bool,
}

#[derive(Serialize, ToSchema)]
pub(super) struct GoalDecisionDto {
    status: &'static str,
}

#[utoipa::path(operation_id="decide_goal_request",post,path="/api/companies/{company_id}/goals/requests/{request_id}/decision",
    params(("company_id"=Uuid,Path),("request_id"=Uuid,Path)),request_body=GoalDecisionInput,
    responses((status=200,body=GoalDecisionDto),(status=403,body=GoalProblem),(status=404,body=GoalProblem),
    (status=409,body=GoalProblem),(status=422,body=GoalProblem)))]
pub(super) async fn decide_request(
    State(state): State<Arc<AuthState>>,
    Path((company, request)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<GoalDecisionInput>,
) -> Result<Json<GoalDecisionDto>, (StatusCode, Json<GoalProblem>)> {
    if !trusted_origin(&headers, &state) {
        return Err(problem(GoalWriteError::Forbidden));
    }
    let actor = company_context(&state, &headers, company)
        .await
        .map_err(|status| {
            (
                status,
                Json(GoalProblem {
                    code: "access_denied",
                }),
            )
        })?;
    let decision = if input.approve {
        Decision::Approve
    } else {
        Decision::Reject
    };
    let outcome = decide_goal_creation_stage(
        state.approval_decisions(),
        &actor,
        request,
        input.stage,
        decision,
    )
    .await
    .map_err(problem)?;
    Ok(Json(GoalDecisionDto {
        status: match outcome {
            DecisionOutcome::Pending => "pending",
            DecisionOutcome::Approved(_) => "approved",
            DecisionOutcome::Rejected => "rejected",
        },
    }))
}

#[derive(Deserialize, ToSchema)]
pub(super) struct ProgressBatchInput {
    #[schema(value_type = Option<String>, format = Date)]
    effective_date: Option<NaiveDate>,
    goal_id: Uuid,
    updates: Vec<ProgressChangeInput>,
}

#[derive(Deserialize, ToSchema)]
struct ProgressChangeInput {
    #[serde(default)]
    update_method: ProgressUpdateMethodDto,
    result_id: Uuid,
    expected_revision: String,
    value: ProgressValueDto,
    #[serde(default)]
    note: String,
}

#[derive(Serialize, ToSchema)]
#[serde(tag = "status", rename_all = "snake_case")]
pub(super) enum ProgressBatchResponse {
    Updated { updated_count: usize },
    PendingApproval { request_id: Uuid },
}

#[utoipa::path(operation_id="submit_goal_progress_batch",post,path="/api/companies/{company_id}/goals/progress/batch",
    params(("company_id"=Uuid,Path)),request_body=ProgressBatchInput,
    responses((status=200,body=ProgressBatchResponse),(status=202,body=ProgressBatchResponse),
        (status=403,body=GoalProblem),(status=404,body=GoalProblem),(status=409,body=GoalProblem),(status=422,body=GoalProblem)))]
pub(super) async fn update_progress_batch(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
    Json(input): Json<ProgressBatchInput>,
) -> Result<(StatusCode, Json<ProgressBatchResponse>), (StatusCode, Json<GoalProblem>)> {
    if !trusted_origin(&headers, &state) {
        return Err(problem(GoalWriteError::Forbidden));
    }
    let actor = company_context(&state, &headers, company)
        .await
        .map_err(|status| {
            (
                status,
                Json(GoalProblem {
                    code: "access_denied",
                }),
            )
        })?;
    let updates = input
        .updates
        .into_iter()
        .map(|change| {
            Ok(RecordProgress {
                effective_date: input.effective_date,
                update_method: change.update_method.into(),
                goal_id: input.goal_id,
                key_result_id: change.result_id,
                expected_revision: change
                    .expected_revision
                    .parse()
                    .map_err(|_| problem(GoalWriteError::Invalid))?,
                value: change.value.try_into().map_err(problem)?,
                note: change.note,
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let outcome = submit_goal_progress_batch(state.progress_approvals(), &actor, updates)
        .await
        .map_err(problem)?;
    Ok(match outcome {
        BatchProgressSubmission::Applied(revisions) => (
            StatusCode::OK,
            Json(ProgressBatchResponse::Updated {
                updated_count: revisions.len(),
            }),
        ),
        BatchProgressSubmission::Pending(request_id) => (
            StatusCode::ACCEPTED,
            Json(ProgressBatchResponse::PendingApproval { request_id }),
        ),
    })
}

#[derive(Serialize, ToSchema)]
struct GoalDetailResultDto {
    from_children: bool,
    id: Uuid,
    in_use: bool,
    updater_employee_ids: Vec<Uuid>,
    title: String,
    standalone: bool,
    measurement: Option<MeasurementDto>,
    progress: Option<String>,
}

#[derive(Serialize, ToSchema)]
struct GoalHistoryItemDto {
    #[schema(value_type = String, format = Date)]
    effective_date: NaiveDate,
    change: Option<ProgressValueDto>,
    title: String,
    #[schema(value_type = String, format = Date)]
    submitted_on: NaiveDate,
    value: ProgressValueDto,
    note: String,
}

#[derive(Serialize, ToSchema)]
struct LegacyGoalMeasurementDto {
    unit: String,
    target: Decimal,
    actual: Option<Decimal>,
    mode: super::kpi_check_ins::KpiProgressModeDto,
}

impl From<crate::application::goals::LegacyGoalMeasurement> for LegacyGoalMeasurementDto {
    fn from(row: crate::application::goals::LegacyGoalMeasurement) -> Self {
        Self {
            unit: row.unit,
            target: row.target,
            actual: row.actual,
            mode: row.mode.into(),
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct GoalDetailDto {
    #[serde(skip_serializing_if = "Option::is_none")]
    legacy_measurement: Option<LegacyGoalMeasurementDto>,
    health: Option<GoalHealthDto>,
    health_history: Vec<HealthCheckInDto>,
    can_check_in: bool,
    cycle_id: Option<Uuid>,
    closeout: Option<GoalCloseoutDto>,
    classification: Option<GoalClassificationDto>,
    category_name: Option<String>,
    subcategory_name: Option<String>,
    version: String,
    title: String,
    description: String,
    owner_id: Uuid,
    owner_name: String,
    goal_type: GoalTypeDto,
    #[schema(value_type = String, format = Date)]
    starts_on: NaiveDate,
    #[schema(value_type = String, format = Date)]
    ends_on: NaiveDate,
    alignment: Option<GoalAlignmentDto>,
    parent_title: Option<String>,
    parent_result_title: Option<String>,
    progress: Option<String>,
    repeats: bool,
    can_edit: bool,
    can_edit_measurements: bool,
    results: Vec<GoalDetailResultDto>,
    history: Vec<GoalHistoryItemDto>,
}

#[utoipa::path(operation_id="get_goal_detail",get,path="/api/companies/{company_id}/goals/{goal_id}",
    params(("company_id"=Uuid,Path),("goal_id"=Uuid,Path)),responses((status=200,body=GoalDetailDto),(status=404)))]
pub(super) async fn detail(
    State(state): State<Arc<AuthState>>,
    Path((company, goal)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<GoalDetailDto>, StatusCode> {
    let actor = company_context(&state, &headers, company).await?;
    let result = state
        .goal_reads()
        .detail(&actor, goal)
        .await
        .map_err(|error| problem(error).0)?;
    let definition = result.definition;
    Ok(Json(GoalDetailDto {
        legacy_measurement: result.legacy_measurement.map(Into::into),
        health: result.health.map(Into::into),
        can_check_in: result.can_check_in,
        health_history: result
            .health_history
            .into_iter()
            .map(|row| HealthCheckInDto {
                status: row.status.map(Into::into),
                note: row.note,
                recorded_at: row.recorded_at,
            })
            .collect(),
        cycle_id: definition.cycle_id,
        closeout: result.closeout.map(|closeout| GoalCloseoutDto {
            outcome: closeout.outcome,
            note: closeout.note,
            closed_at: closeout.closed_at,
        }),
        classification: definition.classification.map(Into::into),
        category_name: result.category_name,
        subcategory_name: result.subcategory_name,
        version: result.version.to_string(),
        title: definition.title,
        description: definition.description,
        owner_id: definition.owner_id,
        owner_name: result.owner_name,
        goal_type: definition.goal_type.into(),
        starts_on: definition.period.start,
        ends_on: definition.period.end,
        repeats: definition.repeat.is_some(),
        alignment: definition.alignment.map(|a| GoalAlignmentDto {
            parent_goal_id: a.parent_goal_id,
            parent_result_id: a.parent_result_id,
        }),
        parent_title: result.parent_title,
        parent_result_title: result.parent_result_title,
        can_edit: result.can_edit,
        can_edit_measurements: result.can_edit_measurements,
        progress: result.progress.map(|p| p.normalize().to_string()),
        results: result
            .results
            .into_iter()
            .map(|r| GoalDetailResultDto {
                from_children: r.from_children,
                id: r.id,
                in_use: r.in_use,
                updater_employee_ids: r.updater_employee_ids,
                title: r.title,
                standalone: r.standalone,
                measurement: r.measurement.map(Into::into),
                progress: r.progress.map(|p| p.normalize().to_string()),
            })
            .collect(),
        history: result
            .history
            .into_iter()
            .map(|r| GoalHistoryItemDto {
                change: r.change.map(Into::into),
                title: r.title,
                submitted_on: r.submitted_on,
                effective_date: r.effective_date,
                value: r.value.into(),
                note: r.note,
            })
            .collect(),
    }))
}

#[derive(Deserialize, Serialize, ToSchema)]
struct GoalResultEditDto {
    id: Option<Uuid>,
    title: String,
    standalone: bool,
    measurement: Option<MeasurementDto>,
    updater_employee_ids: Vec<Uuid>,
}

impl TryFrom<GoalResultEditDto> for GoalResultEdit {
    type Error = GoalWriteError;
    fn try_from(result: GoalResultEditDto) -> Result<Self, Self::Error> {
        Ok(Self {
            id: result.id,
            title: result.title,
            standalone: result.standalone,
            measurement: result.measurement.map(Measurement::try_from).transpose()?,
            updater_employee_ids: result.updater_employee_ids,
        })
    }
}

impl From<GoalResultEdit> for GoalResultEditDto {
    fn from(result: GoalResultEdit) -> Self {
        Self {
            id: result.id,
            title: result.title,
            standalone: result.standalone,
            measurement: result.measurement.map(Into::into),
            updater_employee_ids: result.updater_employee_ids,
        }
    }
}

#[derive(Deserialize, ToSchema)]
pub(super) struct GoalEditInput {
    #[serde(default, deserialize_with = "deserialize_cycle_change")]
    cycle_id: Option<Option<Uuid>>,
    classification: Option<GoalClassificationDto>,
    expected_version: String,
    results: Option<Vec<GoalResultEditDto>>,
    title: String,
    description: String,
    owner_id: Uuid,
    #[schema(value_type = String, format = Date)]
    starts_on: NaiveDate,
    #[schema(value_type = String, format = Date)]
    ends_on: NaiveDate,
    alignment: Option<GoalAlignmentDto>,
}

#[derive(Serialize, ToSchema)]
#[serde(tag = "status", rename_all = "snake_case")]
pub(super) enum GoalEditResponse {
    Updated,
    PendingApproval { request_id: Uuid },
}

#[utoipa::path(operation_id="edit_goal",put,path="/api/companies/{company_id}/goals/{goal_id}",
    params(("company_id"=Uuid,Path),("goal_id"=Uuid,Path)),request_body=GoalEditInput,
    responses((status=200,body=GoalEditResponse),(status=202,body=GoalEditResponse),
        (status=403,body=GoalProblem),(status=409,body=GoalProblem),(status=422,body=GoalProblem)))]
pub(super) async fn edit(
    State(state): State<Arc<AuthState>>,
    Path((company, goal)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<GoalEditInput>,
) -> Result<(StatusCode, Json<GoalEditResponse>), (StatusCode, Json<GoalProblem>)> {
    if !trusted_origin(&headers, &state) {
        return Err(problem(GoalWriteError::Forbidden));
    }
    let actor = company_context(&state, &headers, company)
        .await
        .map_err(|status| {
            (
                status,
                Json(GoalProblem {
                    code: "access_denied",
                }),
            )
        })?;
    let cycle_id = match input.cycle_id {
        Some(cycle) => cycle,
        None => {
            state
                .goal_reads()
                .detail(&actor, goal)
                .await
                .map_err(problem)?
                .definition
                .cycle_id
        }
    };
    let edit = GoalEdit {
        cycle_id,
        goal_id: goal,
        classification: input.classification.map(Into::into),
        results: input
            .results
            .map(|rows| {
                rows.into_iter()
                    .map(GoalResultEdit::try_from)
                    .collect::<Result<_, _>>()
            })
            .transpose()
            .map_err(problem)?,
        expected_version: input
            .expected_version
            .parse()
            .map_err(|_| problem(GoalWriteError::Invalid))?,
        title: input.title,
        description: input.description,
        owner_id: input.owner_id,
        period: GoalPeriod {
            start: input.starts_on,
            end: input.ends_on,
        },
        alignment: input.alignment.map(|a| Alignment {
            parent_goal_id: a.parent_goal_id,
            parent_result_id: a.parent_result_id,
        }),
    };
    let outcome = submit_goal_edit(state.goal_proposals(), &actor, edit)
        .await
        .map_err(problem)?;
    Ok(match outcome {
        SubmissionOutcome::Applied(_) => (StatusCode::OK, Json(GoalEditResponse::Updated)),
        SubmissionOutcome::Pending(request_id) => (
            StatusCode::ACCEPTED,
            Json(GoalEditResponse::PendingApproval { request_id }),
        ),
    })
}

#[derive(Serialize, ToSchema)]
struct GoalCloseoutDto {
    outcome: String,
    note: String,
    closed_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
enum GoalOutcomeDto {
    Achieved,
    PartiallyAchieved,
    Missed,
    Dropped,
}

impl From<GoalOutcomeDto> for GoalOutcome {
    fn from(value: GoalOutcomeDto) -> Self {
        match value {
            GoalOutcomeDto::Achieved => Self::Achieved,
            GoalOutcomeDto::PartiallyAchieved => Self::PartiallyAchieved,
            GoalOutcomeDto::Missed => Self::Missed,
            GoalOutcomeDto::Dropped => Self::Dropped,
        }
    }
}

#[derive(Deserialize, ToSchema)]
pub(super) struct CloseGoalDto {
    outcome: GoalOutcomeDto,
    note: String,
}

#[utoipa::path(operation_id="close_goal",post,path="/api/companies/{company_id}/goals/{goal_id}/closeout",
    params(("company_id"=Uuid,Path),("goal_id"=Uuid,Path)),request_body=CloseGoalDto,
    responses((status=204),(status=409,body=GoalProblem),(status=422,body=GoalProblem)))]
pub(super) async fn close(
    State(state): State<Arc<AuthState>>,
    Path((company, goal)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(body): Json<CloseGoalDto>,
) -> Result<StatusCode, (StatusCode, Json<GoalProblem>)> {
    if !trusted_origin(&headers, &state) {
        return Err(problem(GoalWriteError::Forbidden));
    }
    let actor = company_context(&state, &headers, company)
        .await
        .map_err(|status| {
            (
                status,
                Json(GoalProblem {
                    code: "access_denied",
                }),
            )
        })?;
    state
        .goal_writes()
        .close(&actor, goal, body.outcome.into(), body.note)
        .await
        .map_err(problem)?;
    Ok(StatusCode::NO_CONTENT)
}

fn deserialize_cycle_change<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Option<Uuid>>, D::Error> {
    Option::deserialize(deserializer).map(Some)
}

#[derive(Serialize, ToSchema)]
pub(super) struct GoalCycleDto {
    id: Uuid,
    name: String,
    starts_on: NaiveDate,
    ends_on: NaiveDate,
    archived: bool,
}

#[derive(Deserialize, ToSchema)]
pub(super) struct GoalCycleInput {
    name: String,
    starts_on: NaiveDate,
    ends_on: NaiveDate,
}

#[utoipa::path(get,path="/api/companies/{company_id}/goal-cycles",params(("company_id"=Uuid,Path)),responses((status=200,body=Vec<GoalCycleDto>)))]
pub(super) async fn cycles(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<Vec<GoalCycleDto>>, StatusCode> {
    let actor = company_context(&state, &headers, company).await?;
    let cycles = state
        .goal_reads()
        .cycles(&actor)
        .await
        .map_err(|error| problem(error).0)?;
    Ok(Json(
        cycles
            .into_iter()
            .map(|row| GoalCycleDto {
                id: row.id,
                name: row.name,
                starts_on: row.starts_on,
                ends_on: row.ends_on,
                archived: row.archived,
            })
            .collect(),
    ))
}

#[utoipa::path(post,path="/api/companies/{company_id}/goal-cycles",params(("company_id"=Uuid,Path)),request_body=GoalCycleInput,responses((status=201),(status=422,body=GoalProblem)))]
pub(super) async fn create_cycle(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
    Json(body): Json<GoalCycleInput>,
) -> Result<StatusCode, (StatusCode, Json<GoalProblem>)> {
    if !trusted_origin(&headers, &state) {
        return Err(problem(GoalWriteError::Forbidden));
    }
    let actor = company_context(&state, &headers, company)
        .await
        .map_err(|status| {
            (
                status,
                Json(GoalProblem {
                    code: "access_denied",
                }),
            )
        })?;
    state
        .goal_writes()
        .create_cycle(
            &actor,
            body.name,
            GoalPeriod {
                start: body.starts_on,
                end: body.ends_on,
            },
        )
        .await
        .map_err(problem)?;
    Ok(StatusCode::CREATED)
}

#[utoipa::path(delete,path="/api/companies/{company_id}/goal-cycles/{cycle_id}",params(("company_id"=Uuid,Path),("cycle_id"=Uuid,Path)),responses((status=204)))]
pub(super) async fn archive_cycle(
    State(state): State<Arc<AuthState>>,
    Path((company, cycle)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<StatusCode, StatusCode> {
    if !trusted_origin(&headers, &state) {
        return Err(StatusCode::FORBIDDEN);
    }
    let actor = company_context(&state, &headers, company).await?;
    state
        .goal_writes()
        .archive_cycle(&actor, cycle)
        .await
        .map_err(|error| problem(error).0)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
pub(super) struct CycleSeriesInput {
    starts_on: NaiveDate,
    ends_on: NaiveDate,
    months: u32,
    interval_days: u32,
    name_template: String,
}

impl CycleSeriesInput {
    fn schedule(&self) -> crate::domain::goal_cycles::CycleSchedule {
        crate::domain::goal_cycles::CycleSchedule {
            starts_on: self.starts_on,
            ends_on: self.ends_on,
            months: self.months,
            interval_days: self.interval_days,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct CyclePreviewDto {
    name: String,
    starts_on: NaiveDate,
    ends_on: NaiveDate,
}

#[derive(Serialize, ToSchema)]
pub(super) struct CycleSeriesDto {
    id: Uuid,
    name_template: String,
    next_start: NaiveDate,
    paused: bool,
    error: Option<String>,
}

#[derive(Deserialize, ToSchema)]
pub(super) struct CycleSeriesUpdate {
    name_template: String,
    paused: bool,
}

#[utoipa::path(post,path="/api/companies/{company_id}/goal-cycle-series/preview",params(("company_id"=Uuid,Path)),request_body=CycleSeriesInput,responses((status=200,body=Vec<CyclePreviewDto>),(status=422,body=GoalProblem)))]
pub(super) async fn preview_cycle_series(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
    Json(body): Json<CycleSeriesInput>,
) -> Result<Json<Vec<CyclePreviewDto>>, (StatusCode, Json<GoalProblem>)> {
    let actor = goal_mutation_actor(&state, &headers, company).await?;
    state
        .goal_cycle_series()
        .authorize_cycle_series(&actor)
        .await
        .map_err(problem)?;
    let rows = body
        .schedule()
        .preview(&body.name_template, 0, 4)
        .ok_or_else(|| problem(GoalWriteError::Invalid))?;
    Ok(Json(
        rows.into_iter()
            .map(|row| CyclePreviewDto {
                name: row.name,
                starts_on: row.starts_on,
                ends_on: row.ends_on,
            })
            .collect(),
    ))
}

#[utoipa::path(get,path="/api/companies/{company_id}/goal-cycle-series",params(("company_id"=Uuid,Path)),responses((status=200,body=Vec<CycleSeriesDto>)))]
pub(super) async fn list_cycle_series(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<Vec<CycleSeriesDto>>, StatusCode> {
    let actor = company_context(&state, &headers, company).await?;
    let rows = state
        .goal_cycle_series()
        .cycle_series(&actor)
        .await
        .map_err(|error| problem(error).0)?;
    Ok(Json(
        rows.into_iter()
            .map(|row| CycleSeriesDto {
                id: row.id,
                name_template: row.name_template,
                next_start: row.next_start,
                paused: row.paused,
                error: row.error,
            })
            .collect(),
    ))
}

#[utoipa::path(post,path="/api/companies/{company_id}/goal-cycle-series",params(("company_id"=Uuid,Path)),request_body=CycleSeriesInput,responses((status=201),(status=422,body=GoalProblem)))]
pub(super) async fn create_cycle_series(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
    Json(body): Json<CycleSeriesInput>,
) -> Result<StatusCode, (StatusCode, Json<GoalProblem>)> {
    let actor = goal_mutation_actor(&state, &headers, company).await?;
    state
        .goal_cycle_series()
        .create_cycle_series(&actor, body.schedule(), body.name_template)
        .await
        .map_err(problem)?;
    Ok(StatusCode::CREATED)
}

#[utoipa::path(put,path="/api/companies/{company_id}/goal-cycle-series/{series_id}",params(("company_id"=Uuid,Path),("series_id"=Uuid,Path)),request_body=CycleSeriesUpdate,responses((status=204),(status=422,body=GoalProblem)))]
pub(super) async fn update_cycle_series(
    State(state): State<Arc<AuthState>>,
    Path((company, series)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(body): Json<CycleSeriesUpdate>,
) -> Result<StatusCode, (StatusCode, Json<GoalProblem>)> {
    let actor = goal_mutation_actor(&state, &headers, company).await?;
    state
        .goal_cycle_series()
        .update_cycle_series(&actor, series, body.name_template, body.paused)
        .await
        .map_err(problem)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn goal_mutation_actor(
    state: &AuthState,
    headers: &HeaderMap,
    company: Uuid,
) -> Result<crate::application::access::CompanyContext, (StatusCode, Json<GoalProblem>)> {
    if !trusted_origin(headers, state) {
        return Err(problem(GoalWriteError::Forbidden));
    }
    company_context(state, headers, company)
        .await
        .map_err(|status| {
            (
                status,
                Json(GoalProblem {
                    code: "access_denied",
                }),
            )
        })
}

#[derive(Clone, Copy, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
enum HealthStatusDto {
    OnTrack,
    AtRisk,
    OffTrack,
}

impl From<HealthStatus> for HealthStatusDto {
    fn from(status: HealthStatus) -> Self {
        match status {
            HealthStatus::OnTrack => Self::OnTrack,
            HealthStatus::AtRisk => Self::AtRisk,
            HealthStatus::OffTrack => Self::OffTrack,
        }
    }
}

impl From<HealthStatusDto> for HealthStatus {
    fn from(status: HealthStatusDto) -> Self {
        match status {
            HealthStatusDto::OnTrack => Self::OnTrack,
            HealthStatusDto::AtRisk => Self::AtRisk,
            HealthStatusDto::OffTrack => Self::OffTrack,
        }
    }
}

#[derive(Serialize, ToSchema)]
struct GoalHealthDto {
    system_status: Option<HealthStatusDto>,
    owner_status: Option<HealthStatusDto>,
    expected_progress: Option<String>,
    manual_only: bool,
}

impl From<GoalHealth> for GoalHealthDto {
    fn from(health: GoalHealth) -> Self {
        Self {
            system_status: health.system_status.map(Into::into),
            owner_status: health.owner_status.map(Into::into),
            expected_progress: health
                .expected_progress
                .map(|value| value.normalize().to_string()),
            manual_only: health.manual_only,
        }
    }
}

#[derive(Serialize, ToSchema)]
struct HealthCheckInDto {
    status: Option<HealthStatusDto>,
    note: String,
    recorded_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Deserialize, ToSchema)]
pub(super) struct HealthCheckInInput {
    status: Option<HealthStatusDto>,
    note: String,
}

#[utoipa::path(post,path="/api/companies/{company_id}/goals/{goal_id}/health-check-ins",
    params(("company_id"=Uuid,Path),("goal_id"=Uuid,Path)),request_body=HealthCheckInInput,
    responses((status=204),(status=403,body=GoalProblem),(status=409,body=GoalProblem),(status=422,body=GoalProblem)))]
pub(super) async fn health_check_in(
    State(state): State<Arc<AuthState>>,
    Path((company, goal)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(body): Json<HealthCheckInInput>,
) -> Result<StatusCode, (StatusCode, Json<GoalProblem>)> {
    let actor = goal_mutation_actor(&state, &headers, company).await?;
    state
        .goal_writes()
        .check_in(&actor, goal, body.status.map(Into::into), body.note)
        .await
        .map_err(problem)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, Serialize, ToSchema)]
pub(super) struct GoalHealthSettingsDto {
    on_track_gap: i16,
    at_risk_gap: i16,
}

#[utoipa::path(get,path="/api/companies/{company_id}/settings/goal-health",
    params(("company_id"=Uuid,Path)),responses((status=200,body=GoalHealthSettingsDto),(status=403)))]
pub(super) async fn health_settings(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<GoalHealthSettingsDto>, StatusCode> {
    let actor = company_context(&state, &headers, company).await?;
    let settings = state
        .goal_reads()
        .health_settings(&actor)
        .await
        .map_err(|error| problem(error).0)?;
    Ok(Json(GoalHealthSettingsDto {
        on_track_gap: settings.on_track_gap,
        at_risk_gap: settings.at_risk_gap,
    }))
}

#[utoipa::path(put,path="/api/companies/{company_id}/settings/goal-health",
    params(("company_id"=Uuid,Path)),request_body=GoalHealthSettingsDto,
    responses((status=204),(status=403,body=GoalProblem),(status=422,body=GoalProblem)))]
pub(super) async fn save_health_settings(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
    Json(body): Json<GoalHealthSettingsDto>,
) -> Result<StatusCode, (StatusCode, Json<GoalProblem>)> {
    let actor = goal_mutation_actor(&state, &headers, company).await?;
    state
        .goal_writes()
        .save_health_settings(
            &actor,
            HealthThresholds {
                on_track_gap: body.on_track_gap,
                at_risk_gap: body.at_risk_gap,
            },
        )
        .await
        .map_err(problem)?;
    Ok(StatusCode::NO_CONTENT)
}
