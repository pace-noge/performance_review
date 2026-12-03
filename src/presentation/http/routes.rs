use std::sync::Arc;

use axum::{
    Router,
    http::{HeaderValue, header},
    response::Response,
    routing::{get, post, put},
};

use super::{AuthState, kpi_check_ins, kpi_reviewers, kpis, session};

pub(super) fn routes(state: AuthState) -> Router {
    Router::new()
        .route("/api/companies/{company_id}/goals/assignments", get(super::goal_assignments::list).post(super::goal_assignments::create))
        .route("/api/companies/{company_id}/goals/assignments/{batch_id}", get(super::goal_assignments::detail).put(super::goal_assignments::update))
        .route("/api/companies/{company_id}/goals/assignments/{batch_id}/submit", post(super::goal_assignments::submit))
        .route("/api/companies/{company_id}/goals/assignments/{batch_id}/outcomes", get(super::goal_assignments::outcomes))
        .route("/api/companies/{company_id}/goals/assignment-approvals", get(super::goal_assignments::inbox))
        .route("/api/companies/{company_id}/goals/assignments/{batch_id}/branches/{branch_id}/decision", post(super::goal_assignments::decide_branch))
        .route("/api/companies/{company_id}/goals/assignments/{batch_id}/branches/{branch_id}/approval", get(super::goal_assignments::branch_approval))
        .route("/api/companies/{company_id}/goals/assignment-target-revisions/{revision_id}/decision", post(super::goal_assignments::decide_target))
        .route("/api/companies/{company_id}/goals/assignments/{batch_id}/recipients/{employee_id}/target", post(super::goal_assignments::propose_target))
        .route("/api/companies/{company_id}/goals/assignments/{batch_id}/recipients/{employee_id}/cycle", put(super::goal_assignments::assign_cycle))
        .route("/api/companies/{company_id}/goals/legacy-kpi-migration/preview", get(super::legacy_kpi_migration::list))
        .route("/api/companies/{company_id}/goals/legacy-kpi-migration/import", post(super::legacy_kpi_migration::import))
        .route("/api/companies/{company_id}/goals/legacy-kpi-migration/{goal_id}/scoring", put(super::legacy_kpi_migration::configure_scoring))
        .route("/api/companies/{company_id}/goals/legacy-kpi-migration/{goal_id}/cycle", put(super::legacy_kpi_migration::assign_cycle))
        .route("/api/companies/{company_id}/kpis/{kpi_id}/employees/{employee_id}/updaters",get(kpi_check_ins::updaters).put(kpi_check_ins::replace))
        .route("/api/companies/{company_id}/kpis/{kpi_id}/employees/{employee_id}/check-ins",get(kpi_check_ins::history).post(kpi_check_ins::append))
        .route("/api/companies/{company_id}/kpi-progress-updates",get(kpi_check_ins::updatable))
        .route("/api/companies/{company_id}/kpis/{kpi_id}/reviewers", get(kpi_reviewers::get).put(kpi_reviewers::update))
        .route("/api/companies/{company_id}/my-kpi-reviews", get(kpi_reviewers::assigned))
        .route("/api/companies/{company_id}/kpis/{kpi_id}/branches", get(kpis::outcomes))
        .route("/api/companies/{company_id}/my-kpis", get(kpis::my_assignments))
        .route("/api/companies/{company_id}/kpi-approval-inbox", get(kpis::approval_inbox))
        .route("/api/companies/{company_id}/kpis", get(kpis::list).post(kpis::create))
        .route("/api/companies/{company_id}/kpis/{kpi_id}", get(kpis::detail).put(kpis::update))
        .route("/api/companies/{company_id}/kpis/{kpi_id}/submit", post(kpis::submit))
        .route("/api/companies/{company_id}/kpis/{kpi_id}/branches/{branch_id}/approval", get(kpis::branch_approval).post(kpis::decide_branch))
        .route("/api/companies/{company_id}/kpis/{kpi_id}/employees/{employee_id}/target", post(kpis::change_target))
        .route("/api/companies/{company_id}/kpi-target-revisions/{revision_id}", get(kpis::target_approval).post(kpis::decide_target))
        .route(
            "/api/companies/{company_id}/goal-cycle-series",
            get(super::goals::list_cycle_series).post(super::goals::create_cycle_series),
        )
        .route(
            "/api/companies/{company_id}/goal-cycle-series/preview",
            post(super::goals::preview_cycle_series),
        )
        .route(
            "/api/companies/{company_id}/goal-cycle-series/{series_id}",
            axum::routing::put(super::goals::update_cycle_series),
        )
        .route(
            "/api/companies/{company_id}/goal-cycles",
            get(super::goals::cycles).post(super::goals::create_cycle),
        )
        .route(
            "/api/companies/{company_id}/goal-cycles/{cycle_id}",
            axum::routing::delete(super::goals::archive_cycle),
        )
        .route(
            "/api/companies/{company_id}/goals/{goal_id}/health-check-ins",
            post(super::goals::health_check_in),
        )
        .route(
            "/api/companies/{company_id}/settings/goal-health",
            get(super::goals::health_settings).put(super::goals::save_health_settings),
        )
        .route(
            "/api/companies/{company_id}/goals/report",
            get(super::goal_reports::report),
        )
        .route(
            "/api/companies/{company_id}/goals/report.xlsx",
            get(super::goal_reports::export),
        )
        .route("/api/companies/{company_id}/review-periods/{period_id}/results", get(super::review_releases::period_results))
        .route("/api/companies/{company_id}/review-periods/{period_id}/results/{employee_id}", get(super::review_releases::result))
        .route("/api/companies/{company_id}/review-periods/{period_id}/results/{employee_id}/release", post(super::review_releases::release))
        .route("/api/companies/{company_id}/my-review-results", get(super::review_releases::my_results))
        .route("/api/companies/{company_id}/my-review-results/{period_id}", get(super::review_releases::my_result))
        .route("/api/companies/{company_id}/review-periods/{period_id}/launch", post(super::review_tasks::launch))
        .route("/api/companies/{company_id}/review-periods/{period_id}/tasks", get(super::review_tasks::period_tasks))
        .route("/api/companies/{company_id}/my-reviews", get(super::review_tasks::my_reviews))
        .route("/api/companies/{company_id}/my-reviews/{task_id}", get(super::review_tasks::task).put(super::review_tasks::write))
        .route("/api/companies/{company_id}/review-tasks/{task_id}/correction", post(super::review_tasks::correct))
        .route("/api/companies/{company_id}/review-periods/{period_id}/launch-preview", get(super::review_reviewer_setup::preview))
        .route("/api/companies/{company_id}/review-periods/{period_id}/reviewers/{employee_id}", axum::routing::put(super::review_reviewer_setup::assign))
        .route("/api/companies/{company_id}/review-peer-nomination-approvals", get(super::review_reviewer_setup::pending))
        .route("/api/companies/{company_id}/review-peer-nominations", get(super::review_reviewer_setup::tasks))
        .route("/api/companies/{company_id}/review-periods/{period_id}/peer-candidates", get(super::review_reviewer_setup::candidates))
        .route("/api/companies/{company_id}/review-periods/{period_id}/peer-nominations", axum::routing::put(super::review_reviewer_setup::submit))
        .route("/api/companies/{company_id}/review-periods/{period_id}/peer-nominations/{employee_id}/{peer_id}", axum::routing::put(super::review_reviewer_setup::decide))
        .route(
            "/api/companies/{company_id}/review-cycles/repeat-preview",
            post(super::review_cycles::repeat_preview),
        )
        .route(
            "/api/companies/{company_id}/review-cycles/{cycle_id}/period-series",
            get(super::review_cycles::series),
        )
        .route(
            "/api/companies/{company_id}/review-cycles/{cycle_id}/period-series/{series_id}",
            axum::routing::put(super::review_cycles::update_series),
        )
        .route(
            "/api/companies/{company_id}/review-cycles",
            get(super::review_cycles::list).post(super::review_cycles::create),
        )
        .route(
            "/api/companies/{company_id}/review-cycles/options",
            get(super::review_cycles::options),
        )
        .route(
            "/api/companies/{company_id}/review-cycles/{cycle_id}",
            axum::routing::put(super::review_cycles::save),
        )
        .route(
            "/api/companies/{company_id}/review-cycles/{cycle_id}/periods",
            get(super::review_cycles::periods).post(super::review_cycles::create_period),
        )
        .route(
            "/api/companies/{company_id}/review-cycles/{cycle_id}/periods/{period_id}",
            axum::routing::put(super::review_cycles::save_period),
        )
        .route(
            "/api/companies/{company_id}/review-templates",
            get(super::review_templates::list).post(super::review_templates::create),
        )
        .route(
            "/api/companies/{company_id}/review-templates/preview",
            post(super::review_templates::preview),
        )
        .route(
            "/api/companies/{company_id}/review-templates/{template_id}",
            get(super::review_templates::detail).put(super::review_templates::save),
        )
        .route(
            "/api/companies/{company_id}/review-templates/{template_id}/actions",
            post(super::review_templates::action),
        )
        .route(
            "/api/companies/{company_id}/review-rating-scales",
            get(super::review_templates::scales).post(super::review_templates::create_scale),
        )
        .route(
            "/api/companies/{company_id}/review-rating-scales/{scale_id}",
            axum::routing::put(super::review_templates::update_scale),
        )
        .route(
            "/api/companies/{company_id}/goals",
            get(super::goals::list).post(super::goals::create),
        )
        .route(
            "/api/companies/{company_id}/goals/requests",
            get(super::goals::requests),
        )
        .route(
            "/api/companies/{company_id}/goals/requests/{request_id}/decision",
            post(super::goals::decide_request),
        )
        .route(
            "/api/companies/{company_id}/goals/progress/batch",
            post(super::goals::update_progress_batch),
        )
        .route(
            "/api/companies/{company_id}/goals/progress",
            get(super::goals::editable_progress).post(super::goals::update_progress),
        )
        .route(
            "/api/companies/{company_id}/goals/{goal_id}",
            get(super::goals::detail).put(super::goals::edit),
        )
        .route(
            "/api/companies/{company_id}/goals/{goal_id}/closeout",
            post(super::goals::close),
        )
        .route(
            "/api/companies/{company_id}/goals/creation-options",
            get(super::goals::options),
        )
        .route("/api/auth/login", post(session::start))
        .route("/auth/callback", get(session::callback))
        .route("/api/auth/logout", post(session::logout))
        .route("/api/companies", get(session::companies))
        .route("/api/companies/{company_id}", get(session::company))
        .route(
            "/api/companies/{company_id}/settings",
            get(super::settings::read).put(super::settings::profile),
        )
        .route(
            "/api/companies/{company_id}/settings/goal-categories",
            post(super::settings::add_goal_category),
        )
        .route(
            "/api/companies/{company_id}/settings/goal-progress-dates",
            axum::routing::put(super::settings::progress_dates),
        )
        .route(
            "/api/companies/{company_id}/settings/approvals",
            axum::routing::put(super::settings::policy),
        )
        .route(
            "/api/companies/{company_id}/members",
            get(super::users::list).put(super::users::update),
        )
        .route(
            "/api/companies/{company_id}/invitations",
            get(super::onboarding::list).post(super::onboarding::create),
        )
        .route(
            "/api/companies/{company_id}/invitations/{invitation_id}/resend",
            post(super::onboarding::resend),
        )
        .route(
            "/api/companies/{company_id}/invitations/{invitation_id}",
            axum::routing::delete(super::onboarding::revoke),
        )
        .route("/api/invitations", get(super::onboarding::matching))
        .route(
            "/api/invitations/{invitation_id}/accept",
            post(super::onboarding::accept),
        )
        .route(
            "/api/companies/{company_id}/employees",
            get(super::employees::list).post(super::employees::save),
        )
        .route(
            "/api/companies/{company_id}/employees/{employee_id}/assignments",
            post(super::employees::assign),
        )
        .route(
            "/api/companies/{company_id}/organization",
            get(super::organization::list).post(super::organization::save),
        )
        .route(
            "/api/companies/{company_id}/branches",
            get(super::branches::list).post(super::branches::create),
        )
        .route(
            "/api/companies/{company_id}/branches/{branch_id}",
            axum::routing::put(super::branches::update),
        )
        .layer(axum::middleware::map_response(
            |mut response: Response| async move {
                response
                    .headers_mut()
                    .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
                response.headers_mut().insert(
                    header::REFERRER_POLICY,
                    HeaderValue::from_static("no-referrer"),
                );
                response
            },
        ))
        .with_state(Arc::new(state))
}
