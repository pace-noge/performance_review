use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    application::review_releases::{
        ReleasedFeedback, ResultEntry, ResultPreview, ResultScore, ReviewReleasesRepository,
    },
    domain::review_period_scoring::RoleScore,
};

use super::{
    AuthState,
    review_template_schema::{ResponseSchema, ReviewerRoleSchema, ScoreBandSchema, TemplateSchema},
    reviews::{FieldIssue, HttpError, actor, problem},
    session::company_context,
};

#[derive(Serialize, ToSchema)]
pub(super) struct ResultEntryDto {
    id: Uuid,
    name: String,
    released_at: Option<DateTime<Utc>>,
}

impl From<ResultEntry> for ResultEntryDto {
    fn from(row: ResultEntry) -> Self {
        Self {
            id: row.id,
            name: row.name,
            released_at: row.released_at,
        }
    }
}

#[derive(Serialize, ToSchema)]
#[serde(tag = "status", rename_all = "snake_case")]
enum ResultScoreDto {
    Off,
    Incomplete,
    Complete {
        total: String,
        band: ScoreBandSchema,
    },
}

#[derive(Serialize, ToSchema)]
struct RoleScoreDto {
    role: ReviewerRoleSchema,
    weight: Option<String>,
    questionnaire_average: Option<String>,
    questionnaires: usize,
    goal_weight: Option<String>,
    goal_average: Option<String>,
    score: Option<String>,
    missing: Vec<&'static str>,
}

impl From<RoleScore> for RoleScoreDto {
    fn from(row: RoleScore) -> Self {
        use crate::domain::review_period_scoring::MissingInput;
        Self {
            role: row.role.into(),
            weight: row.weight.map(|value| value.to_string()),
            questionnaire_average: row
                .questionnaire_average
                .map(|value| value.round_dp(2).to_string()),
            questionnaires: row.questionnaires,
            goal_weight: row.goal_weight.map(|value| value.to_string()),
            goal_average: row.goal_average.map(|value| value.round_dp(2).to_string()),
            score: row.score.map(|value| value.round_dp(2).to_string()),
            missing: row
                .missing
                .into_iter()
                .map(|input| match input {
                    MissingInput::Questionnaire => "Questionnaire score",
                    MissingInput::Goals => "Eligible goal score",
                })
                .collect(),
        }
    }
}

