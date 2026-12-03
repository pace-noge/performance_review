use std::{collections::HashSet, future::Future};

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::domain::goals::{
    GoalError, GoalPeriod, GoalType, MeasureValue, Measurement, ProgressUpdateMethod,
    RepeatFrequency,
};

use crate::domain::goal_health::{GoalHealth, HealthStatus, HealthThresholds};

use super::access::{AccessError, CompanyContext};

pub use crate::domain::goals::Alignment;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct KeyResultDefinition {
    pub title: String,
    pub measurement: Option<Measurement>,
    pub updater_employee_id: Option<Uuid>,
    #[serde(default)]
    pub updater_employee_ids: Vec<Uuid>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct GoalClassification {
    pub category_id: Uuid,
    pub subcategory_id: Option<Uuid>,
}

pub struct GoalCategory {
    pub id: Uuid,
    pub parent_id: Option<Uuid>,
    pub name: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct GoalDefinition {
    #[serde(default)]
    pub cycle_id: Option<Uuid>,
    #[serde(default)]
    pub classification: Option<GoalClassification>,
    #[serde(default)]
    pub measurement: Option<Measurement>,
    #[serde(default)]
    pub updater_employee_ids: Vec<Uuid>,
    #[serde(default)]
    pub repeat: Option<RepeatFrequency>,
    pub owner_id: Uuid,
    pub goal_type: GoalType,
    pub title: String,
    pub description: String,
    pub period: GoalPeriod,
    pub alignment: Option<Alignment>,
    pub results: Vec<KeyResultDefinition>,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct RecordProgress {
    #[serde(default)]
    pub effective_date: Option<NaiveDate>,
    #[serde(default)]
    pub update_method: ProgressUpdateMethod,
    pub goal_id: Uuid,
    pub key_result_id: Uuid,
    pub expected_revision: i64,
    pub value: MeasureValue,
    pub note: String,
}

#[derive(Debug)]
pub struct GoalSummary {
    pub goal_id: Uuid,
    pub progress: Option<Decimal>,
    pub contributor_count: i64,
}

#[derive(Debug)]
pub enum GoalWriteError {
    CloseoutConflict,
    Forbidden,
    NotFound,
    Invalid,
    InvalidAlignment,
    InvalidCategory,
    ResultInUse,
    ProgressFromChildren,
    EffectiveDateRequired,
    InvalidEffectiveDate,
    InvalidApprovalPolicy,
    OutsidePeriod,
    VersionConflict,
    Measurement(GoalError),
    Storage(AccessError),
}

pub struct GoalCreationOptions {
    pub categories: Vec<GoalCategory>,
    pub employee_id: Option<Uuid>,
    pub employees: Vec<GoalEmployeeChoice>,
    pub parents: Vec<GoalParentChoice>,
}

pub struct GoalEmployeeChoice {
    pub id: Uuid,
    pub name: String,
    pub can_be_owner: bool,
}

pub struct GoalParentChoice {
    pub id: Uuid,
    pub title: String,
    pub goal_type: GoalType,
    pub period: GoalPeriod,
    pub results: Vec<(Uuid, String)>,
}

pub struct GoalListFilter {
    pub cycle_id: Option<Uuid>,
    pub needs_closeout: bool,
    pub goal_type: Option<GoalType>,
    pub parent_goal_id: Option<Uuid>,
    pub search: String,
    pub mine: bool,
    pub responsibilities: bool,
    pub needs_update: bool,
    pub offset: u32,
}

pub struct GoalListItem {
    pub health: Option<GoalHealth>,
    pub closed: bool,
    pub has_children: bool,
    pub id: Uuid,
    pub title: String,
    pub owner_name: String,
    pub goal_type: GoalType,
    pub period: GoalPeriod,
    pub progress: Option<Decimal>,
    pub can_update: bool,
    pub can_edit: bool,
}

pub struct GoalList {
    pub today: NaiveDate,
    pub items: Vec<GoalListItem>,
    pub has_more: bool,
}

pub struct EditableMeasurement {
    pub legacy_measurement: Option<LegacyGoalMeasurement>,
    pub requires_effective_date: bool,
    pub starts_on: NaiveDate,
    pub today: NaiveDate,
    pub goal_id: Uuid,
    pub result_id: Uuid,
    pub goal_title: String,
    pub result_title: Option<String>,
    pub measurement: Option<Measurement>,
    pub current: Option<MeasureValue>,
    pub progress: Option<Decimal>,
    pub revision: i64,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct GoalResultEdit {
    pub id: Option<Uuid>,
    pub title: String,
    pub standalone: bool,
    pub measurement: Option<Measurement>,
    pub updater_employee_ids: Vec<Uuid>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct GoalEdit {
    #[serde(default)]
    pub cycle_id: Option<Uuid>,
    #[serde(default)]
    pub classification: Option<GoalClassification>,
    pub goal_id: Uuid,
    pub expected_version: i64,
    pub title: String,
    pub description: String,
    pub owner_id: Uuid,
    pub period: GoalPeriod,
    pub alignment: Option<Alignment>,
    #[serde(default)]
    pub results: Option<Vec<GoalResultEdit>>,
}

#[derive(Clone, Copy, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GoalOutcome {
    Achieved,
    PartiallyAchieved,
    Missed,
    Dropped,
}
impl GoalOutcome {
    pub fn key(self) -> &'static str {
        match self {
            Self::Achieved => "achieved",
            Self::PartiallyAchieved => "partially_achieved",
            Self::Missed => "missed",
            Self::Dropped => "dropped",
        }
    }
}

pub struct GoalCloseout {
    pub outcome: String,
    pub note: String,
    pub closed_at: chrono::DateTime<chrono::Utc>,
}
pub struct HealthCheckIn {
    pub status: Option<HealthStatus>,
    pub note: String,
    pub recorded_at: chrono::DateTime<chrono::Utc>,
}

pub struct LegacyGoalMeasurement {
    pub unit: String,
    pub target: Decimal,
    pub actual: Option<Decimal>,
    pub mode: crate::domain::kpi_check_ins::ProgressMode,
}

pub struct GoalDetail {
    pub legacy_measurement: Option<LegacyGoalMeasurement>,
    pub health: Option<GoalHealth>,
    pub health_history: Vec<HealthCheckIn>,
    pub can_check_in: bool,
    pub closeout: Option<GoalCloseout>,
    pub category_name: Option<String>,
    pub subcategory_name: Option<String>,
    pub definition: GoalDefinition,
    pub version: i64,
    pub owner_name: String,
    pub parent_title: Option<String>,
    pub parent_result_title: Option<String>,
    pub progress: Option<Decimal>,
    pub can_edit: bool,
    pub can_edit_measurements: bool,
    pub results: Vec<GoalDetailResult>,
    pub history: Vec<GoalHistoryItem>,
}

pub struct GoalDetailResult {
    pub from_children: bool,
    pub id: Uuid,
    pub in_use: bool,
    pub updater_employee_ids: Vec<Uuid>,
    pub title: String,
    pub standalone: bool,
    pub measurement: Option<Measurement>,
    pub progress: Option<Decimal>,
}

pub struct GoalHistoryItem {
    pub effective_date: NaiveDate,
    pub change: Option<MeasureValue>,
    pub title: String,
    pub submitted_on: NaiveDate,
    pub value: MeasureValue,
    pub note: String,
}

pub struct GoalCycle {
    pub id: Uuid,
    pub name: String,
    pub starts_on: NaiveDate,
    pub ends_on: NaiveDate,
    pub archived: bool,
}

pub trait GoalReadRepository {
    fn health_settings(
        &self,
        actor: &CompanyContext,
    ) -> impl Future<Output = Result<HealthThresholds, GoalWriteError>> + Send;

    fn cycles(
        &self,
        actor: &CompanyContext,
    ) -> impl Future<Output = Result<Vec<GoalCycle>, GoalWriteError>> + Send;

    fn detail(
        &self,
        actor: &CompanyContext,
        id: Uuid,
    ) -> impl Future<Output = Result<GoalDetail, GoalWriteError>> + Send;

    fn editable_measurements(
        &self,
        actor: &CompanyContext,
        goal: Option<Uuid>,
    ) -> impl Future<Output = Result<Vec<EditableMeasurement>, GoalWriteError>> + Send;

    fn list(
        &self,
        actor: &CompanyContext,
        filter: GoalListFilter,
    ) -> impl Future<Output = Result<GoalList, GoalWriteError>> + Send;

    fn creation_options(
        &self,
        actor: &CompanyContext,
    ) -> impl Future<Output = Result<GoalCreationOptions, GoalWriteError>> + Send;

    fn summary(
        &self,
        actor: &CompanyContext,
        id: Uuid,
    ) -> impl Future<Output = Result<GoalSummary, GoalWriteError>> + Send;
}

pub trait GoalWriteRepository {
    fn check_in(
        &self,
        actor: &CompanyContext,
        goal: Uuid,
        status: Option<HealthStatus>,
        note: String,
    ) -> impl Future<Output = Result<(), GoalWriteError>> + Send;

    fn save_health_settings(
        &self,
        actor: &CompanyContext,
        settings: HealthThresholds,
    ) -> impl Future<Output = Result<(), GoalWriteError>> + Send;

    fn create_cycle(
        &self,
        actor: &CompanyContext,
        name: String,
        period: GoalPeriod,
    ) -> impl Future<Output = Result<(), GoalWriteError>> + Send;

    fn archive_cycle(
        &self,
        actor: &CompanyContext,
        id: Uuid,
    ) -> impl Future<Output = Result<(), GoalWriteError>> + Send;

    fn close(
        &self,
        actor: &CompanyContext,
        goal: Uuid,
        outcome: GoalOutcome,
        note: String,
    ) -> impl Future<Output = Result<(), GoalWriteError>> + Send;

    fn create_approved(
        &self,
        actor: &CompanyContext,
        definition: GoalDefinition,
    ) -> impl Future<Output = Result<Uuid, GoalWriteError>> + Send;

    fn record_approved(
        &self,
        actor: &CompanyContext,
        update: RecordProgress,
    ) -> impl Future<Output = Result<i64, GoalWriteError>> + Send;
}

pub async fn create_approved_goal(
    repository: &impl GoalWriteRepository,
    actor: &CompanyContext,
    definition: GoalDefinition,
) -> Result<Uuid, GoalWriteError> {
    repository
        .create_approved(actor, validate_definition(definition)?)
        .await
}

pub(super) fn validate_definition(
    mut definition: GoalDefinition,
) -> Result<GoalDefinition, GoalWriteError> {
    definition
        .period
        .validate()
        .map_err(GoalWriteError::Measurement)?;
    definition.title = definition.title.trim().to_owned();
    if definition.title.is_empty()
        || definition.title.chars().count() > 120
        || definition.description.chars().count() > 4000
        || definition.results.len() > 100
    {
        return Err(GoalWriteError::Invalid);
    }
    if definition.measurement.is_none() && !definition.updater_employee_ids.is_empty() {
        return Err(GoalWriteError::Invalid);
    }
    if let Some(measurement) = &definition.measurement {
        if !definition.results.is_empty() {
            return Err(GoalWriteError::Invalid);
        }
        measurement
            .validate()
            .map_err(GoalWriteError::Measurement)?;
    }
    if let Some(repeat) = definition.repeat {
        repeat
            .next_start(definition.period)
            .map_err(GoalWriteError::Measurement)?;
    }
    for result in &mut definition.results {
        result.title = result.title.trim().to_owned();
        if result.title.is_empty()
            || result.title.chars().count() > 120
            || (result.measurement.is_none()
                && (result.updater_employee_id.is_some()
                    || !result.updater_employee_ids.is_empty()))
        {
            return Err(GoalWriteError::Invalid);
        }
        if let Some(measurement) = &result.measurement {
            measurement
                .validate()
                .map_err(GoalWriteError::Measurement)?;
        }
    }
    Ok(definition)
}

pub(super) fn validate_edit(mut edit: GoalEdit) -> Result<GoalEdit, GoalWriteError> {
    edit.title = edit.title.trim().to_owned();
    if edit.expected_version <= 0
        || edit.title.is_empty()
        || edit.title.chars().count() > 120
        || edit.description.chars().count() > 4000
    {
        return Err(GoalWriteError::Invalid);
    }
    edit.period
        .validate()
        .map_err(GoalWriteError::Measurement)?;
    if let Some(results) = &mut edit.results {
        if results.is_empty()
            || results.len() > 100
            || (results.len() > 1 && results.iter().any(|r| r.standalone))
        {
            return Err(GoalWriteError::Invalid);
        }
        let mut ids = HashSet::new();
        for result in results {
            result.title = result.title.trim().to_owned();
            if (!result.standalone
                && (result.title.is_empty() || result.title.chars().count() > 120))
                || (result.measurement.is_none()
                    && (result.standalone || !result.updater_employee_ids.is_empty()))
                || result.id.is_some_and(|id| !ids.insert(id))
            {
                return Err(GoalWriteError::Invalid);
            }
            if let Some(measurement) = &result.measurement {
                measurement
                    .validate()
                    .map_err(GoalWriteError::Measurement)?;
            }
        }
    }
    Ok(edit)
}

pub async fn record_approved_progress(
    repository: &impl GoalWriteRepository,
    actor: &CompanyContext,
    update: RecordProgress,
) -> Result<i64, GoalWriteError> {
    validate_progress(&update)?;
    repository.record_approved(actor, update).await
}

pub(super) fn validate_progress(update: &RecordProgress) -> Result<(), GoalWriteError> {
    if update.expected_revision < 0 || update.note.chars().count() > 4000 {
        return Err(GoalWriteError::Invalid);
    }
    Ok(())
}
