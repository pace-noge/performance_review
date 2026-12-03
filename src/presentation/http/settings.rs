use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use utoipa::ToSchema;
use uuid::Uuid;

use super::{
    AuthState, company_data_status,
    session::{company_context, trusted_origin},
};
use crate::application::settings::{self, Profile, Selector, Stage, Workflow};

#[derive(Serialize, Deserialize, ToSchema)]
pub(super) struct ProfileDto {
    display_name: String,
    legal_name: String,
    code: String,
    time_zone: String,
}
#[derive(Serialize, Deserialize, ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum SelectorDto {
    GoalOwner,
    Manager,
    Employee { id: Uuid },
    Job { id: Uuid },
    Position { id: Uuid },
}
impl From<SelectorDto> for Selector {
    fn from(r: SelectorDto) -> Self {
        match r {
            SelectorDto::Manager => Self::Manager,
            SelectorDto::GoalOwner => Self::GoalOwner,
            SelectorDto::Employee { id } => Self::Employee(id),
            SelectorDto::Job { id } => Self::Job(id),
            SelectorDto::Position { id } => Self::Position(id),
        }
    }
}
impl From<Selector> for SelectorDto {
    fn from(r: Selector) -> Self {
        match r {
            Selector::Manager => Self::Manager,
            Selector::GoalOwner => Self::GoalOwner,
            Selector::Employee(id) => Self::Employee { id },
            Selector::Job(id) => Self::Job { id },
            Selector::Position(id) => Self::Position { id },
        }
    }
}
#[derive(Serialize, Deserialize, ToSchema)]
struct StageDto {
    all_required: bool,
    selectors: Vec<SelectorDto>,
}
#[derive(Default, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
enum WorkflowDto {
    #[default]
    KpiCreation,
    KpiTargetChange,
    GoalCreation,
    GoalEdit,
    GoalProgress,
}
impl From<WorkflowDto> for Workflow {
    fn from(value: WorkflowDto) -> Self {
        match value {
            WorkflowDto::KpiCreation => Self::KpiCreation,
            WorkflowDto::KpiTargetChange => Self::KpiTargetChange,
            WorkflowDto::GoalCreation => Self::GoalCreation,
            WorkflowDto::GoalEdit => Self::GoalEdit,
            WorkflowDto::GoalProgress => Self::GoalProgress,
        }
    }
}
impl From<Workflow> for WorkflowDto {
    fn from(value: Workflow) -> Self {
        match value {
            Workflow::KpiCreation => Self::KpiCreation,
            Workflow::KpiTargetChange => Self::KpiTargetChange,
            Workflow::GoalCreation => Self::GoalCreation,
            Workflow::GoalEdit => Self::GoalEdit,
            Workflow::GoalProgress => Self::GoalProgress,
        }
    }
}
#[derive(Serialize, Deserialize, ToSchema)]
pub(super) struct PolicyDto {
    parallel: Option<bool>,
    #[serde(default)]
    workflow: WorkflowDto,
    branch_id: Option<Uuid>,
    enabled: Option<bool>,
    stages: Vec<StageDto>,
}
#[derive(Serialize, ToSchema)]
struct EmployeeChoice {
    id: Uuid,
    name: String,
}
#[derive(Serialize, ToSchema)]
pub(super) struct SettingsDto {
    goal_categories: Vec<super::goals::GoalCategoryDto>,
    progress_dates: ProgressDateSettingsDto,
    profile: ProfileDto,
    policies: Vec<PolicyDto>,
    employees: Vec<EmployeeChoice>,
}

#[derive(Deserialize, Serialize, ToSchema)]
pub(super) struct ProgressDateSettingsDto {
    individual: bool,
    team: bool,
    organization: bool,
    company: bool,
}

#[utoipa::path(operation_id="save_progress_date_settings",put,path="/api/companies/{company_id}/settings/goal-progress-dates",
    params(("company_id"=Uuid,Path)),request_body=ProgressDateSettingsDto,
    responses((status=204),(status=403)))]
pub(super) async fn progress_dates(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
    Json(input): Json<ProgressDateSettingsDto>,
) -> Result<StatusCode, StatusCode> {
    if !trusted_origin(&headers, &state) {
        return Err(StatusCode::FORBIDDEN);
    }
    let actor = company_context(&state, &headers, company).await?;
    settings::update_progress_dates(
        state.settings_writes(),
        &actor,
        settings::ProgressDateSettings {
            individual: input.individual,
            team: input.team,
            organization: input.organization,
            company: input.company,
        },
    )
    .await
    .map_err(company_data_status)?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(operation_id = "read_company_settings", get,path="/api/companies/{company_id}/settings",params(("company_id"=Uuid,Path)),responses((status=200,body=SettingsDto),(status=403,description="Administration required")))]
