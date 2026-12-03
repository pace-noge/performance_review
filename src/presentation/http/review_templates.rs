use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    application::{
        review_templates::{Change, RatingScale, ReviewTemplatesRepository, TemplateRecord},
        reviews::ReviewError,
    },
    domain::{
        review_scoring::{CategoryScore, Score, score},
        review_templates::{ReviewerRole, Template, ValidationIssue},
    },
};

use super::{
    AuthState,
    review_template_schema::{
        RatingLevelSchema, ResponseSchema, ReviewPurposeSchema, ReviewerRoleSchema,
        ScoreBandSchema, TemplateSchema,
    },
    reviews::{FieldIssue, HttpError, actor, problem},
};

#[derive(Deserialize, ToSchema)]
pub(super) struct TemplateInput {
    definition: TemplateSchema,
}
#[derive(Deserialize, ToSchema)]
pub(super) struct SaveInput {
    revision: i64,
    definition: TemplateSchema,
}
#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
enum TemplateAction {
    Publish,
    NewDraft,
    Archive,
}
#[derive(Deserialize, ToSchema)]
pub(super) struct ActionInput {
    revision: i64,
    action: TemplateAction,
}
#[derive(Serialize, ToSchema)]
pub(super) struct Created {
    id: Uuid,
}
#[derive(Serialize, ToSchema)]
pub(super) struct TemplateDto {
    id: Uuid,
    revision: i64,
    version: i32,
    archived: bool,
    draft: bool,
    definition: TemplateSchema,
}

impl From<TemplateRecord> for TemplateDto {
    fn from(row: TemplateRecord) -> Self {
        Self {
            id: row.id,
            revision: row.revision,
            version: row.version,
            archived: row.archived,
            draft: row.draft,
            definition: row.definition.into(),
        }
    }
}

#[derive(Serialize, ToSchema)]
struct TemplateSummary {
    id: Uuid,
    name: String,
    purpose: ReviewPurposeSchema,
    version: i32,
    archived: bool,
    draft: bool,
}
#[derive(Serialize, ToSchema)]
pub(super) struct TemplateList {
    items: Vec<TemplateSummary>,
    has_more: bool,
}
#[derive(Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in=Query)]
pub(super) struct ListQuery {
    offset: Option<u32>,
}
#[derive(Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in=Query)]
pub(super) struct VersionQuery {
    version: Option<i32>,
}

#[utoipa::path(operation_id="list_review_templates",get,path="/api/companies/{company_id}/review-templates",params(("company_id"=Uuid,Path),ListQuery),responses((status=200,body=TemplateList)))]
pub(super) async fn list(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
    Query(query): Query<ListQuery>,
) -> Result<Json<TemplateList>, HttpError> {
    let actor = actor(&state, &headers, company, false).await?;
    let rows = state
        .review_templates()
        .templates(&actor, query.offset.unwrap_or(0))
        .await
        .map_err(problem)?;
    let has_more = rows.len() > 50;
    Ok(Json(TemplateList {
        has_more,
        items: rows
            .into_iter()
            .take(50)
            .map(|row| TemplateSummary {
                id: row.id,
                name: row.definition.name,
                purpose: row.definition.purpose.into(),
                version: row.version,
                archived: row.archived,
                draft: row.draft,
            })
            .collect(),
    }))
}

