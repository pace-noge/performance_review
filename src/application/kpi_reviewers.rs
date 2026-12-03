use std::{collections::HashSet, future::Future};

use chrono::NaiveDate;
use rust_decimal::Decimal;
use uuid::Uuid;

use super::{access::CompanyContext, kpis::KpiError};

pub struct ReviewerOption {
    pub id: Uuid,
    pub name: String,
    pub company_employee_id: String,
}

pub struct ReviewerAssignment {
    pub employee: ReviewerOption,
    pub override_id: Option<Uuid>,
}

pub struct ReviewerConfiguration {
    pub revision: i64,
    pub shared_reviewer_id: Option<Uuid>,
    pub assignments: Vec<ReviewerAssignment>,
    pub candidates: Vec<ReviewerOption>,
}

pub struct ReviewerChange {
    pub revision: i64,
    pub shared_reviewer_id: Option<Uuid>,
    pub overrides: Vec<(Uuid, Uuid)>,
}

pub struct KpiReviewItem {
    pub kpi_id: Uuid,
    pub name: String,
    pub employee: ReviewerOption,
    pub effective_target: Decimal,
    pub unit: String,
    pub starts_on: NaiveDate,
    pub ends_on: NaiveDate,
}

pub trait KpiReviewerRepository {
    fn configuration(
        &self,
        actor: &CompanyContext,
        kpi: Uuid,
    ) -> impl Future<Output = Result<ReviewerConfiguration, KpiError>> + Send;
    fn save(
        &self,
        actor: &CompanyContext,
        kpi: Uuid,
        change: ReviewerChange,
    ) -> impl Future<Output = Result<(), KpiError>> + Send;
    fn assigned(
        &self,
        actor: &CompanyContext,
        offset: u32,
    ) -> impl Future<Output = Result<Vec<KpiReviewItem>, KpiError>> + Send;
}

pub async fn configuration(
    repo: &impl KpiReviewerRepository,
    actor: &CompanyContext,
    kpi: Uuid,
) -> Result<ReviewerConfiguration, KpiError> {
    authorize(actor)?;
    repo.configuration(actor, kpi).await
}

pub async fn save(
    repo: &impl KpiReviewerRepository,
    actor: &CompanyContext,
    kpi: Uuid,
    change: ReviewerChange,
) -> Result<(), KpiError> {
    authorize(actor)?;
    let mut assignees = HashSet::new();
    if change
        .overrides
        .iter()
        .any(|(employee, _)| !assignees.insert(employee))
    {
        return Err(KpiError::InvalidReviewer);
    }
    repo.save(actor, kpi, change).await
}

fn authorize(actor: &CompanyContext) -> Result<(), KpiError> {
    if actor.policy.can_manage_company() {
        Ok(())
    } else {
        Err(KpiError::Forbidden)
    }
}
