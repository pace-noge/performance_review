use std::future::Future;

use chrono::NaiveDate;
use uuid::Uuid;

use crate::domain::goal_cycles::CycleSchedule;

use super::{access::CompanyContext, goals::GoalWriteError};

pub struct GoalCycleSeriesSummary {
    pub id: Uuid,
    pub name_template: String,
    pub next_start: NaiveDate,
    pub paused: bool,
    pub error: Option<String>,
}

pub trait GoalCycleSeriesRepository {
    fn authorize_cycle_series(
        &self,
        actor: &CompanyContext,
    ) -> impl Future<Output = Result<(), GoalWriteError>> + Send;

    fn cycle_series(
        &self,
        actor: &CompanyContext,
    ) -> impl Future<Output = Result<Vec<GoalCycleSeriesSummary>, GoalWriteError>> + Send;

    fn create_cycle_series(
        &self,
        actor: &CompanyContext,
        schedule: CycleSchedule,
        template: String,
    ) -> impl Future<Output = Result<(), GoalWriteError>> + Send;

    fn update_cycle_series(
        &self,
        actor: &CompanyContext,
        id: Uuid,
        template: String,
        paused: bool,
    ) -> impl Future<Output = Result<(), GoalWriteError>> + Send;
}
