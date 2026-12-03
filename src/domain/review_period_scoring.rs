use super::{
    review_cycles::{GoalMode, PeriodConfig},
    review_templates::{HUNDRED, ReviewerRole, ScoreBand},
};
use rust_decimal::{Decimal, RoundingStrategy};
use serde::{Deserialize, Serialize};

pub enum PeriodScore<'a> {
    Off,
    Incomplete,
    Complete { total: Decimal, band: &'a ScoreBand },
}

#[derive(Deserialize, Serialize)]
pub struct RoleScore {
    pub role: ReviewerRole,
    pub weight: Option<Decimal>,
    pub questionnaire_average: Option<Decimal>,
    pub questionnaires: usize,
    pub goal_weight: Option<Decimal>,
    pub goal_average: Option<Decimal>,
    pub score: Option<Decimal>,
    pub missing: Vec<MissingInput>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MissingInput {
    Questionnaire,
    Goals,
}

fn mean(values: impl Iterator<Item = Decimal>) -> (Option<Decimal>, usize) {
    let (sum, count) = values.fold((Decimal::ZERO, 0), |(sum, count), value| {
        (sum + value, count + 1)
    });
    ((count != 0).then(|| sum / Decimal::from(count)), count)
}

pub fn role_breakdown(
    config: &PeriodConfig,
    submissions: &[(ReviewerRole, Decimal)],
    goal_scores: &[Decimal],
) -> Vec<RoleScore> {
    config
        .roles
        .iter()
        .map(|role| {
            let settings = config
                .role_settings
                .iter()
                .flatten()
                .find(|row| row.role == role.role);
            let weight = settings.and_then(|row| row.role_weight);
            let uses_goals = settings.is_some_and(|row| row.goal_mode == GoalMode::Score);
            let goal_weight = settings
                .filter(|_| uses_goals)
                .and_then(|row| row.goal_weight);
            let (questionnaire_average, questionnaires) = mean(
                submissions
                    .iter()
                    .filter(|(key, _)| *key == role.role)
                    .map(|(_, value)| *value),
            );
            let goal_average = uses_goals
                .then(|| mean(goal_scores.iter().copied()).0)
                .flatten();
            let score = if uses_goals {
                questionnaire_average
                    .zip(goal_average)
                    .zip(goal_weight)
                    .map(|((questionnaire, goals), weight)| {
                        (questionnaire * (HUNDRED - weight) + goals * weight) / HUNDRED
                    })
            } else {
                questionnaire_average
            };
            let mut missing = Vec::new();
            if weight.is_some() && questionnaire_average.is_none() {
                missing.push(MissingInput::Questionnaire);
            }
            if uses_goals && (goal_average.is_none() || goal_weight.is_none()) {
                missing.push(MissingInput::Goals);
            }
            RoleScore {
                role: role.role,
                weight,
                questionnaire_average,
                questionnaires,
                goal_weight,
                goal_average,
                score,
                missing,
            }
        })
        .collect()
}

pub fn combine_breakdown<'a>(config: &'a PeriodConfig, roles: &[RoleScore]) -> PeriodScore<'a> {
    let (Some(legend), Some(_)) = (&config.final_legend, &config.role_settings) else {
        return PeriodScore::Off;
    };
    let mut total = Decimal::ZERO;
    for role in roles {
        let Some(weight) = role.weight else { continue };
        let Some(score) = role.score else {
            return PeriodScore::Incomplete;
        };
        total += score * weight;
    }
    let total = (total / HUNDRED).round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero);
    match legend.iter().rev().find(|band| total >= band.minimum) {
        Some(band) => PeriodScore::Complete { total, band },
        None => PeriodScore::Incomplete,
    }
}

/// Use completed questionnaires and eligible goals from the scoring role's cycle.
pub fn combined_score<'a>(
    config: &'a PeriodConfig,
    submissions: &[(ReviewerRole, Decimal)],
    goal_scores: &[Decimal],
) -> PeriodScore<'a> {
    combine_breakdown(config, &role_breakdown(config, submissions, goal_scores))
}
