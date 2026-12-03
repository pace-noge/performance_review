use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewerRole {
    SelfReview,
    Peer,
    Manager,
    Evaluator,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewPurpose {
    SelfReview,
    PeerReview,
    Evaluation,
    Competency,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(try_from = "String")]
pub struct LegendColor(String);

impl TryFrom<String> for LegendColor {
    type Error = &'static str;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        let rgb = value
            .strip_prefix('#')
            .is_some_and(|hex| hex.len() == 6 && hex.bytes().all(|byte| byte.is_ascii_hexdigit()));
        if rgb
            || matches!(
                value.as_str(),
                "red" | "amber" | "blue" | "teal" | "purple" | "gray"
            )
        {
            Ok(Self(value))
        } else {
            Err("Use a six-digit hex color such as #2563EB.")
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct RatingLevel {
    pub level: u16,
    pub label: String,
    pub description: String,
    pub color: LegendColor,
    pub score: Option<Decimal>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ScoreBand {
    pub minimum: Decimal,
    pub label: String,
    pub description: String,
    pub color: LegendColor,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Question {
    Rating {
        levels: Vec<RatingLevel>,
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
        scores: Vec<Option<Decimal>>,
    },
    MultiSelect {
        options: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        credited_options: Vec<usize>,
    },
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceLink {
    #[default]
    Off,
    Optional,
    Required,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Indicator {
    pub id: Uuid,
    pub name: String,
    pub prompt: String,
    pub guidance: String,
    pub question: Question,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub roles: Vec<ReviewerRole>,
    pub required: bool,
    pub allow_not_observed: bool,
    pub require_comment: bool,
    #[serde(default)]
    pub evidence_link: EvidenceLink,
    pub scored: bool,
    pub weight: Option<Decimal>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Category {
    pub id: Uuid,
    pub name: String,
    pub weight: Option<Decimal>,
    pub indicators: Vec<Indicator>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Template {
    pub name: String,
    pub instructions: String,
    pub purpose: ReviewPurpose,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scored_roles: Vec<ReviewerRole>,
    // Older versions assigned questions and scoring by reviewer role.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scoring_enabled: Option<bool>,
    pub categories: Vec<Category>,
    pub legend: Vec<ScoreBand>,
    pub show_numeric_score: bool,
}

impl Template {
    pub fn uses_custom_category_weights(&self) -> bool {
        self.categories
            .iter()
            .any(|category| category.weight.is_some())
    }

    pub fn is_legacy(&self) -> bool {
        self.scoring_enabled.is_none()
    }

    pub fn includes_indicator(&self, indicator: &Indicator, role: ReviewerRole) -> bool {
        !self.is_legacy() || indicator.roles.contains(&role)
    }

    pub fn scores_submission(&self, role: ReviewerRole) -> bool {
        self.scoring_enabled
            .unwrap_or_else(|| self.scored_roles.contains(&role))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValidationIssue {
    pub field: String,
    pub message: &'static str,
}

pub const HUNDRED: Decimal = Decimal::ONE_HUNDRED;

fn text(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.chars().count() <= max
}

fn unique_roles(roles: &[ReviewerRole]) -> bool {
    let mut seen = std::collections::HashSet::new();
    roles.iter().all(|role| seen.insert(role))
}

fn valid_weight(weight: Decimal) -> bool {
    weight > Decimal::ZERO && weight <= HUNDRED
}

fn valid_increment(maximum: Decimal, increment: Decimal) -> bool {
    maximum > Decimal::ZERO
        && maximum <= Decimal::from(1_000_000)
        && increment > Decimal::ZERO
        && increment <= maximum
        && maximum.checked_rem(increment) == Some(Decimal::ZERO)
}

pub fn validate(template: &Template) -> Vec<ValidationIssue> {
    let mut issues = Vec::new();
    let mut reject = |field: String, message| issues.push(ValidationIssue { field, message });
    if !text(&template.name, 120) {
        reject("name".into(), "Enter a name of up to 120 characters.");
    }
    if template.instructions.chars().count() > 4000 {
        reject("instructions".into(), "Use at most 4000 characters.");
    }
    if template.is_legacy() && !unique_roles(&template.scored_roles) {
        reject("scored_roles".into(), "Select each scored role once.");
    }
    if template.categories.is_empty() || template.categories.len() > 30 {
        reject("categories".into(), "Add between 1 and 30 categories.");
    }
    let scoring = template
        .scoring_enabled
        .unwrap_or(!template.scored_roles.is_empty());
    let weights: Vec<_> = template
        .categories
        .iter()
        .filter_map(|category| category.weight)
        .collect();
    let custom_weights = template.uses_custom_category_weights();
    if scoring
        && custom_weights
        && (!weights.iter().all(|weight| valid_weight(*weight))
            || weights.iter().sum::<Decimal>() != HUNDRED)
    {
        reject(
            "categories".into(),
            "Scored category weights must be positive and total 100%.",
        );
    } else if !scoring && !weights.is_empty() {
        reject(
            "categories".into(),
            "Enable scoring before assigning category weights.",
        );
    }
    if scoring
        && !template
            .categories
            .iter()
            .any(|category| category.indicators.iter().any(|item| item.scored))
    {
        reject(
            "categories".into(),
            "Turn on “Include in score” for at least one indicator, or turn off template scoring.",
        );
    }
    if scoring
        && (template.legend.first().map(|band| band.minimum) != Some(Decimal::ZERO)
            || template.legend.iter().any(|band| {
                !text(&band.label, 100) || band.minimum > HUNDRED || band.minimum.scale() > 2
            })
            || template
                .legend
                .windows(2)
                .any(|bands| bands[0].minimum >= bands[1].minimum))
    {
        reject(
            "legend".into(),
            "Start at 0 and use unique increasing cutoffs up to 100.",
        );
    }
    let mut ids = std::collections::HashSet::new();
    for (category_index, category) in template.categories.iter().enumerate() {
        let path = format!("categories.{category_index}");
        if !ids.insert(category.id)
            || !text(&category.name, 120)
            || category.indicators.is_empty()
            || category.indicators.len() > 100
        {
            reject(
                path.clone(),
                "Give this category a unique ID, a name, and 1–100 indicators.",
            );
        }
        let scored: Vec<_> = category
            .indicators
            .iter()
            .filter(|item| item.scored)
            .collect();
        if category.weight.is_some() || (!custom_weights && !scored.is_empty()) {
            if scored.is_empty() {
                reject(
                    path.clone(),
                    "Add a scored indicator to each weighted category.",
                );
            } else if template.is_legacy()
                && template
                    .scored_roles
                    .iter()
                    .any(|role| !scored.iter().any(|item| item.roles.contains(role)))
            {
                reject(
                    path.clone(),
                    "Add a scored indicator for every scored reviewer role in this category.",
                );
            }
            if scored.iter().any(|item| item.weight.is_some())
                && (!scored
                    .iter()
                    .all(|item| item.weight.is_some_and(valid_weight))
                    || scored
                        .iter()
                        .filter_map(|item| item.weight)
                        .sum::<Decimal>()
                        != HUNDRED)
            {
                reject(
                    path.clone(),
                    "Use equal indicator weights or assign custom weights totaling 100%.",
                );
            }
        } else if !scored.is_empty() {
            reject(
                path.clone(),
                "Enter a weight for this scored category, or clear all category weights to use equal weights.",
            );
        }
        for (indicator_index, indicator) in category.indicators.iter().enumerate() {
            let field = format!("{path}.indicators.{indicator_index}");
            if !ids.insert(indicator.id) {
                reject(
                    field.clone(),
                    "This indicator ID is duplicated. Remove and re-add the duplicate indicator.",
                );
            }
            if !text(&indicator.name, 120) {
                reject(
                    format!("{field}.name"),
                    "Enter an indicator name of up to 120 characters.",
                );
            }
            if !text(&indicator.prompt, 4000) {
                reject(
                    format!("{field}.prompt"),
                    "Enter the question text, up to 4000 characters.",
                );
            }
            if indicator.guidance.chars().count() > 4000 {
                reject(
                    format!("{field}.guidance"),
                    "Keep the guidance to 4000 characters or fewer.",
                );
            }
            if template.is_legacy()
                && (indicator.roles.is_empty() || !unique_roles(&indicator.roles))
            {
                reject(field.clone(), "Select at least one distinct reviewer role.");
            }
            if (!indicator.scored && indicator.weight.is_some())
                || (indicator.scored && !scoring)
                || (template.is_legacy()
                    && indicator.scored
                    && !indicator
                        .roles
                        .iter()
                        .any(|role| template.scored_roles.contains(role)))
            {
                reject(
                    field.clone(),
                    "Enable scoring before setting a scored indicator or a weight.",
                );
            }
            if let Some((field_suffix, message)) =
                answer_issue(&indicator.question, indicator.scored)
            {
                reject(format!("{field}.question.{field_suffix}"), message);
            }
        }
    }
    issues
}

fn answer_issue(question: &Question, scored: bool) -> Option<(&'static str, &'static str)> {
    match question {
        Question::Rating { levels } => {
            rating_levels_issue(levels, scored).map(|message| ("levels", message))
        }
        Question::Points { maximum, .. }
            if *maximum <= Decimal::ZERO || *maximum > Decimal::from(1_000_000) =>
        {
            Some((
                "maximum",
                "Enter maximum points greater than 0 and at most 1,000,000.",
            ))
        }
        Question::Points { maximum, increment } if !valid_increment(*maximum, *increment) => {
            Some((
                "increment",
                "Enter a positive increment that divides the maximum points evenly. For example, use 1 with a maximum of 20.",
            ))
        }
        Question::Percentage { increment } if !valid_increment(HUNDRED, *increment) => Some((
            "increment",
            "Enter a positive increment that divides 100 evenly.",
        )),
        Question::YesNo { expected: None } if scored => {
            Some(("expected", "Choose the answer that earns credit."))
        }
        Question::LongText if scored => Some((
            "type",
            "Long text is feedback only. Turn off scoring for this indicator.",
        )),
        Question::SingleSelect { options, .. } | Question::MultiSelect { options, .. }
            if !valid_options(options) =>
        {
            Some((
                "options",
                "Enter between 2 and 50 distinct answer options of up to 120 characters each.",
            ))
        }
        Question::SingleSelect { options, scores }
            if scored
                && (scores.len() != options.len()
                    || scores.iter().any(|value| {
                        !value.is_some_and(|value| (Decimal::ZERO..=HUNDRED).contains(&value))
                    })) =>
        {
            Some((
                "scores",
                "Enter a score between 0 and 100 for every answer option.",
            ))
        }
        Question::MultiSelect {
            options,
            credited_options,
        } if scored
            && (credited_options.is_empty()
                || credited_options.iter().any(|index| *index >= options.len())
                || credited_options
                    .iter()
                    .collect::<std::collections::HashSet<_>>()
                    .len()
                    != credited_options.len()) =>
        {
            Some((
                "credited_options",
                "Mark at least one valid answer option that earns credit.",
            ))
        }
        _ => None,
    }
}

fn valid_options(options: &[String]) -> bool {
    let mut labels = std::collections::HashSet::new();
    (2..=50).contains(&options.len())
        && options
            .iter()
            .all(|label| text(label, 120) && labels.insert(label.trim().to_lowercase()))
}

pub fn validate_levels(levels: &[RatingLevel], scored: bool) -> bool {
    rating_levels_issue(levels, scored).is_none()
}

fn rating_levels_issue(levels: &[RatingLevel], scored: bool) -> Option<&'static str> {
    if !(2..=20).contains(&levels.len()) {
        Some("Add between 2 and 20 rating levels.")
    } else if levels.iter().any(|level| level.level == 0)
        || levels.windows(2).any(|pair| pair[0].level >= pair[1].level)
    {
        Some("Use positive rating level numbers in increasing order, without repeats.")
    } else if levels
        .iter()
        .any(|level| level.label.chars().count() > 100 || level.description.chars().count() > 4000)
    {
        Some("Keep rating labels within 100 characters and descriptions within 4000 characters.")
    } else if scored && levels.iter().any(|level| level.score.is_none()) {
        Some("Enter a score out of 100 for every rating level.")
    } else if levels.iter().any(|level| {
        level
            .score
            .is_some_and(|score| !(Decimal::ZERO..=HUNDRED).contains(&score))
    }) {
        Some("Enter rating scores between 0 and 100.")
    } else if scored && levels.windows(2).any(|pair| pair[0].score > pair[1].score) {
        Some("Rating scores must stay the same or increase as the rating level rises.")
    } else {
        None
    }
}
