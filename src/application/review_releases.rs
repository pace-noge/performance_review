use std::future::Future;

use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{access::CompanyContext, reviews::ReviewError};
use crate::domain::{
    review_period_scoring::RoleScore,
    review_scoring::Response,
    review_templates::{ReviewerRole, ScoreBand, Template},
};

#[derive(Deserialize, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ResultScore {
    Off,
    Incomplete,
    Complete { total: Decimal, band: ScoreBand },
}

#[derive(Deserialize, Serialize)]
pub struct ReleasedFeedback {
    pub role: ReviewerRole,
    pub template: Template,
    pub answers: Vec<Response>,
    pub assignment_id: Uuid,
    pub revision: i64,
}

#[derive(Deserialize, Serialize)]
pub struct ResultSnapshot {
    pub period: String,
    pub employee: String,
    pub score: ResultScore,
    pub roles: Vec<RoleScore>,
    pub legend: Vec<ScoreBand>,
    pub feedback: Vec<ReleasedFeedback>,
}

pub struct ResultPreview {
    pub snapshot: ResultSnapshot,
    pub required_remaining: i64,
    pub submitted: i64,
    pub released_at: Option<DateTime<Utc>>,
}

pub struct ResultEntry {
    pub id: Uuid,
    pub name: String,
    pub released_at: Option<DateTime<Utc>>,
}

pub trait ReviewReleasesRepository {
    fn period_results(
        &self,
        actor: &CompanyContext,
        period: Uuid,
        offset: u32,
    ) -> impl Future<Output = Result<Vec<ResultEntry>, ReviewError>> + Send;
    fn result_preview(
        &self,
        actor: &CompanyContext,
        period: Uuid,
        employee: Uuid,
    ) -> impl Future<Output = Result<ResultPreview, ReviewError>> + Send;
    fn release_result(
        &self,
        actor: &CompanyContext,
        period: Uuid,
        employee: Uuid,
    ) -> impl Future<Output = Result<(), ReviewError>> + Send;
    fn my_results(
        &self,
        actor: &CompanyContext,
        offset: u32,
    ) -> impl Future<Output = Result<Vec<ResultEntry>, ReviewError>> + Send;
    fn my_result(
        &self,
        actor: &CompanyContext,
        period: Uuid,
    ) -> impl Future<Output = Result<ResultPreview, ReviewError>> + Send;
}
