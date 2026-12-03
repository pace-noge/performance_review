//! HTTP DTOs for versioned review templates and answers.

use crate::domain::{
    review_scoring::{Answer, Response},
    review_templates::{
        Category, EvidenceLink, Indicator, LegendColor, Question, RatingLevel, ReviewPurpose,
        ReviewerRole, ScoreBand, Template,
    },
};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ReviewerRoleSchema {
    SelfReview,
    Peer,
    Manager,
    Evaluator,
}

impl From<ReviewerRole> for ReviewerRoleSchema {
    fn from(value: ReviewerRole) -> Self {
        match value {
            ReviewerRole::SelfReview => Self::SelfReview,
            ReviewerRole::Peer => Self::Peer,
            ReviewerRole::Manager => Self::Manager,
            ReviewerRole::Evaluator => Self::Evaluator,
        }
    }
}

impl From<ReviewerRoleSchema> for ReviewerRole {
    fn from(value: ReviewerRoleSchema) -> Self {
        match value {
            ReviewerRoleSchema::SelfReview => Self::SelfReview,
            ReviewerRoleSchema::Peer => Self::Peer,
            ReviewerRoleSchema::Manager => Self::Manager,
            ReviewerRoleSchema::Evaluator => Self::Evaluator,
        }
    }
}

#[derive(Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ReviewPurposeSchema {
    SelfReview,
    PeerReview,
    Evaluation,
    Competency,
}

impl From<ReviewPurpose> for ReviewPurposeSchema {
    fn from(value: ReviewPurpose) -> Self {
        match value {
            ReviewPurpose::SelfReview => Self::SelfReview,
            ReviewPurpose::PeerReview => Self::PeerReview,
            ReviewPurpose::Evaluation => Self::Evaluation,
            ReviewPurpose::Competency => Self::Competency,
        }
    }
}

impl From<ReviewPurposeSchema> for ReviewPurpose {
    fn from(value: ReviewPurposeSchema) -> Self {
        match value {
            ReviewPurposeSchema::SelfReview => Self::SelfReview,
            ReviewPurposeSchema::PeerReview => Self::PeerReview,
            ReviewPurposeSchema::Evaluation => Self::Evaluation,
            ReviewPurposeSchema::Competency => Self::Competency,
        }
    }
}

#[derive(Deserialize, Serialize, ToSchema)]
pub struct RatingLevelSchema {
    pub level: u16,
    pub label: String,
    pub description: String,
    /// Six-digit hex color. Existing templates may contain a legacy palette name.
    #[schema(
        value_type = String,
        pattern = r"^(#[0-9a-fA-F]{6}|red|amber|blue|teal|purple|gray)$",
        example = "#2563EB"
    )]
    pub color: LegendColor,
    pub score: Option<Decimal>,
}

impl From<RatingLevel> for RatingLevelSchema {
    fn from(level: RatingLevel) -> Self {
        Self {
            level: level.level,
            label: level.label,
            description: level.description,
            color: level.color,
            score: level.score,
        }
    }
}

impl From<RatingLevelSchema> for RatingLevel {
    fn from(level: RatingLevelSchema) -> Self {
        Self {
            level: level.level,
            label: level.label,
            description: level.description,
            color: level.color,
            score: level.score,
        }
    }
}

#[derive(Deserialize, Serialize, ToSchema)]
pub struct ScoreBandSchema {
    pub minimum: Decimal,
    pub label: String,
    pub description: String,
    /// Six-digit hex color. Existing templates may contain a legacy palette name.
    #[schema(
        value_type = String,
        pattern = r"^(#[0-9a-fA-F]{6}|red|amber|blue|teal|purple|gray)$",
        example = "#2563EB"
    )]
    pub color: LegendColor,
}

impl From<ScoreBand> for ScoreBandSchema {
    fn from(band: ScoreBand) -> Self {
        Self {
            minimum: band.minimum,
            label: band.label,
            description: band.description,
            color: band.color,
        }
    }
}

impl From<ScoreBandSchema> for ScoreBand {
    fn from(band: ScoreBandSchema) -> Self {
        Self {
            minimum: band.minimum,
            label: band.label,
            description: band.description,
            color: band.color,
        }
    }
}

#[derive(Deserialize, Serialize, ToSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum QuestionSchema {
    Rating {
        levels: Vec<RatingLevelSchema>,
    },
    Points {
        maximum: Decimal,
        increment: Decimal,
    },
    Percentage {
        increment: Decimal,
    },
    YesNo {
        expected: Option<bool>,
    },
    LongText,
    SingleSelect {
        options: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[schema(value_type = Option<Vec<Option<String>>>)]
        scores: Vec<Option<Decimal>>,
    },
    MultiSelect {
        options: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[schema(value_type = Option<Vec<usize>>)]
        credited_options: Vec<usize>,
    },
}

#[derive(Default, Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceLinkSchema {
    #[default]
    Off,
    Optional,
    Required,
}

