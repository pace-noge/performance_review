use super::{
    access::CompanyContext,
    reviews::{ReviewError, authorize},
};
use crate::domain::review_cycles::{
    ReviewCycleInput, ReviewPeriodInput, validate_period, validate_setup,
};
use std::future::Future;
use uuid::Uuid;

pub struct ReviewCycle {
    pub id: Uuid,
    pub revision: i64,
    pub data: ReviewCycleInput,
}
pub struct ReviewPeriod {
    pub id: Uuid,
    pub revision: i64,
    pub state: String,
    pub data: ReviewPeriodInput,
}
pub struct WorkspaceOptions {
    pub employees: Vec<(Uuid, String)>,
    pub templates: Vec<(Uuid, i32, String)>,
    pub goal_cycles: Vec<(Uuid, String)>,
}

pub trait ReviewCyclesRepository {
    fn review_cycles(
        &self,
        actor: &CompanyContext,
        offset: u32,
    ) -> impl Future<Output = Result<Vec<ReviewCycle>, ReviewError>> + Send;
    fn review_periods(
        &self,
        actor: &CompanyContext,
        cycle: Uuid,
        offset: u32,
    ) -> impl Future<Output = Result<Vec<ReviewPeriod>, ReviewError>> + Send;
    fn review_cycle_options(
        &self,
        actor: &CompanyContext,
    ) -> impl Future<Output = Result<WorkspaceOptions, ReviewError>> + Send;
    fn persist_review_cycle(
        &self,
        actor: &CompanyContext,
        existing: Option<(Uuid, i64)>,
        input: ReviewCycleInput,
    ) -> impl Future<Output = Result<Uuid, ReviewError>> + Send;
    fn persist_review_period(
        &self,
        actor: &CompanyContext,
        cycle: Uuid,
        existing: Option<(Uuid, i64)>,
        input: ReviewPeriodInput,
    ) -> impl Future<Output = Result<Uuid, ReviewError>> + Send;
}

pub async fn save_review_cycle(
    repo: &impl ReviewCyclesRepository,
    actor: &CompanyContext,
    existing: Option<(Uuid, i64)>,
    input: ReviewCycleInput,
) -> Result<Uuid, ReviewError> {
    authorize(actor)?;
    let issues = validate_setup(&input.name, &input.defaults.employees, &[]);
    if !issues.is_empty() {
        return Err(ReviewError::Invalid(issues));
    }
    repo.persist_review_cycle(actor, existing, input).await
}

pub async fn save_review_period(
    repo: &impl ReviewCyclesRepository,
    actor: &CompanyContext,
    cycle: Uuid,
    existing: Option<(Uuid, i64)>,
    mut input: ReviewPeriodInput,
) -> Result<Uuid, ReviewError> {
    authorize(actor)?;
    input.config.apply_legacy_goal_cycle();
    let issues = validate_period(&input);
    if !issues.is_empty() {
        return Err(ReviewError::Invalid(issues));
    }
    repo.persist_review_period(actor, cycle, existing, input)
        .await
}