pub(super) async fn read(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<SettingsDto>, StatusCode> {
    let actor = company_context(&state, &headers, company).await?;
    let value = settings::settings(state.settings_reads(), &actor)
        .await
        .map_err(company_data_status)?;
    let Profile {
        display_name,
        legal_name,
        code,
        time_zone,
    } = value.profile;
    Ok(Json(SettingsDto {
        goal_categories: value.goal_categories.into_iter().map(Into::into).collect(),
        progress_dates: ProgressDateSettingsDto {
            individual: value.progress_dates.individual,
            team: value.progress_dates.team,
            organization: value.progress_dates.organization,
            company: value.progress_dates.company,
        },
        profile: ProfileDto {
            display_name,
            legal_name,
            code,
            time_zone,
        },
        policies: value
            .policies
            .into_iter()
            .map(|p| PolicyDto {
                parallel: Some(p.parallel),
                workflow: p.workflow.into(),
                branch_id: p.branch_id,
                enabled: Some(p.enabled),
                stages: p
                    .stages
                    .into_iter()
                    .map(|s| StageDto {
                        all_required: s.all_required,
                        selectors: s.selectors.into_iter().map(SelectorDto::from).collect(),
                    })
                    .collect(),
            })
            .collect(),
        employees: value
            .employees
            .into_iter()
            .map(|(id, name)| EmployeeChoice { id, name })
            .collect(),
    }))
}
#[utoipa::path(operation_id = "update_company_profile", put,path="/api/companies/{company_id}/settings",params(("company_id"=Uuid,Path)),request_body=ProfileDto,responses((status=204,description="Company profile saved"),(status=422,description="Invalid company profile")))]
pub(super) async fn profile(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
    Json(p): Json<ProfileDto>,
) -> Result<StatusCode, StatusCode> {
    if !trusted_origin(&headers, &state) {
        return Err(StatusCode::FORBIDDEN);
    }
    let actor = company_context(&state, &headers, company).await?;
    settings::update_profile(
        state.settings_writes(),
        &actor,
        Profile {
            display_name: p.display_name,
            legal_name: p.legal_name,
            code: p.code,
            time_zone: p.time_zone,
        },
    )
    .await
    .map_err(company_data_status)?;
    Ok(StatusCode::NO_CONTENT)
}
#[utoipa::path(operation_id = "save_approval_policy", put,path="/api/companies/{company_id}/settings/approvals",params(("company_id"=Uuid,Path)),request_body=PolicyDto,responses((status=204,description="Approval policy saved"),(status=422,description="Invalid approval policy")))]
pub(super) async fn policy(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
    Json(p): Json<PolicyDto>,
) -> Result<StatusCode, StatusCode> {
    if !trusted_origin(&headers, &state) {
        return Err(StatusCode::FORBIDDEN);
    }
    let actor = company_context(&state, &headers, company).await?;
    let stages = p
        .stages
        .into_iter()
        .map(|s| Stage {
            all_required: s.all_required,
            selectors: s.selectors.into_iter().map(Selector::from).collect(),
        })
        .collect();
    settings::set_ordered_policy(
        state.settings_writes(),
        &actor,
        p.workflow.into(),
        p.branch_id,
        p.enabled,
        stages,
        p.parallel,
    )
    .await
    .map_err(company_data_status)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
pub(super) struct GoalCategoryInput {
    name: String,
    parent_id: Option<Uuid>,
}

#[utoipa::path(operation_id="add_goal_category",post,path="/api/companies/{company_id}/settings/goal-categories",
    params(("company_id"=Uuid,Path)),request_body=GoalCategoryInput,
    responses((status=201),(status=403),(status=422)))]
pub(super) async fn add_goal_category(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
    Json(input): Json<GoalCategoryInput>,
) -> Result<StatusCode, StatusCode> {
    if !trusted_origin(&headers, &state) {
        return Err(StatusCode::FORBIDDEN);
    }
    let actor = company_context(&state, &headers, company).await?;
    settings::add_goal_category(state.settings_writes(), &actor, input.parent_id, input.name)
        .await
        .map_err(company_data_status)?;
    Ok(StatusCode::CREATED)
}
