use rust_decimal::{Decimal, RoundingStrategy};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::review_templates::{
    EvidenceLink, HUNDRED, Indicator, Question, ReviewerRole, ScoreBand, Template, ValidationIssue,
    validate,
};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum Answer {
    Rating(u16),
    Points(Decimal),
    Percentage(Decimal),
    YesNo(bool),
    LongText(String),
    SingleSelect(usize),
    MultiSelect(Vec<usize>),
    NotObserved,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Response {
    pub indicator_id: Uuid,
    pub answer: Answer,
    #[serde(default)]
    pub comment: String,
    #[serde(default)]
    pub evidence_link: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct CategoryScore {
    pub category_id: Uuid,
    pub score: Option<Decimal>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Score {
    FeedbackOnly,
    Incomplete {
        categories: Vec<CategoryScore>,
    },
    Complete {
        categories: Vec<CategoryScore>,
        total: Decimal,
        band: ScoreBand,
    },
}

pub fn score(
    template: &Template,
    role: ReviewerRole,
    responses: &[Response],
) -> Result<Score, Vec<ValidationIssue>> {
    let issues = validate(template);
    if !issues.is_empty() {
        return Err(issues);
    }
    let fields: std::collections::HashSet<_> = template
        .categories
        .iter()
        .flat_map(|category| &category.indicators)
        .filter(|item| template.includes_indicator(item, role))
        .map(|item| item.id)
        .collect();
    let mut answers = std::collections::HashMap::new();
    let mut issues = Vec::new();
    for response in responses {
        if !fields.contains(&response.indicator_id)
            || answers.insert(response.indicator_id, response).is_some()
        {
            issues.push(issue(
                response.indicator_id,
                "This question is unavailable or has more than one response.",
            ));
        }
    }
    let mut total = Decimal::ZERO;
    let mut categories = Vec::new();
    let scored_role = template.scores_submission(role);
    let custom_weights = template.uses_custom_category_weights();
    for category in &template.categories {
        let mut sum = Decimal::ZERO;
        let mut weights = Decimal::ZERO;
        for item in category
            .indicators
            .iter()
            .filter(|item| template.includes_indicator(item, role))
        {
            let Some(response) = answers.get(&item.id) else {
                if item.required {
                    issues.push(issue(item.id, "Answer this required question."));
                }
                continue;
            };
            if (item.require_comment && response.comment.trim().is_empty())
                || response.comment.chars().count() > 4000
            {
                issues.push(issue(
                    item.id,
                    "Enter a supporting comment of up to 4000 characters.",
                ));
            }
            if let Some(message) = evidence_error(item, response) {
                issues.push(issue(item.id, message));
            }
            match convert(item, &response.answer) {
                Ok(Some(value)) if scored_role && item.scored => {
                    let weight = item.weight.unwrap_or(Decimal::ONE);
                    sum += value * weight;
                    weights += weight;
                }
                Ok(_) => {}
                Err(()) => issues.push(issue(
                    item.id,
                    "Enter an answer that matches the question and its permitted values.",
                )),
            }
        }
        let category_weight = if custom_weights {
            category.weight
        } else {
            category
                .indicators
                .iter()
                .any(|item| item.scored)
                .then_some(Decimal::ONE)
        };
        if let Some(category_weight) = category_weight.filter(|_| scored_role) {
            let score = if weights.is_zero() {
                None
            } else {
                Some(sum / weights)
            };
            if let Some(value) = score {
                total += value * category_weight;
            }
            categories.push(CategoryScore {
                category_id: category.id,
                score,
            });
        }
    }
    if !issues.is_empty() {
        return Err(issues);
    }
    if !scored_role {
        return Ok(Score::FeedbackOnly);
    }
    if categories.iter().any(|category| category.score.is_none()) {
        return Ok(Score::Incomplete { categories });
    }
    let weight_total = if custom_weights {
        HUNDRED
    } else {
        Decimal::from(categories.len())
    };
    let total =
        (total / weight_total).round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero);
    let band = template
        .legend
        .iter()
        .rev()
        .find(|band| total >= band.minimum)
        .cloned()
        .expect("validated legends start at zero");
    Ok(Score::Complete {
        categories,
        total,
        band,
    })
}

fn issue(id: Uuid, message: &'static str) -> ValidationIssue {
    ValidationIssue {
        field: id.to_string(),
        message,
    }
}

fn evidence_error(item: &Indicator, response: &Response) -> Option<&'static str> {
    let value = response
        .evidence_link
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let Some(value) = value else {
        return (item.evidence_link == EvidenceLink::Required
            && !matches!(response.answer, Answer::NotObserved))
        .then_some("Add a link to supporting evidence.");
    };
    if item.evidence_link == EvidenceLink::Off {
        return Some("This question does not accept an evidence link.");
    }
    let valid = value.len() <= 2048
        && !value.chars().any(char::is_whitespace)
        && url::Url::parse(value).is_ok_and(|url| {
            matches!(url.scheme(), "http" | "https")
                && url.has_host()
                && url.username().is_empty()
                && url.password().is_none()
        });
    if valid {
        None
    } else {
        Some("Enter a valid HTTP or HTTPS evidence link of up to 2048 characters.")
    }
}

fn number(value: Decimal, maximum: Decimal, increment: Decimal) -> Result<Option<Decimal>, ()> {
    if value < Decimal::ZERO
        || value > maximum
        || value.checked_rem(increment) != Some(Decimal::ZERO)
    {
        return Err(());
    }
    Ok(Some(value / maximum * HUNDRED))
}

fn convert(item: &Indicator, answer: &Answer) -> Result<Option<Decimal>, ()> {
    match (&item.question, answer) {
        (_, Answer::NotObserved) if item.allow_not_observed => Ok(None),
        (Question::Rating { levels }, Answer::Rating(value)) => levels
            .iter()
            .find(|level| level.level == *value)
            .map(|level| level.score)
            .ok_or(()),
        (Question::Points { maximum, increment }, Answer::Points(value)) => {
            number(*value, *maximum, *increment)
        }
        (Question::Percentage { increment }, Answer::Percentage(value)) => {
            number(*value, HUNDRED, *increment)
        }
        (Question::YesNo { expected }, Answer::YesNo(value)) => Ok(expected.map(|target| {
            if *value == target {
                HUNDRED
            } else {
                Decimal::ZERO
            }
        })),
        (Question::LongText, Answer::LongText(value))
            if !value.trim().is_empty() && value.chars().count() <= 4000 =>
        {
            Ok(None)
        }
        (Question::SingleSelect { options, scores }, Answer::SingleSelect(value))
            if *value < options.len() =>
        {
            Ok(if item.scored { scores[*value] } else { None })
        }
        (
            Question::MultiSelect {
                options,
                credited_options,
            },
            Answer::MultiSelect(values),
        ) if (item.scored || !values.is_empty())
            && values.iter().all(|value| *value < options.len())
            && values
                .iter()
                .collect::<std::collections::HashSet<_>>()
                .len()
                == values.len() =>
        {
            Ok(if item.scored {
                let credited = credited_options
                    .iter()
                    .filter(|index| values.contains(index))
                    .count();
                Some(Decimal::from(credited) * HUNDRED / Decimal::from(credited_options.len()))
            } else {
                None
            })
        }
        _ => Err(()),
    }
}
