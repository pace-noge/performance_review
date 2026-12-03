use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    application::{
        access::CompanyContext,
        review_tasks::{ReviewTasksRepository, TaskChange, TaskCorrection, TaskSummary, TaskWrite},
        reviews::ReviewError,
    },
    domain::review_scoring::Score,
};

use super::{
    AuthState,
    review_template_schema::{ResponseSchema, ScoreBandSchema, TemplateSchema},
    reviews::{FieldIssue, HttpError, actor, problem},
    session::{company_context, trusted_origin},
};

#[derive(Serialize, ToSchema)]
pub(super) struct TaskSummaryDto {
    id: Uuid,
    period: String,
    employee: String,
    reviewer: String,
    role: String,
    required: bool,
    opens_on: NaiveDate,
    due_on: NaiveDate,
    availability: String,
    can_reopen: bool,
    revision: i64,
}

impl From<TaskSummary> for TaskSummaryDto {
    fn from(row: TaskSummary) -> Self {
        Self {
            id: row.id,
            period: row.period,
            employee: row.employee,
            reviewer: row.reviewer,
            role: row.role,
            required: row.required,
            opens_on: row.opens_on,
            due_on: row.due_on,
            availability: row.availability,
            can_reopen: row.can_reopen,
            revision: row.revision,
        }
    }
}

#[derive(Serialize, ToSchema)]
struct TaskGoalDto {
    title: String,
    outcome: Option<String>,
    progress: Option<String>,
}

#[derive(Serialize, ToSchema)]
#[serde(tag = "status", rename_all = "snake_case")]
enum SubmittedScoreDto {
    FeedbackOnly,
    Incomplete,
    Complete {
        total: Option<String>,
        band: ScoreBandSchema,
    },
}

#[derive(Serialize, ToSchema)]
pub(super) struct TaskDetailDto {
    summary: TaskSummaryDto,
    template: TemplateSchema,
    goals: Vec<TaskGoalDto>,
    answers: Vec<ResponseSchema>,
    submitted_score: Option<SubmittedScoreDto>,
}

#[derive(Deserialize, ToSchema)]
pub(super) struct LaunchInput {
    allow_missing_scores: bool,
}
#[derive(Deserialize, ToSchema)]
pub(super) struct TaskInput {
    revision: i64,
    submit: bool,
    answers: Vec<ResponseSchema>,
}
#[derive(Deserialize, ToSchema)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
enum CorrectionType {
    Reopen(ReopenInput),
    Waive,
    Extend(NaiveDate),
    Reassign(Uuid),
}
#[derive(Deserialize, ToSchema)]
struct ReopenInput {
    due_on: Option<NaiveDate>,
}

#[derive(Deserialize, ToSchema)]
pub(super) struct CorrectionInput {
    revision: i64,
    reason: String,
    change: CorrectionType,
}
#[derive(Deserialize)]
pub(super) struct Page {
    offset: Option<u32>,
}

async fn employee_context(
    state: &AuthState,
    headers: &HeaderMap,
    company: Uuid,
    mutation: bool,
) -> Result<CompanyContext, HttpError> {
    if mutation && !trusted_origin(headers, state) {
        return Err(problem(ReviewError::Forbidden));
    }
    company_context(state, headers, company)
        .await
        .map_err(|status| (status, Json(vec![])))
}