#[utoipa::path(operation_id="get_review_template",get,path="/api/companies/{company_id}/review-templates/{template_id}",params(("company_id"=Uuid,Path),("template_id"=Uuid,Path),VersionQuery),responses((status=200,body=TemplateDto)))]
pub(super) async fn detail(
    State(state): State<Arc<AuthState>>,
    Path((company, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Query(query): Query<VersionQuery>,
) -> Result<Json<TemplateDto>, HttpError> {
    let actor = actor(&state, &headers, company, false).await?;
    Ok(Json(
        state
            .review_templates()
            .template(&actor, id, query.version)
            .await
            .map_err(problem)?
            .into(),
    ))
}

#[utoipa::path(operation_id="create_review_template",post,path="/api/companies/{company_id}/review-templates",params(("company_id"=Uuid,Path)),request_body=TemplateInput,responses((status=201,body=Created),(status=422,body=Vec<FieldIssue>)))]
pub(super) async fn create(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
    Json(input): Json<TemplateInput>,
) -> Result<(StatusCode, Json<Created>), HttpError> {
    let actor = actor(&state, &headers, company, true).await?;
    let id = state
        .review_templates()
        .create_template(&actor, input.definition.into())
        .await
        .map_err(problem)?;
    Ok((StatusCode::CREATED, Json(Created { id })))
}

#[utoipa::path(operation_id="save_review_template_draft",put,path="/api/companies/{company_id}/review-templates/{template_id}",params(("company_id"=Uuid,Path),("template_id"=Uuid,Path)),request_body=SaveInput,responses((status=204),(status=409),(status=422,body=Vec<FieldIssue>)))]
pub(super) async fn save(
    State(state): State<Arc<AuthState>>,
    Path((company, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<SaveInput>,
) -> Result<StatusCode, HttpError> {
    let actor = actor(&state, &headers, company, true).await?;
    state
        .review_templates()
        .change_template(
            &actor,
            id,
            input.revision,
            Change::Save(input.definition.into()),
        )
        .await
        .map_err(problem)?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(operation_id="apply_review_template_action",post,path="/api/companies/{company_id}/review-templates/{template_id}/actions",params(("company_id"=Uuid,Path),("template_id"=Uuid,Path)),request_body=ActionInput,responses((status=204),(status=409),(status=422,body=Vec<FieldIssue>)))]
pub(super) async fn action(
    State(state): State<Arc<AuthState>>,
    Path((company, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<ActionInput>,
) -> Result<StatusCode, HttpError> {
    let actor = actor(&state, &headers, company, true).await?;
    let change = match input.action {
        TemplateAction::Publish => Change::Publish,
        TemplateAction::NewDraft => Change::NewDraft,
        TemplateAction::Archive => Change::Archive,
    };
    state
        .review_templates()
        .change_template(&actor, id, input.revision, change)
        .await
        .map_err(problem)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
pub(super) struct PreviewInput {
    definition: TemplateSchema,
    role: Option<ReviewerRoleSchema>,
    answers: Vec<ResponseSchema>,
}
#[derive(Serialize, ToSchema)]
pub(super) struct CategoryResult {
    category_id: Uuid,
    score: Option<String>,
}
#[derive(Serialize, ToSchema)]
#[serde(tag = "status", rename_all = "snake_case")]
pub(super) enum PreviewDto {
    FeedbackOnly,
    Incomplete {
        categories: Vec<CategoryResult>,
    },
    Complete {
        categories: Vec<CategoryResult>,
        total: String,
        band: ScoreBandSchema,
    },
}
fn categories(rows: Vec<CategoryScore>) -> Vec<CategoryResult> {
    rows.into_iter()
        .map(|r| CategoryResult {
            category_id: r.category_id,
            score: r.score.map(|s| s.round_dp(2).to_string()),
        })
        .collect()
}

#[utoipa::path(operation_id="preview_review_template",post,path="/api/companies/{company_id}/review-templates/preview",params(("company_id"=Uuid,Path)),request_body=PreviewInput,responses((status=200,body=PreviewDto),(status=422,body=Vec<FieldIssue>)))]
pub(super) async fn preview(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
    Json(input): Json<PreviewInput>,
) -> Result<Json<PreviewDto>, HttpError> {
    actor(&state, &headers, company, true).await?;
    let definition: Template = input.definition.into();
    let role = match input.role {
        Some(role) => role.into(),
        None if definition.is_legacy() => {
            return Err(problem(ReviewError::Invalid(vec![ValidationIssue {
                field: "role".into(),
                message: "Select a reviewer role for this older template.",
            }])));
        }
        None => ReviewerRole::Manager,
    };
    let answers: Vec<_> = input.answers.into_iter().map(Into::into).collect();
    Ok(Json(
        match score(&definition, role, &answers)
            .map_err(|error| problem(ReviewError::Invalid(error)))?
        {
            Score::FeedbackOnly => PreviewDto::FeedbackOnly,
            Score::Incomplete { categories: rows } => PreviewDto::Incomplete {
                categories: categories(rows),
            },
            Score::Complete {
                categories: rows,
                total,
                band,
            } => PreviewDto::Complete {
                categories: categories(rows),
                total: total.to_string(),
                band: band.into(),
            },
        },
    ))
}

#[derive(Deserialize, ToSchema)]
pub(super) struct ScaleInput {
    name: String,
    levels: Vec<RatingLevelSchema>,
    revision: Option<i64>,
}
#[derive(Serialize, ToSchema)]
pub(super) struct ScaleDto {
    id: Uuid,
    name: String,
    revision: i64,
    levels: Vec<RatingLevelSchema>,
}
impl From<RatingScale> for ScaleDto {
    fn from(scale: RatingScale) -> Self {
        Self {
            id: scale.id,
            name: scale.name,
            revision: scale.revision,
            levels: scale.levels.into_iter().map(Into::into).collect(),
        }
    }
}

#[utoipa::path(operation_id="list_review_rating_scales",get,path="/api/companies/{company_id}/review-rating-scales",params(("company_id"=Uuid,Path)),responses((status=200,body=Vec<ScaleDto>)))]
pub(super) async fn scales(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<Vec<ScaleDto>>, HttpError> {
    let actor = actor(&state, &headers, company, false).await?;
    Ok(Json(
        state
            .review_templates()
            .rating_scales(&actor)
            .await
            .map_err(problem)?
            .into_iter()
            .map(Into::into)
            .collect(),
    ))
}

#[utoipa::path(operation_id="create_review_rating_scale",post,path="/api/companies/{company_id}/review-rating-scales",params(("company_id"=Uuid,Path)),request_body=ScaleInput,responses((status=201,body=Created),(status=409),(status=422,body=Vec<FieldIssue>)))]
pub(super) async fn create_scale(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
    Json(input): Json<ScaleInput>,
) -> Result<(StatusCode, Json<Created>), HttpError> {
    let actor = actor(&state, &headers, company, true).await?;
    let id = state
        .review_templates()
        .save_rating_scale(
            &actor,
            None,
            input.name,
            input.levels.into_iter().map(Into::into).collect(),
        )
        .await
        .map_err(problem)?;
    Ok((StatusCode::CREATED, Json(Created { id })))
}

#[utoipa::path(operation_id="update_review_rating_scale",put,path="/api/companies/{company_id}/review-rating-scales/{scale_id}",params(("company_id"=Uuid,Path),("scale_id"=Uuid,Path)),request_body=ScaleInput,responses((status=204),(status=409),(status=422,body=Vec<FieldIssue>)))]
pub(super) async fn update_scale(
    State(state): State<Arc<AuthState>>,
    Path((company, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<ScaleInput>,
) -> Result<StatusCode, HttpError> {
    let actor = actor(&state, &headers, company, true).await?;
    let revision = input
        .revision
        .ok_or_else(|| problem(ReviewError::Conflict))?;
    state
        .review_templates()
        .save_rating_scale(
            &actor,
            Some((id, revision)),
            input.name,
            input.levels.into_iter().map(Into::into).collect(),
        )
        .await
        .map_err(problem)?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod wire_tests {
    use serde_json::{Value, json};

    use super::{RatingScale, SaveInput, ScaleDto, ScaleInput, TemplateDto, TemplateRecord, Uuid};

    #[test]
    fn rating_scale_http_mapping_preserves_scores_and_legacy_colors() {
        let scored = json!({
            "level": 1, "label": "Developing", "description": "", "color": "teal", "score": "1.50"
        });
        let mut unscored = json!({
            "level": 2, "label": "Unscored", "description": "", "color": "#2563EB"
        });
        let input: ScaleInput = serde_json::from_value(json!({
            "name": "Example", "revision": 3, "levels": [scored, unscored]
        }))
        .unwrap();
        let output = serde_json::to_value(ScaleDto::from(RatingScale {
            id: Uuid::nil(),
            name: input.name,
            revision: input.revision.unwrap(),
            levels: input.levels.into_iter().map(Into::into).collect(),
        }))
        .unwrap();
        assert_eq!(output["levels"][0], scored);
        unscored["score"] = Value::Null;
        assert_eq!(output["levels"][1], unscored);
    }

    #[test]
    fn nested_questions_preserve_scoring_values_and_tags() {
        use super::super::review_template_schema::QuestionSchema;
        use crate::domain::review_templates::Question;

        let questions = [
            json!({"type": "rating", "levels": [
                {"level": 1, "label": "Developing", "description": "", "color": "teal", "score": "1.50"}
            ]}),
            json!({"type": "points", "maximum": "20.00", "increment": "0.50"}),
            json!({"type": "percentage", "increment": "0.25"}),
            json!({"type": "yes_no", "expected": false}),
            json!({"type": "long_text"}),
            json!({"type": "single_select", "options": ["A", "B"], "scores": ["50.00", null]}),
            json!({"type": "multi_select", "options": ["A", "B"], "credited_options": [1]}),
        ];
        for fixture in questions {
            let dto: QuestionSchema = serde_json::from_value(fixture.clone()).unwrap();
            let question: Question = dto.into();
            assert_eq!(
                serde_json::to_value(QuestionSchema::from(question)).unwrap(),
                fixture
            );
        }
    }

    #[test]
    fn legacy_template_keeps_reviewer_roles_and_defaults_evidence() {
        let fixture = json!({
            "name": "Legacy review", "instructions": "", "purpose": "evaluation",
            "scored_roles": ["manager"], "show_numeric_score": false,
            "legend": [],
            "categories": [{
                "id": Uuid::nil(), "name": "Delivery", "weight": null,
                "indicators": [{
                    "id": Uuid::from_u128(1), "name": "Delivery", "prompt": "How was delivery?",
                    "guidance": "", "question": {"type": "single_select", "options": ["Yes", "No"]},
                    "roles": ["manager"], "required": true, "allow_not_observed": false,
                    "require_comment": false, "scored": false, "weight": null
                }]
            }]
        });
        let saved: SaveInput =
            serde_json::from_value(json!({"revision": 3, "definition": fixture})).unwrap();
        let definition: super::Template = saved.definition.into();
        assert!(definition.is_legacy());
        let output = serde_json::to_value(TemplateDto::from(TemplateRecord {
            id: Uuid::from_u128(2),
            revision: saved.revision,
            version: 1,
            archived: false,
            draft: true,
            definition,
        }))
        .unwrap();

        assert_eq!(output["revision"], 3);
        assert_eq!(output["definition"]["scored_roles"], json!(["manager"]));
        assert!(output["definition"].get("scoring_enabled").is_none());
        let indicator = &output["definition"]["categories"][0]["indicators"][0];
        assert_eq!(
            indicator["question"],
            fixture["categories"][0]["indicators"][0]["question"]
        );
        assert_eq!(indicator["roles"], json!(["manager"]));
        assert_eq!(indicator["evidence_link"], "off");
        assert_eq!(indicator["weight"], Value::Null);
    }
}