#[derive(Serialize, ToSchema)]
struct ReleasedFeedbackDto {
    role: ReviewerRoleSchema,
    template: TemplateSchema,
    answers: Vec<ResponseSchema>,
}
impl From<ReleasedFeedback> for ReleasedFeedbackDto {
    fn from(row: ReleasedFeedback) -> Self {
        Self {
            role: row.role.into(),
            template: row.template.into(),
            answers: row.answers.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct ResultPreviewDto {
    period: String,
    employee: String,
    score: ResultScoreDto,
    roles: Vec<RoleScoreDto>,
    legend: Vec<ScoreBandSchema>,
    feedback: Vec<ReleasedFeedbackDto>,
    required_remaining: i64,
    submitted: i64,
    released_at: Option<DateTime<Utc>>,
}

impl From<ResultPreview> for ResultPreviewDto {
    fn from(row: ResultPreview) -> Self {
        let snapshot = row.snapshot;
        let score = match snapshot.score {
            ResultScore::Off => ResultScoreDto::Off,
            ResultScore::Incomplete => ResultScoreDto::Incomplete,
            ResultScore::Complete { total, band } => ResultScoreDto::Complete {
                total: format!("{total:.2}"),
                band: band.into(),
            },
        };
        Self {
            period: snapshot.period,
            employee: snapshot.employee,
            score,
            roles: snapshot.roles.into_iter().map(Into::into).collect(),
            legend: snapshot.legend.into_iter().map(Into::into).collect(),
            feedback: snapshot.feedback.into_iter().map(Into::into).collect(),
            required_remaining: row.required_remaining,
            submitted: row.submitted,
            released_at: row.released_at,
        }
    }
}

#[derive(Deserialize)]
pub(super) struct Page {
    offset: Option<u32>,
}

#[utoipa::path(get,path="/api/companies/{company_id}/review-periods/{period_id}/results",params(("company_id"=Uuid,Path),("period_id"=Uuid,Path),("offset"=Option<u32>,Query)),responses((status=200,body=Vec<ResultEntryDto>)))]
pub(super) async fn period_results(
    State(state): State<Arc<AuthState>>,
    headers: HeaderMap,
    Path((company, period)): Path<(Uuid, Uuid)>,
    Query(page): Query<Page>,
) -> Result<Json<Vec<ResultEntryDto>>, HttpError> {
    let actor = actor(&state, &headers, company, false).await?;
    let rows = state
        .review_releases()
        .period_results(&actor, period, page.offset.unwrap_or(0))
        .await
        .map_err(problem)?;
    Ok(Json(rows.into_iter().map(Into::into).collect()))
}

#[utoipa::path(get,path="/api/companies/{company_id}/review-periods/{period_id}/results/{employee_id}",params(("company_id"=Uuid,Path),("period_id"=Uuid,Path),("employee_id"=Uuid,Path)),responses((status=200,body=ResultPreviewDto),(status=403,description="Result preview is restricted")))]
pub(super) async fn result(
    State(state): State<Arc<AuthState>>,
    headers: HeaderMap,
    Path((company, period, employee)): Path<(Uuid, Uuid, Uuid)>,
) -> Result<Json<ResultPreviewDto>, HttpError> {
    let actor = actor(&state, &headers, company, false).await?;
    let row = state
        .review_releases()
        .result_preview(&actor, period, employee)
        .await
        .map_err(problem)?;
    Ok(Json(row.into()))
}

#[utoipa::path(post,path="/api/companies/{company_id}/review-periods/{period_id}/results/{employee_id}/release",params(("company_id"=Uuid,Path),("period_id"=Uuid,Path),("employee_id"=Uuid,Path)),responses((status=204),(status=422,body=Vec<FieldIssue>)))]
pub(super) async fn release(
    State(state): State<Arc<AuthState>>,
    headers: HeaderMap,
    Path((company, period, employee)): Path<(Uuid, Uuid, Uuid)>,
) -> Result<StatusCode, HttpError> {
    let actor = actor(&state, &headers, company, true).await?;
    state
        .review_releases()
        .release_result(&actor, period, employee)
        .await
        .map_err(problem)?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(get,path="/api/companies/{company_id}/my-review-results",params(("company_id"=Uuid,Path),("offset"=Option<u32>,Query)),responses((status=200,body=Vec<ResultEntryDto>)))]
pub(super) async fn my_results(
    State(state): State<Arc<AuthState>>,
    headers: HeaderMap,
    Path(company): Path<Uuid>,
    Query(page): Query<Page>,
) -> Result<Json<Vec<ResultEntryDto>>, HttpError> {
    let actor = company_context(&state, &headers, company)
        .await
        .map_err(|status| (status, Json(vec![])))?;
    let rows = state
        .review_releases()
        .my_results(&actor, page.offset.unwrap_or(0))
        .await
        .map_err(problem)?;
    Ok(Json(rows.into_iter().map(Into::into).collect()))
}

#[utoipa::path(get,path="/api/companies/{company_id}/my-review-results/{period_id}",params(("company_id"=Uuid,Path),("period_id"=Uuid,Path)),responses((status=200,body=ResultPreviewDto)))]
pub(super) async fn my_result(
    State(state): State<Arc<AuthState>>,
    headers: HeaderMap,
    Path((company, period)): Path<(Uuid, Uuid)>,
) -> Result<Json<ResultPreviewDto>, HttpError> {
    let actor = company_context(&state, &headers, company)
        .await
        .map_err(|status| (status, Json(vec![])))?;
    let row = state
        .review_releases()
        .my_result(&actor, period)
        .await
        .map_err(problem)?;
    Ok(Json(row.into()))
}
