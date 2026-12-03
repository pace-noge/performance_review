use super::review_cycles::ReviewPeriodInput;
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

#[derive(Clone, Deserialize, Serialize)]
pub struct PeriodRepeat {
    pub months: u32,
    pub interval_days: u32,
    pub name_template: String,
    pub lead_days: u32,
}

pub struct PeriodOccurrence {
    pub period: ReviewPeriodInput,
    pub generate_on: NaiveDate,
}

impl PeriodRepeat {
    fn schedule(&self, anchor: &ReviewPeriodInput) -> super::goal_cycles::CycleSchedule {
        super::goal_cycles::CycleSchedule {
            starts_on: anchor.evaluation_start,
            ends_on: anchor.evaluation_end,
            months: self.months,
            interval_days: self.interval_days,
        }
    }

    pub fn occurrence(&self, anchor: &ReviewPeriodInput, index: u32) -> Option<PeriodOccurrence> {
        if self.lead_days > 365 {
            return None;
        }
        let dates = self
            .schedule(anchor)
            .occurrence(&self.name_template, index)?;
        let mut config = anchor.config.clone();
        config.apply_legacy_goal_cycle();
        for stage in &mut config.stages {
            stage.opens_on = dates
                .ends_on
                .checked_add_signed(stage.opens_on - anchor.evaluation_end)?;
            stage.due_on = dates
                .ends_on
                .checked_add_signed(stage.due_on - anchor.evaluation_end)?;
        }
        if let Some(settings) = &mut config.role_settings {
            for role in settings {
                role.opens_on = dates
                    .ends_on
                    .checked_add_signed(role.opens_on - anchor.evaluation_end)?;
                role.due_on = dates
                    .ends_on
                    .checked_add_signed(role.due_on - anchor.evaluation_end)?;
            }
        }
        if let Some(window) = &mut config.peer_nomination {
            let shift = |date: NaiveDate| {
                dates
                    .ends_on
                    .checked_add_signed(date - anchor.evaluation_end)
            };
            window.opens_on = shift(window.opens_on)?;
            window.closes_on = shift(window.closes_on)?;
            window.approve_by = shift(window.approve_by)?;
        }
        let first_review = config
            .role_settings
            .as_ref()
            .map(|settings| settings.iter().map(|role| role.opens_on).min())
            .unwrap_or_else(|| config.stages.iter().map(|stage| stage.opens_on).min())?;
        let first_activity = config
            .peer_nomination
            .as_ref()
            .map_or(first_review, |window| first_review.min(window.opens_on));
        let generate_on =
            first_activity.checked_sub_days(chrono::Days::new(u64::from(self.lead_days)))?;
        Some(PeriodOccurrence {
            period: ReviewPeriodInput {
                name: dates.name,
                evaluation_start: dates.starts_on,
                evaluation_end: dates.ends_on,
                config,
            },
            generate_on,
        })
    }

    pub fn preview(
        &self,
        anchor: &ReviewPeriodInput,
        first: u32,
        count: u32,
    ) -> Option<Vec<PeriodOccurrence>> {
        self.schedule(anchor)
            .preview(&self.name_template, first, count)?;
        (first..first.checked_add(count)?)
            .map(|index| self.occurrence(anchor, index))
            .collect()
    }
}
