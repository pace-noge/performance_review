use super::{
    access::CompanyContext,
    reviews::{ReviewError, authorize},
};
use crate::domain::review_templates::{ReviewerRole, ValidationIssue};
use chrono::NaiveDate;
use serde::Serialize;
use std::future::Future;
use uuid::Uuid;

#[derive(Serialize)]
pub struct ReviewChoice {
    pub reviewer_id: Uuid,
    pub name: String,
    pub required: bool,
    pub status: String,
    pub available: bool,
}

#[derive(Serialize)]
pub struct PreviewRole {
    pub role: &'static str,
    pub template: Option<String>,
    pub version: i32,
    pub opens_on: Option<NaiveDate>,
    pub due_on: Option<NaiveDate>,
    pub reviewers: Vec<ReviewChoice>,
    pub needs_reviewers: bool,
    pub goals_eligible: Option<i64>,
    pub goals_needing_closeout: Option<i64>,
    pub goals_excluded: Option<i64>,
    pub score_input_missing: bool,
}

#[derive(Serialize)]
pub struct PreviewEmployee {
    pub id: Uuid,
    pub name: String,
    pub active: bool,
    pub available: bool,
    pub roles: Vec<PreviewRole>,
}

#[derive(Serialize)]
pub struct LaunchPreview {
    pub employees: Vec<PreviewEmployee>,
    pub blockers: Vec<&'static str>,
    pub has_more: bool,
}

#[derive(Serialize)]
pub struct NominationTask {
    pub period_id: Uuid,
    pub period: String,
    pub opens_on: NaiveDate,
    pub closes_on: NaiveDate,
    pub min_peers: u16,
    pub max_peers: u16,
    pub can_edit: bool,
    pub choices: Vec<ReviewChoice>,
}

pub struct PendingNomination {
    pub period_id: Uuid,
    pub period: String,
    pub employee_id: Uuid,
    pub employee: String,
    pub peer_id: Uuid,
    pub peer: String,
    pub approve_by: NaiveDate,
}

#[derive(Serialize)]
pub struct ReviewerPick {
    pub id: Uuid,
    pub required: bool,
}

pub trait ReviewReviewerSetupRepository {
    fn launch_preview(
        &self,
        actor: &CompanyContext,
        period: Uuid,
        offset: u32,
    ) -> impl Future<Output = Result<LaunchPreview, ReviewError>> + Send;
    fn replace_choices(
        &self,
        actor: &CompanyContext,
        period: Uuid,
        employee: Uuid,
        role: ReviewerRole,
        picks: Vec<ReviewerPick>,
    ) -> impl Future<Output = Result<(), ReviewError>> + Send;
    fn nomination_tasks(
        &self,
        actor: &CompanyContext,
    ) -> impl Future<Output = Result<Vec<NominationTask>, ReviewError>> + Send;
    fn pending_nominations(
        &self,
        actor: &CompanyContext,
        offset: u32,
    ) -> impl Future<Output = Result<Vec<PendingNomination>, ReviewError>> + Send;
    fn nomination_candidates(
        &self,
        actor: &CompanyContext,
        period: Uuid,
        search: String,
    ) -> impl Future<Output = Result<Vec<(Uuid, String)>, ReviewError>> + Send;
    fn submit_nominations(
        &self,
        actor: &CompanyContext,
        period: Uuid,
        peers: Vec<Uuid>,
    ) -> impl Future<Output = Result<(), ReviewError>> + Send;
    fn decide_nomination(
        &self,
        actor: &CompanyContext,
        period: Uuid,
        employee: Uuid,
        peer: Uuid,
        approve: bool,
    ) -> impl Future<Output = Result<(), ReviewError>> + Send;
}

pub fn role_key(role: ReviewerRole) -> &'static str {
    match role {
        ReviewerRole::SelfReview => "self_review",
        ReviewerRole::Manager => "manager",
        ReviewerRole::Peer => "peer",
        ReviewerRole::Evaluator => "evaluator",
    }
}

pub fn invalid(field: &str, message: &'static str) -> ReviewError {
    ReviewError::Invalid(vec![ValidationIssue {
        field: field.into(),
        message,
    }])
}

pub async fn assign_reviewers(
    repo: &impl ReviewReviewerSetupRepository,
    actor: &CompanyContext,
    period: Uuid,
    employee: Uuid,
    role: ReviewerRole,
    picks: Vec<ReviewerPick>,
) -> Result<(), ReviewError> {
    authorize(actor)?;
    let max = if role == ReviewerRole::Manager { 1 } else { 20 };
    let distinct = picks
        .iter()
        .map(|pick| pick.id)
        .collect::<std::collections::HashSet<_>>();
    if role == ReviewerRole::SelfReview
        || picks.len() > max
        || distinct.len() != picks.len()
        || distinct.contains(&employee)
    {
        return Err(invalid(
            "reviewers",
            "Choose distinct reviewers other than the employee being reviewed.",
        ));
    }
    repo.replace_choices(actor, period, employee, role, picks)
        .await
}