#[derive(Deserialize, Serialize, ToSchema)]
pub struct IndicatorSchema {
    pub id: Uuid,
    pub name: String,
    pub prompt: String,
    pub guidance: String,
    pub question: QuestionSchema,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schema(value_type = Option<Vec<ReviewerRoleSchema>>)]
    pub roles: Vec<ReviewerRoleSchema>,
    pub required: bool,
    pub allow_not_observed: bool,
    pub require_comment: bool,
    #[serde(default)]
    #[schema(value_type = Option<EvidenceLinkSchema>)]
    pub evidence_link: EvidenceLinkSchema,
    pub scored: bool,
    pub weight: Option<Decimal>,
}

#[derive(Deserialize, Serialize, ToSchema)]
pub struct CategorySchema {
    pub id: Uuid,
    pub name: String,
    pub weight: Option<Decimal>,
    pub indicators: Vec<IndicatorSchema>,
}

#[derive(Deserialize, Serialize, ToSchema)]
pub struct TemplateSchema {
    pub name: String,
    pub instructions: String,
    pub purpose: ReviewPurposeSchema,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schema(value_type = Option<Vec<ReviewerRoleSchema>>)]
    pub scored_roles: Vec<ReviewerRoleSchema>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scoring_enabled: Option<bool>,
    pub categories: Vec<CategorySchema>,
    pub legend: Vec<ScoreBandSchema>,
    pub show_numeric_score: bool,
}

impl From<Question> for QuestionSchema {
    fn from(value: Question) -> Self {
        match value {
            Question::Rating { levels } => Self::Rating {
                levels: levels.into_iter().map(Into::into).collect(),
            },
            Question::Points { maximum, increment } => Self::Points { maximum, increment },
            Question::Percentage { increment } => Self::Percentage { increment },
            Question::YesNo { expected } => Self::YesNo { expected },
            Question::LongText => Self::LongText,
            Question::SingleSelect { options, scores } => Self::SingleSelect { options, scores },
            Question::MultiSelect {
                options,
                credited_options,
            } => Self::MultiSelect {
                options,
                credited_options,
            },
        }
    }
}

impl From<QuestionSchema> for Question {
    fn from(value: QuestionSchema) -> Self {
        match value {
            QuestionSchema::Rating { levels } => Self::Rating {
                levels: levels.into_iter().map(Into::into).collect(),
            },
            QuestionSchema::Points { maximum, increment } => Self::Points { maximum, increment },
            QuestionSchema::Percentage { increment } => Self::Percentage { increment },
            QuestionSchema::YesNo { expected } => Self::YesNo { expected },
            QuestionSchema::LongText => Self::LongText,
            QuestionSchema::SingleSelect { options, scores } => {
                Self::SingleSelect { options, scores }
            }
            QuestionSchema::MultiSelect {
                options,
                credited_options,
            } => Self::MultiSelect {
                options,
                credited_options,
            },
        }
    }
}

impl From<EvidenceLink> for EvidenceLinkSchema {
    fn from(value: EvidenceLink) -> Self {
        match value {
            EvidenceLink::Off => Self::Off,
            EvidenceLink::Optional => Self::Optional,
            EvidenceLink::Required => Self::Required,
        }
    }
}

impl From<EvidenceLinkSchema> for EvidenceLink {
    fn from(value: EvidenceLinkSchema) -> Self {
        match value {
            EvidenceLinkSchema::Off => Self::Off,
            EvidenceLinkSchema::Optional => Self::Optional,
            EvidenceLinkSchema::Required => Self::Required,
        }
    }
}

impl From<Indicator> for IndicatorSchema {
    fn from(value: Indicator) -> Self {
        Self {
            id: value.id,
            name: value.name,
            prompt: value.prompt,
            guidance: value.guidance,
            question: value.question.into(),
            roles: value.roles.into_iter().map(Into::into).collect(),
            required: value.required,
            allow_not_observed: value.allow_not_observed,
            require_comment: value.require_comment,
            evidence_link: value.evidence_link.into(),
            scored: value.scored,
            weight: value.weight,
        }
    }
}

impl From<IndicatorSchema> for Indicator {
    fn from(value: IndicatorSchema) -> Self {
        Self {
            id: value.id,
            name: value.name,
            prompt: value.prompt,
            guidance: value.guidance,
            question: value.question.into(),
            roles: value.roles.into_iter().map(Into::into).collect(),
            required: value.required,
            allow_not_observed: value.allow_not_observed,
            require_comment: value.require_comment,
            evidence_link: value.evidence_link.into(),
            scored: value.scored,
            weight: value.weight,
        }
    }
}