#[utoipa::path(post,path="/api/companies/{company_id}/review-periods/{period_id}/launch",params(("company_id"=Uuid,Path),("period_id"=Uuid,Path)),request_body=LaunchInput,responses((status=204),(status=422,body=Vec<FieldIssue>)))]
pub(super) async fn launch(
    State(state): State<Arc<AuthState>>,
    headers: HeaderMap,
    Path((company, period)): Path<(Uuid, Uuid)>,
    Json(input): Json<LaunchInput>,
) -> Result<StatusCode, HttpError> {
    let actor = actor(&state, &headers, company, true).await?;
    state
        .review_tasks()
        .launch(&actor, period, input.allow_missing_scores)
        .await
        .map_err(problem)?;
    Ok(StatusCode::NO_CONTENT)
}
#[utoipa::path(get,path="/api/companies/{company_id}/review-periods/{period_id}/tasks",params(("company_id"=Uuid,Path),("period_id"=Uuid,Path),("offset"=Option<u32>,Query)),responses((status=200,body=Vec<TaskSummaryDto>)))]
pub(super) async fn period_tasks(
    State(state): State<Arc<AuthState>>,
    headers: HeaderMap,
    Path((company, period)): Path<(Uuid, Uuid)>,
    Query(page): Query<Page>,
) -> Result<Json<Vec<TaskSummaryDto>>, HttpError> {
    let actor = actor(&state, &headers, company, false).await?;
    let rows = state
        .review_tasks()
        .period_tasks(&actor, period, page.offset.unwrap_or(0))
        .await
        .map_err(problem)?;
    Ok(Json(rows.into_iter().map(Into::into).collect()))
}
#[utoipa::path(get,path="/api/companies/{company_id}/my-reviews",params(("company_id"=Uuid,Path),("offset"=Option<u32>,Query)),responses((status=200,body=Vec<TaskSummaryDto>)))]
pub(super) async fn my_reviews(
    State(state): State<Arc<AuthState>>,
    headers: HeaderMap,
    Path(company): Path<Uuid>,
    Query(page): Query<Page>,
) -> Result<Json<Vec<TaskSummaryDto>>, HttpError> {
    let actor = employee_context(&state, &headers, company, false).await?;
    let rows = state
        .review_tasks()
        .my_reviews(&actor, page.offset.unwrap_or(0))
        .await
        .map_err(problem)?;
    Ok(Json(rows.into_iter().map(Into::into).collect()))
}
#[utoipa::path(get,path="/api/companies/{company_id}/my-reviews/{task_id}",params(("company_id"=Uuid,Path),("task_id"=Uuid,Path)),responses((status=200,body=TaskDetailDto)))]
pub(super) async fn task(
    State(state): State<Arc<AuthState>>,
    headers: HeaderMap,
    Path((company, id)): Path<(Uuid, Uuid)>,
) -> Result<Json<TaskDetailDto>, HttpError> {
    let actor = employee_context(&state, &headers, company, false).await?;
    let row = state
        .review_tasks()
        .task(&actor, id)
        .await
        .map_err(problem)?;
    let submitted_score = row.submitted_score.map(|score| match score {
        Score::FeedbackOnly => SubmittedScoreDto::FeedbackOnly,
        Score::Incomplete { .. } => SubmittedScoreDto::Incomplete,
        Score::Complete { total, band, .. } => SubmittedScoreDto::Complete {
            total: row
                .template
                .show_numeric_score
                .then(|| format!("{total:.2}")),
            band: band.into(),
        },
    });
    Ok(Json(TaskDetailDto {
        summary: row.summary.into(),
        template: row.template.into(),
        goals: row
            .goals
            .into_iter()
            .map(|goal| TaskGoalDto {
                title: goal.title,
                outcome: goal.outcome,
                progress: goal.progress,
            })
            .collect(),
        answers: row.answers.into_iter().map(Into::into).collect(),
        submitted_score,
    }))
}
#[utoipa::path(put,path="/api/companies/{company_id}/my-reviews/{task_id}",params(("company_id"=Uuid,Path),("task_id"=Uuid,Path)),request_body=TaskInput,responses((status=204),(status=422,body=Vec<FieldIssue>)))]
pub(super) async fn write(
    State(state): State<Arc<AuthState>>,
    headers: HeaderMap,
    Path((company, id)): Path<(Uuid, Uuid)>,
    Json(input): Json<TaskInput>,
) -> Result<StatusCode, HttpError> {
    let actor = employee_context(&state, &headers, company, true).await?;
    state
        .review_tasks()
        .write_task(
            &actor,
            id,
            TaskWrite {
                revision: input.revision,
                answers: input.answers.into_iter().map(Into::into).collect(),
                submit: input.submit,
            },
        )
        .await
        .map_err(problem)?;
    Ok(StatusCode::NO_CONTENT)
}
#[utoipa::path(post,path="/api/companies/{company_id}/review-tasks/{task_id}/correction",params(("company_id"=Uuid,Path),("task_id"=Uuid,Path)),request_body=CorrectionInput,responses((status=204),(status=422,body=Vec<FieldIssue>)))]
pub(super) async fn correct(
    State(state): State<Arc<AuthState>>,
    headers: HeaderMap,
    Path((company, id)): Path<(Uuid, Uuid)>,
    Json(input): Json<CorrectionInput>,
) -> Result<StatusCode, HttpError> {
    let actor = actor(&state, &headers, company, true).await?;
    let change = match input.change {
        CorrectionType::Reopen(input) => TaskChange::Reopen(input.due_on),
        CorrectionType::Waive => TaskChange::Waive,
        CorrectionType::Extend(date) => TaskChange::Extend(date),
        CorrectionType::Reassign(id) => TaskChange::Reassign(id),
    };
    state
        .review_tasks()
        .correct_task(
            &actor,
            id,
            TaskCorrection {
                revision: input.revision,
                reason: input.reason,
                change,
            },
        )
        .await
        .map_err(problem)?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod wire_tests {
    use serde_json::{Value, json};

    use super::{
        CorrectionInput, CorrectionType, ScoreBandSchema, SubmittedScoreDto, TaskInput, Uuid,
    };

    #[test]
    fn task_answers_keep_their_tags_decimal_strings_and_nullable_evidence() {
        let input: TaskInput = serde_json::from_value(json!({
            "revision": 2, "submit": true,
            "answers": [
                {"indicator_id": Uuid::nil(), "answer": {"type": "points", "value": "17.50"}},
                {"indicator_id": Uuid::from_u128(1), "answer": {"type": "not_observed"}, "evidence_link": null},
                {"indicator_id": Uuid::from_u128(2), "answer": {"type": "multi_select", "value": [0, 2]},
                 "comment": "Evidence checked", "evidence_link": "https://example.test/evidence"}
            ]
        }))
        .unwrap();
        let internal: Vec<crate::domain::review_scoring::Response> =
            input.answers.into_iter().map(Into::into).collect();
        let answers = serde_json::to_value(
            internal
                .into_iter()
                .map(super::ResponseSchema::from)
                .collect::<Vec<_>>(),
        )
        .unwrap();
        assert_eq!(
            answers[0]["answer"],
            json!({"type": "points", "value": "17.50"})
        );
        assert_eq!(answers[0]["comment"], "");
        assert_eq!(answers[0]["evidence_link"], Value::Null);
        assert_eq!(answers[1]["answer"], json!({"type": "not_observed"}));
        assert_eq!(
            answers[2]["answer"],
            json!({"type": "multi_select", "value": [0, 2]})
        );
        assert_eq!(answers[2]["evidence_link"], "https://example.test/evidence");
    }

    #[test]
    fn correction_and_score_tags_keep_optional_values() {
        let correction: CorrectionInput = serde_json::from_value(json!({
            "revision": 4, "reason": "Clarify answer",
            "change": {"type": "reopen", "value": {"due_on": null}}
        }))
        .unwrap();
        assert!(
            matches!(correction.change, CorrectionType::Reopen(input) if input.due_on.is_none())
        );

        let band: ScoreBandSchema = serde_json::from_value(json!({
            "minimum": "75.50", "label": "Meets expectations", "description": "", "color": "teal"
        }))
        .unwrap();
        let internal: crate::domain::review_templates::ScoreBand = band.into();
        let score = serde_json::to_value(SubmittedScoreDto::Complete {
            total: None,
            band: internal.into(),
        })
        .unwrap();
        assert_eq!(score["status"], "complete");
        assert_eq!(score["total"], Value::Null);
        assert_eq!(score["band"]["minimum"], "75.50");
        assert_eq!(score["band"]["label"], "Meets expectations");
        assert_eq!(score["band"]["color"], "teal");
        assert_eq!(
            serde_json::to_value(SubmittedScoreDto::FeedbackOnly).unwrap(),
            json!({"status": "feedback_only"})
        );
    }
}
