use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::review_templates::{HUNDRED, ReviewerRole, ScoreBand, ValidationIssue};

#[derive(Clone, Deserialize, Serialize)]
pub struct RoleTemplate {
    pub role: ReviewerRole,
    pub template_id: Uuid,
    pub version: i32,
}

#[derive(Clone, Default, Deserialize, Serialize)]
pub struct CycleDefaults {
    pub employees: Vec<Uuid>,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct ReviewCycleInput {
    pub name: String,
    pub defaults: CycleDefaults,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SubmissionOrder {
    Parallel,
    InOrder,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Stage {
    pub opens_on: NaiveDate,
    pub due_on: NaiveDate,
    pub roles: Vec<ReviewerRole>,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct PeriodConfig {
    pub employees: Vec<Uuid>,
    pub roles: Vec<RoleTemplate>,
    pub order: SubmissionOrder,
    pub stages: Vec<Stage>,
    #[serde(default)]
    pub role_settings: Option<Vec<RoleSettings>>,
    #[serde(default)]
    pub goal_cycle_id: Option<Uuid>,
    #[serde(default)]
    pub final_legend: Option<Vec<ScoreBand>>,
    #[serde(default)]
    pub peer_nomination: Option<PeerNominationWindow>,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct PeerNominationWindow {
    pub opens_on: NaiveDate,
    pub closes_on: NaiveDate,
    pub approve_by: NaiveDate,
    pub min_peers: u16,
    pub max_peers: u16,
}

#[derive(Clone, Copy, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GoalMode {
    #[default]
    Off,
    Context,
    Score,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct RoleSettings {
    pub role: ReviewerRole,
    pub opens_on: NaiveDate,
    pub due_on: NaiveDate,
    pub goal_mode: GoalMode,
    #[serde(default)]
    pub goal_cycle_id: Option<Uuid>,
    pub goal_weight: Option<Decimal>,
    pub role_weight: Option<Decimal>,
}

impl PeriodConfig {
    pub fn role_window(&self, role: ReviewerRole) -> Option<(NaiveDate, NaiveDate)> {
        self.role_settings
            .as_ref()
            .and_then(|settings| settings.iter().find(|setting| setting.role == role))
            .map(|setting| (setting.opens_on, setting.due_on))
            .or_else(|| {
                self.stages
                    .iter()
                    .find(|stage| stage.roles.contains(&role))
                    .map(|stage| (stage.opens_on, stage.due_on))
            })
    }

    pub fn apply_legacy_goal_cycle(&mut self) {
        let Some(settings) = &mut self.role_settings else {
            return;
        };
        let legacy = self.goal_cycle_id.take();
        for row in settings
            .iter_mut()
            .filter(|row| row.goal_mode != GoalMode::Off)
        {
            row.goal_cycle_id = row.goal_cycle_id.or(legacy);
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
pub struct ReviewPeriodInput {
    pub name: String,
    pub evaluation_start: NaiveDate,
    pub evaluation_end: NaiveDate,
    pub config: PeriodConfig,
}

fn unique<T: Eq + std::hash::Hash>(items: impl IntoIterator<Item = T>) -> bool {
    let mut seen = std::collections::HashSet::new();
    items.into_iter().all(|item| seen.insert(item))
}

pub fn validate_setup(
    name: &str,
    employees: &[Uuid],
    roles: &[RoleTemplate],
) -> Vec<ValidationIssue> {
    let mut issues = Vec::new();
    if name.trim().is_empty() || name.trim().chars().count() > 120 {
        issues.push(ValidationIssue {
            field: "name".into(),
            message: "Enter a name of up to 120 characters.",
        });
    }
    if !unique(employees) {
        issues.push(ValidationIssue {
            field: "employees".into(),
            message: "Select each employee once.",
        });
    }
    if !unique(roles.iter().map(|choice| choice.role))
        || roles.iter().any(|choice| choice.version <= 0)
    {
        issues.push(ValidationIssue {
            field: "roles".into(),
            message: "Select one published template version per reviewer role.",
        });
    }
    issues
}

pub fn validate_period(period: &ReviewPeriodInput) -> Vec<ValidationIssue> {
    let config = &period.config;
    let mut issues = validate_setup(&period.name, &config.employees, &config.roles);
    if period.evaluation_start > period.evaluation_end {
        issues.push(ValidationIssue {
            field: "evaluation_end".into(),
            message: "The evaluation end must be on or after its start.",
        });
    }
    if matches!(config.order, SubmissionOrder::Parallel) && config.stages.len() > 1 {
        issues.push(ValidationIssue {
            field: "stages".into(),
            message: "Use one shared stage for parallel submissions.",
        });
    }
    let roles: Vec<_> = config
        .stages
        .iter()
        .flat_map(|stage| stage.roles.iter().copied())
        .collect();
    if config
        .stages
        .iter()
        .any(|stage| stage.opens_on > stage.due_on || stage.roles.is_empty())
        || roles.len() != config.roles.len()
        || !unique(&roles)
        || roles
            .iter()
            .any(|role| !config.roles.iter().any(|choice| choice.role == *role))
    {
        issues.push(ValidationIssue {
            field: "stages".into(),
            message: "Give each enabled role one stage with a valid submission window.",
        });
    }
    if let Some(window) = &config.peer_nomination {
        let peer_opens = config
            .role_window(ReviewerRole::Peer)
            .map(|(opens, _)| opens);
        if window.opens_on > window.closes_on
            || window.closes_on > window.approve_by
            || peer_opens.is_none_or(|opens| window.approve_by > opens)
            || window.min_peers == 0
            || window.max_peers < window.min_peers
            || window.max_peers > 20
        {
            issues.push(ValidationIssue {
                field:"peer_nomination".into(),
                message:"Enable Peer and set an ordered nomination and approval window before feedback opens. Select between 1 and 20 peers.",
            });
        }
    }
    validate_policy(config, &mut issues);
    issues
}

fn validate_policy(config: &PeriodConfig, issues: &mut Vec<ValidationIssue>) {
    let mut reject = |field: &str, message| {
        issues.push(ValidationIssue {
            field: field.into(),
            message,
        })
    };
    let Some(settings) = &config.role_settings else {
        if config.goal_cycle_id.is_some() || config.final_legend.is_some() {
            reject(
                "role_settings",
                "Configure the enabled roles before adding goals or a final score.",
            );
        }
        return;
    };
    if settings.len() != config.roles.len()
        || !unique(settings.iter().map(|row| row.role))
        || settings.iter().any(|row| {
            row.opens_on > row.due_on || !config.roles.iter().any(|choice| choice.role == row.role)
        })
    {
        reject(
            "role_settings",
            "Give each enabled role a valid submission window.",
        );
    }
    if settings.iter().any(|row| {
        row.goal_mode != GoalMode::Off && row.goal_cycle_id.or(config.goal_cycle_id).is_none()
    }) {
        reject(
            "goal_cycle_id",
            "Select a goal cycle for every reviewer role that includes goals.",
        );
    }
    if settings
        .iter()
        .filter(|row| row.goal_mode == GoalMode::Score)
        .count()
        > 1
    {
        reject(
            "role_settings",
            "Only one role can include goal results in scoring.",
        );
    }
    if settings.iter().any(|row| match row.goal_mode {
        GoalMode::Score => {
            !row.goal_weight
                .is_some_and(|value| value > Decimal::ZERO && value < HUNDRED)
                || row.role_weight.is_none()
                || config.final_legend.is_none()
        }
        _ => row.goal_weight.is_some(),
    }) {
        reject(
            "goal_weight",
            "Scored goals need a positive role weight and a goal share strictly between 0% and 100%.",
        );
    }
    let roles = settings
        .iter()
        .filter_map(|row| row.role_weight)
        .collect::<Vec<_>>();
    if let Some(legend) = &config.final_legend {
        if !roles
            .iter()
            .all(|value| *value > Decimal::ZERO && *value <= HUNDRED)
            || roles.iter().sum::<Decimal>() != HUNDRED
        {
            reject(
                "role_weight",
                "Scored role weights must be positive and total 100%.",
            );
        }
        if legend.first().map(|band| band.minimum) != Some(Decimal::ZERO)
            || legend.iter().any(|band| {
                band.minimum > HUNDRED
                    || band.minimum.scale() > 2
                    || band.label.trim().is_empty()
                    || band.label.chars().count() > 100
                    || band.description.chars().count() > 4000
            })
            || legend
                .windows(2)
                .any(|pair| pair[0].minimum >= pair[1].minimum)
        {
            reject(
                "final_legend",
                "Start the final legend at 0 and use strictly increasing cutoffs up to 100.",
            );
        }
    } else if !roles.is_empty() {
        reject(
            "role_weight",
            "Enable combined scoring before assigning role weights.",
        );
    }
}
