use std::future::Future;

use chrono::NaiveDate;
use uuid::Uuid;

use super::{access::CompanyContext, reviews::ReviewError};
use crate::domain::{
    review_scoring::{Response, Score},
    review_templates::Template,
};

pub struct TaskSummary {
    pub id: Uuid,
    pub period: String,
    pub employee: String,
    pub reviewer: String,
    pub role: String,
    pub required: bool,
    pub opens_on: NaiveDate,
    pub due_on: NaiveDate,
    pub availability: String,
    pub can_reopen: bool,
    pub revision: i64,
}

pub struct TaskDetail {
    pub summary: TaskSummary,
    pub template: Template,
    pub goals: Vec<TaskGoal>,
    pub answers: Vec<Response>,
    pub submitted_score: Option<Score>,
}

pub struct TaskGoal {
    pub title: String,
    pub outcome: Option<String>,
    pub progress: Option<String>,
}

pub struct TaskWrite {
    pub revision: i64,
    pub answers: Vec<Response>,
    pub submit: bool,
}

pub enum TaskChange {
    Reopen(Option<NaiveDate>),
    Waive,
    Extend(NaiveDate),
    Reassign(Uuid),
}

pub struct TaskCorrection {
    pub revision: i64,
    pub reason: String,
    pub change: TaskChange,
}

pub trait ReviewTasksRepository {
    fn launch(
        &self,
        actor: &CompanyContext,
        period: Uuid,
        allow_missing_scores: bool,
    ) -> impl Future<Output = Result<(), ReviewError>> + Send;
    fn my_reviews(
        &self,
        actor: &CompanyContext,
        offset: u32,
    ) -> impl Future<Output = Result<Vec<TaskSummary>, ReviewError>> + Send;
    fn task(
        &self,
        actor: &CompanyContext,
        id: Uuid,
    ) -> impl Future<Output = Result<TaskDetail, ReviewError>> + Send;
    fn write_task(
        &self,
        actor: &CompanyContext,
        id: Uuid,
        input: TaskWrite,
    ) -> impl Future<Output = Result<(), ReviewError>> + Send;
    fn period_tasks(
        &self,
        actor: &CompanyContext,
        period: Uuid,
        offset: u32,
    ) -> impl Future<Output = Result<Vec<TaskSummary>, ReviewError>> + Send;
    fn correct_task(
        &self,
        actor: &CompanyContext,
        id: Uuid,
        input: TaskCorrection,
    ) -> impl Future<Output = Result<(), ReviewError>> + Send;
}
