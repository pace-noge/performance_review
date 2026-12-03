use std::future::Future;

use chrono::NaiveDate;
use rust_decimal::Decimal;
use uuid::Uuid;

use super::{access::CompanyContext, goal_assignments::BulkGoalError};
use crate::domain::{
    goals::{Direction, Measurement, NumericKind, ProgressUpdateMethod},
    kpi_check_ins::ProgressMode,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LegacyKpiStatus {
    Draft,
    Cleared,
    PendingApproval,
    Rejected,
}

pub struct OverlapCandidate {
    pub goal_id: Uuid,
    pub title: String,
    pub starts_on: NaiveDate,
    pub ends_on: NaiveDate,
}

pub struct MigrationPreviewItem {
    pub kpi_id: Uuid,
    pub name: String,
    pub employee_id: Option<Uuid>,
    pub employee_name: Option<String>,
    pub branch_id: Option<Uuid>,
    pub branch_name: Option<String>,
    pub status: LegacyKpiStatus,
    pub starts_on: NaiveDate,
    pub ends_on: NaiveDate,
    pub unit: String,
    pub target: Decimal,
    pub actual: Option<Decimal>,
    pub mode: ProgressMode,
    pub check_in_count: i64,
    pub pending_target_revision_id: Option<Uuid>,
    pub linked_goal_id: Option<Uuid>,
    pub overlaps: Vec<OverlapCandidate>,
}

pub struct MigrationPreview {
    pub items: Vec<MigrationPreviewItem>,
    pub has_more: bool,
}

pub trait LegacyKpiPreviewRepository {
    fn preview(
        &self,
        actor: &CompanyContext,
        offset: u32,
    ) -> impl Future<Output = Result<MigrationPreview, BulkGoalError>> + Send;
}

pub async fn preview(
    repo: &impl LegacyKpiPreviewRepository,
    actor: &CompanyContext,
    offset: u32,
) -> Result<MigrationPreview, BulkGoalError> {
    if !actor.policy.can_manage_company() {
        return Err(BulkGoalError::Forbidden);
    }
    repo.preview(actor, offset).await
}

#[derive(Clone, Copy)]
pub struct ImportClearedKpi {
    pub kpi_id: Uuid,
    pub employee_id: Uuid,
    pub confirm_new_goal: bool,
    pub existing_goal_id: Option<Uuid>,
    pub scoring: Option<LegacyKpiScoring>,
}

#[derive(Clone, Copy)]
pub struct LegacyKpiScoring {
    pub direction: Direction,
    pub baseline: Decimal,
}

impl LegacyKpiScoring {
    pub(crate) fn measurement(
        self,
        target: Decimal,
        mode: ProgressMode,
        unit: &str,
    ) -> Result<Measurement, BulkGoalError> {
        let (kind, update_method) = match mode {
            ProgressMode::LatestValue => (
                if matches!(
                    unit.trim().to_ascii_lowercase().as_str(),
                    "%" | "percent" | "percentage"
                ) {
                    NumericKind::Percentage
                } else {
                    NumericKind::Number
                },
                ProgressUpdateMethod::SetCurrentValue,
            ),
            // Legacy accumulated actuals start at zero.
            ProgressMode::Accumulate if self.baseline.is_zero() => {
                (NumericKind::Number, ProgressUpdateMethod::AddChange)
            }
            ProgressMode::Accumulate => return Err(BulkGoalError::LegacyInvalidScoring),
        };
        let measurement = Measurement::Numeric {
            kind,
            update_method,
            direction: self.direction,
            baseline: self.baseline,
            target,
        };
        measurement
            .validate()
            .map_err(|_| BulkGoalError::LegacyInvalidScoring)?;
        Ok(measurement)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct ImportedKpi {
    pub goal_id: Uuid,
    pub target: Decimal,
    pub actual: Option<Decimal>,
    pub check_in_count: i64,
}

pub trait LegacyKpiImportRepository {
    fn import_cleared(
        &self,
        actor: &CompanyContext,
        input: ImportClearedKpi,
    ) -> impl Future<Output = Result<ImportedKpi, BulkGoalError>> + Send;
}

pub async fn import_cleared(
    repo: &impl LegacyKpiImportRepository,
    actor: &CompanyContext,
    input: ImportClearedKpi,
) -> Result<ImportedKpi, BulkGoalError> {
    if !actor.policy.can_manage_company() {
        return Err(BulkGoalError::Forbidden);
    }
    if input.existing_goal_id.is_some() && input.scoring.is_some() {
        return Err(BulkGoalError::LegacyInvalidScoring);
    }
    repo.import_cleared(actor, input).await
}

pub trait LegacyKpiScoringRepository {
    fn configure_scoring(
        &self,
        actor: &CompanyContext,
        goal_id: Uuid,
        scoring: LegacyKpiScoring,
    ) -> impl Future<Output = Result<(), BulkGoalError>> + Send;
}

pub async fn configure_imported_scoring(
    repo: &impl LegacyKpiScoringRepository,
    actor: &CompanyContext,
    goal_id: Uuid,
    scoring: LegacyKpiScoring,
) -> Result<(), BulkGoalError> {
    if !actor.policy.can_manage_company() {
        return Err(BulkGoalError::Forbidden);
    }
    repo.configure_scoring(actor, goal_id, scoring).await
}

pub trait LegacyKpiCycleRepository {
    fn assign_cycle(
        &self,
        actor: &CompanyContext,
        goal_id: Uuid,
        cycle_id: Uuid,
    ) -> impl Future<Output = Result<(), BulkGoalError>> + Send;
}

pub async fn assign_imported_cycle(
    repo: &impl LegacyKpiCycleRepository,
    actor: &CompanyContext,
    goal_id: Uuid,
    cycle_id: Uuid,
) -> Result<(), BulkGoalError> {
    if !actor.policy.can_manage_company() {
        return Err(BulkGoalError::Forbidden);
    }
    repo.assign_cycle(actor, goal_id, cycle_id).await
}
