mod branches;
mod employees;
mod goal_assignments;
mod goal_reports;
mod goals;
mod kpi_check_ins;
mod kpi_reviewers;
mod kpis;
mod legacy_kpi_migration;
mod onboarding;
mod organization;
mod review_cycles;
mod review_releases;
mod review_reviewer_setup;
mod review_tasks;
mod review_template_schema;
mod review_templates;
mod reviews;
mod routes;
mod session;
mod settings;
mod state;
mod users;
pub use state::AuthState;

use axum::{Json, Router, http::StatusCode, routing::get};
use serde::Serialize;
use utoipa::{OpenApi, ToSchema};

fn company_data_status(error: crate::application::company_data::CompanyDataError) -> StatusCode {
    use crate::application::company_data::CompanyDataError;
    match error {
        CompanyDataError::Forbidden => StatusCode::FORBIDDEN,
        CompanyDataError::NotFound => StatusCode::NOT_FOUND,
        CompanyDataError::Invalid => StatusCode::UNPROCESSABLE_ENTITY,
        CompanyDataError::Storage(error) => session::internal_error(error),
    }
}

const HEALTH_PATH: &str = "/api/health";

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
enum HealthStatus {
    Ok,
}

#[derive(Serialize, ToSchema)]
struct HealthResponse {
    status: HealthStatus,
}

#[utoipa::path(
    get,
    path = HEALTH_PATH,
    responses((status = 200, description = "API process is responding", body = HealthResponse))
)]
async fn health() -> Json<HealthResponse> {
    Json(HealthResponse {
        status: HealthStatus::Ok,
    })
}

#[derive(OpenApi)]
#[openapi(paths(
    health,
    session::companies,
    session::company,
    session::logout,
    branches::list,
    branches::create,
    branches::update,
    organization::list,
    organization::save,
    employees::list,
    employees::save,
    employees::assign,
    goals::list,
    goal_assignments::create,
    goal_assignments::list,
    goal_assignments::detail,
    goal_assignments::update,
    goal_assignments::submit,
    goal_assignments::outcomes,
    goal_assignments::inbox,
    goal_assignments::decide_branch,
    goal_assignments::branch_approval,
    goal_assignments::decide_target,
    goal_assignments::propose_target,
    goal_assignments::assign_cycle,
    kpis::list,
    legacy_kpi_migration::list,
    legacy_kpi_migration::import,
    legacy_kpi_migration::configure_scoring,
    legacy_kpi_migration::assign_cycle,
    kpi_check_ins::updaters,
    kpi_check_ins::replace,
    kpi_check_ins::history,
    kpi_check_ins::append,
    kpi_check_ins::updatable,
    kpi_reviewers::get,
    kpi_reviewers::update,
    kpi_reviewers::assigned,
    kpis::create,
    kpis::detail,
    kpis::update,
    kpis::submit,
    kpis::branch_approval,
    kpis::decide_branch,
    kpis::change_target,
    kpis::target_approval,
    kpis::decide_target,
    kpis::outcomes,
    kpis::my_assignments,
    kpis::approval_inbox,
    review_templates::list,
    review_reviewer_setup::preview,
    review_reviewer_setup::assign,
    review_reviewer_setup::tasks,
    review_reviewer_setup::pending,
    review_reviewer_setup::candidates,
    review_reviewer_setup::submit,
    review_reviewer_setup::decide,
    review_tasks::launch,
    review_tasks::period_tasks,
    review_tasks::my_reviews,
    review_tasks::task,
    review_tasks::write,
    review_tasks::correct,
    review_releases::period_results,
    review_releases::result,
    review_releases::release,
    review_releases::my_results,
    review_releases::my_result,
    review_cycles::list,
    review_cycles::options,
    review_cycles::create,
    review_cycles::save,
    review_cycles::periods,
    review_cycles::repeat_preview,
    review_cycles::series,
    review_cycles::update_series,
    review_cycles::create_period,
    review_cycles::save_period,
    review_templates::detail,
    review_templates::create,
    review_templates::save,
    review_templates::action,
    review_templates::preview,
    review_templates::scales,
    review_templates::create_scale,
    review_templates::update_scale,
    goal_reports::report,
    goal_reports::export,
    goals::detail,
    goals::health_check_in,
    goals::health_settings,
    goals::save_health_settings,
    goals::close,
    goals::cycles,
    goals::preview_cycle_series,
    goals::list_cycle_series,
    goals::create_cycle_series,
    goals::update_cycle_series,
    goals::create_cycle,
    goals::archive_cycle,
    goals::edit,
    goals::options,
    goals::create,
    goals::editable_progress,
    goals::update_progress,
    goals::update_progress_batch,
    goals::requests,
    goals::decide_request,
    users::list,
    users::update,
    onboarding::list,
    onboarding::create,
    onboarding::resend,
    onboarding::revoke,
    onboarding::matching,
    onboarding::accept,
    settings::read,
    settings::profile,
    settings::progress_dates,
    settings::add_goal_category,
    settings::policy
))]
struct ApiContract;

pub fn openapi() -> utoipa::openapi::OpenApi {
    ApiContract::openapi()
}

pub fn api() -> Router {
    Router::new().route(HEALTH_PATH, get(health))
}

pub fn authenticated_api(state: AuthState) -> Router {
    api().merge(routes::routes(state))
}
