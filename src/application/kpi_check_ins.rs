use std::future::Future;

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use uuid::Uuid;

use super::{access::CompanyContext, kpi_reviewers::ReviewerOption, kpis::KpiError};
use crate::domain::kpi_check_ins::ProgressMode;

#[derive(Clone, Copy)]
pub struct AssignmentKey {
    pub kpi_id: Uuid,
    pub employee_id: Uuid,
}

pub struct UpdaterConfiguration {
    pub revision: i64,
    pub updater_ids: Vec<Uuid>,
    pub candidates: Vec<ReviewerOption>,
}

pub struct CheckInInput {
    pub actual: Decimal,
    pub effective_on: NaiveDate,
    pub note: Option<String>,
    pub evidence_url: Option<String>,
}

impl CheckInInput {
    pub fn validate(&self) -> Result<(), KpiError> {
        if self
            .note
            .as_ref()
            .is_some_and(|note| note.chars().count() > 4000)
            || self.evidence_url.as_ref().is_some_and(|value| {
                value.len() > 2048
                    || !url::Url::parse(value).is_ok_and(|url| {
                        matches!(url.scheme(), "http" | "https") && url.host_str().is_some()
                    })
            })
        {
            return Err(KpiError::InvalidCheckIn);
        }
        Ok(())
    }
}

pub struct CheckInEntry {
    pub id: i64,
    pub author: ReviewerOption,
    pub actual: Decimal,
    pub effective_on: NaiveDate,
    pub recorded_at: DateTime<Utc>,
    pub target_revision: i64,
    pub target: Decimal,
    pub note: Option<String>,
    pub evidence_url: Option<String>,
}

pub struct CheckInHistory {
    pub linked_goal_id: Option<Uuid>,
    pub name: String,
    pub unit: String,
    pub mode: ProgressMode,
    pub starts_on: NaiveDate,
    pub ends_on: NaiveDate,
    pub today: NaiveDate,
    pub target: Decimal,
    pub current_actual: Option<Decimal>,
    pub can_submit: bool,
    pub entries: Vec<CheckInEntry>,
}

pub struct UpdatableAssignment {
    pub key: AssignmentKey,
    pub name: String,
    pub employee: ReviewerOption,
}

pub trait KpiUpdaterRepository {
    fn updaters(
        &self,
        actor: &CompanyContext,
        key: AssignmentKey,
    ) -> impl Future<Output = Result<UpdaterConfiguration, KpiError>> + Send;
    fn replace_updaters(
        &self,
        actor: &CompanyContext,
        key: AssignmentKey,
        revision: i64,
        ids: Vec<Uuid>,
    ) -> impl Future<Output = Result<(), KpiError>> + Send;
}

pub trait KpiCheckInRepository {
    fn append(
        &self,
        actor: &CompanyContext,
        key: AssignmentKey,
        input: CheckInInput,
    ) -> impl Future<Output = Result<(), KpiError>> + Send;
    fn history(
        &self,
        actor: &CompanyContext,
        key: AssignmentKey,
        offset: u32,
    ) -> impl Future<Output = Result<CheckInHistory, KpiError>> + Send;
    fn updatable(
        &self,
        actor: &CompanyContext,
        offset: u32,
    ) -> impl Future<Output = Result<Vec<UpdatableAssignment>, KpiError>> + Send;
}

pub async fn record(
    repo: &impl KpiCheckInRepository,
    actor: &CompanyContext,
    key: AssignmentKey,
    input: CheckInInput,
) -> Result<(), KpiError> {
    input.validate()?;
    repo.append(actor, key, input).await
}