impl From<Category> for CategorySchema {
    fn from(value: Category) -> Self {
        Self {
            id: value.id,
            name: value.name,
            weight: value.weight,
            indicators: value.indicators.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<CategorySchema> for Category {
    fn from(value: CategorySchema) -> Self {
        Self {
            id: value.id,
            name: value.name,
            weight: value.weight,
            indicators: value.indicators.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<Template> for TemplateSchema {
    fn from(value: Template) -> Self {
        Self {
            name: value.name,
            instructions: value.instructions,
            purpose: value.purpose.into(),
            scored_roles: value.scored_roles.into_iter().map(Into::into).collect(),
            scoring_enabled: value.scoring_enabled,
            categories: value.categories.into_iter().map(Into::into).collect(),
            legend: value.legend.into_iter().map(Into::into).collect(),
            show_numeric_score: value.show_numeric_score,
        }
    }
}

impl From<TemplateSchema> for Template {
    fn from(value: TemplateSchema) -> Self {
        Self {
            name: value.name,
            instructions: value.instructions,
            purpose: value.purpose.into(),
            scored_roles: value.scored_roles.into_iter().map(Into::into).collect(),
            scoring_enabled: value.scoring_enabled,
            categories: value.categories.into_iter().map(Into::into).collect(),
            legend: value.legend.into_iter().map(Into::into).collect(),
            show_numeric_score: value.show_numeric_score,
        }
    }
}

#[derive(Deserialize, Serialize, ToSchema)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum AnswerSchema {
    Rating(u16),
    Points(Decimal),
    Percentage(Decimal),
    YesNo(bool),
    LongText(String),
    SingleSelect(usize),
    MultiSelect(Vec<usize>),
    NotObserved,
}

impl From<AnswerSchema> for Answer {
    fn from(answer: AnswerSchema) -> Self {
        match answer {
            AnswerSchema::Rating(value) => Self::Rating(value),
            AnswerSchema::Points(value) => Self::Points(value),
            AnswerSchema::Percentage(value) => Self::Percentage(value),
            AnswerSchema::YesNo(value) => Self::YesNo(value),
            AnswerSchema::LongText(value) => Self::LongText(value),
            AnswerSchema::SingleSelect(value) => Self::SingleSelect(value),
            AnswerSchema::MultiSelect(value) => Self::MultiSelect(value),
            AnswerSchema::NotObserved => Self::NotObserved,
        }
    }
}

impl From<Answer> for AnswerSchema {
    fn from(answer: Answer) -> Self {
        match answer {
            Answer::Rating(value) => Self::Rating(value),
            Answer::Points(value) => Self::Points(value),
            Answer::Percentage(value) => Self::Percentage(value),
            Answer::YesNo(value) => Self::YesNo(value),
            Answer::LongText(value) => Self::LongText(value),
            Answer::SingleSelect(value) => Self::SingleSelect(value),
            Answer::MultiSelect(value) => Self::MultiSelect(value),
            Answer::NotObserved => Self::NotObserved,
        }
    }
}

#[derive(Deserialize, Serialize, ToSchema)]
pub struct ResponseSchema {
    pub indicator_id: Uuid,
    pub answer: AnswerSchema,
    #[serde(default)]
    #[schema(required = true)]
    pub comment: String,
    pub evidence_link: Option<String>,
}

impl From<ResponseSchema> for Response {
    fn from(row: ResponseSchema) -> Self {
        Self {
            indicator_id: row.indicator_id,
            answer: row.answer.into(),
            comment: row.comment,
            evidence_link: row.evidence_link,
        }
    }
}

impl From<Response> for ResponseSchema {
    fn from(row: Response) -> Self {
        Self {
            indicator_id: row.indicator_id,
            answer: row.answer.into(),
            comment: row.comment,
            evidence_link: row.evidence_link,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ReviewPurpose, ReviewPurposeSchema, ReviewerRole, ReviewerRoleSchema};

    #[test]
    fn review_roles_and_purposes_keep_their_wire_values() {
        for (wire, domain) in [
            ("self_review", ReviewerRole::SelfReview),
            ("peer", ReviewerRole::Peer),
            ("manager", ReviewerRole::Manager),
            ("evaluator", ReviewerRole::Evaluator),
        ] {
            let json = serde_json::json!(wire);
            let dto: ReviewerRoleSchema = serde_json::from_value(json.clone()).unwrap();
            assert_eq!(ReviewerRole::from(dto), domain);
            assert_eq!(
                serde_json::to_value(ReviewerRoleSchema::from(domain)).unwrap(),
                json
            );
        }
        for (wire, domain) in [
            ("self_review", ReviewPurpose::SelfReview),
            ("peer_review", ReviewPurpose::PeerReview),
            ("evaluation", ReviewPurpose::Evaluation),
            ("competency", ReviewPurpose::Competency),
        ] {
            let json = serde_json::json!(wire);
            let dto: ReviewPurposeSchema = serde_json::from_value(json.clone()).unwrap();
            assert_eq!(
                serde_json::to_value(ReviewPurpose::from(dto)).unwrap(),
                json
            );
            assert_eq!(
                serde_json::to_value(ReviewPurposeSchema::from(domain)).unwrap(),
                json
            );
        }
    }
}
