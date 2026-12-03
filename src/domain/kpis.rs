use std::collections::HashSet;

use chrono::NaiveDate;
use rust_decimal::Decimal;
use uuid::Uuid;

#[derive(Debug, PartialEq, Eq)]
pub struct Assignment {
    pub employee_id: Uuid,
    pub target_override: Option<Decimal>,
}

impl Assignment {
    pub fn effective_target(&self, default_target: Decimal) -> Decimal {
        self.target_override.unwrap_or(default_target)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Draft {
    pub progress_mode: Option<super::kpi_check_ins::ProgressMode>,
    pub name: String,
    pub description: String,
    pub unit: String,
    pub default_target: Decimal,
    pub starts_on: NaiveDate,
    pub ends_on: NaiveDate,
    pub assignments: Vec<Assignment>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum DraftIssue {
    NameRequired,
    UnitRequired,
    InvalidPeriod,
    DuplicateEmployee(Uuid),
}

impl Draft {
    pub fn validate(&self) -> Result<(), DraftIssue> {
        if self.name.trim().is_empty() {
            return Err(DraftIssue::NameRequired);
        }
        if self.unit.trim().is_empty() {
            return Err(DraftIssue::UnitRequired);
        }
        if self.ends_on < self.starts_on {
            return Err(DraftIssue::InvalidPeriod);
        }
        let mut employees = HashSet::new();
        for assignment in &self.assignments {
            if !employees.insert(assignment.employee_id) {
                return Err(DraftIssue::DuplicateEmployee(assignment.employee_id));
            }
        }
        Ok(())
    }
}
