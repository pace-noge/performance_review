use std::collections::HashSet;

use rust_decimal::Decimal;
use uuid::Uuid;

use super::goals::{Alignment, GoalPeriod, Measurement};

#[derive(Debug, PartialEq, Eq)]
pub struct Recipient {
    pub employee_id: Uuid,
    pub target_override: Option<Decimal>,
    pub reviewer_override_id: Option<Uuid>,
    /// Omitted lists use the assignee. An explicit empty list grants no updater access.
    pub updater_ids: Option<Vec<Uuid>>,
}

impl Recipient {
    pub fn updaters(&self) -> &[Uuid] {
        self.updater_ids
            .as_deref()
            .unwrap_or(std::slice::from_ref(&self.employee_id))
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct BulkGoalDraft {
    pub alignment: Option<Alignment>,
    pub cycle_id: Option<Uuid>,
    pub title: String,
    pub description: String,
    pub period: GoalPeriod,
    pub measurement: Measurement,
    pub reviewer_id: Option<Uuid>,
    pub recipients: Vec<Recipient>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum BulkGoalIssue {
    InvalidTitle,
    InvalidDescription,
    InvalidPeriod,
    InvalidMeasurement,
    InvalidTarget(Uuid),
    DuplicateRecipient(Uuid),
    DuplicateUpdater(Uuid),
}

impl BulkGoalDraft {
    pub fn validate(&self) -> Result<(), BulkGoalIssue> {
        if self.title.trim().is_empty() || self.title.trim().chars().count() > 120 {
            return Err(BulkGoalIssue::InvalidTitle);
        }
        if self.description.chars().count() > 4000 {
            return Err(BulkGoalIssue::InvalidDescription);
        }
        self.period
            .validate()
            .map_err(|_| BulkGoalIssue::InvalidPeriod)?;
        if !matches!(self.measurement, Measurement::Numeric { .. })
            || self.measurement.validate().is_err()
        {
            return Err(BulkGoalIssue::InvalidMeasurement);
        }
        let mut recipients = HashSet::new();
        for recipient in &self.recipients {
            if !recipients.insert(recipient.employee_id) {
                return Err(BulkGoalIssue::DuplicateRecipient(recipient.employee_id));
            }
            let mut updaters = HashSet::new();
            if recipient.updaters().iter().any(|id| !updaters.insert(id)) {
                return Err(BulkGoalIssue::DuplicateUpdater(recipient.employee_id));
            }
            if self.measurement_for(recipient).validate().is_err() {
                return Err(BulkGoalIssue::InvalidTarget(recipient.employee_id));
            }
        }
        Ok(())
    }

    pub fn measurement_for(&self, recipient: &Recipient) -> Measurement {
        let mut measurement = self.measurement.clone();
        if let (Measurement::Numeric { target, .. }, Some(override_target)) =
            (&mut measurement, recipient.target_override)
        {
            *target = override_target;
        }
        measurement
    }
}
