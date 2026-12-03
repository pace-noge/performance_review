use std::future::Future;

use chrono::NaiveDate;
use uuid::Uuid;

use super::{
    access::CompanyContext,
    reviews::{ReviewError, authorize},
};
use crate::domain::{
    review_cycles::{ReviewPeriodInput, validate_period},
    review_period_recurrence::{PeriodOccurrence, PeriodRepeat},
    review_templates::ValidationIssue,
};

pub struct ReviewPeriodSeries {
    pub id: Uuid,
    pub repeat: PeriodRepeat,
    pub next_generation: NaiveDate,
    pub paused: bool,
    pub error: Option<String>,
}

pub struct PreparedReviewSeries {
    pub anchor: ReviewPeriodInput,
    pub repeat: PeriodRepeat,
    pub first: ReviewPeriodInput,
    pub next: NaiveDate,
}

pub trait ReviewPeriodSeriesRepository {
    fn persist_review_period_series(
        &self,
        actor: &CompanyContext,
        cycle: Uuid,
        prepared: PreparedReviewSeries,
    ) -> impl Future<Output = Result<Uuid, ReviewError>> + Send;
    fn review_period_series(
        &self,
        actor: &CompanyContext,
        cycle: Uuid,
    ) -> impl Future<Output = Result<Vec<ReviewPeriodSeries>, ReviewError>> + Send;
    fn update_review_period_series(
        &self,
        actor: &CompanyContext,
        cycle: Uuid,
        series: Uuid,
        name_template: String,
        paused: bool,
    ) -> impl Future<Output = Result<(), ReviewError>> + Send;
}

pub async fn create_review_period_series(
    repo: &impl ReviewPeriodSeriesRepository,
    actor: &CompanyContext,
    cycle: Uuid,
    mut anchor: ReviewPeriodInput,
    repeat: PeriodRepeat,
) -> Result<Uuid, ReviewError> {
    authorize(actor)?;
    let mut rows = repeat
        .preview(&anchor, 0, 4)
        .ok_or_else(invalid_repeat)?
        .into_iter();
    let first = rows.next().ok_or_else(invalid_repeat)?;
    anchor.name = first.period.name.clone();
    let next = rows.next().ok_or_else(invalid_repeat)?.generate_on;
    let issues = validate_period(&first.period);
    if !issues.is_empty() {
        return Err(ReviewError::Invalid(issues));
    }
    repo.persist_review_period_series(
        actor,
        cycle,
        PreparedReviewSeries {
            anchor,
            repeat,
            first: first.period,
            next,
        },
    )
    .await
}

pub fn preview_repeat(
    anchor: &ReviewPeriodInput,
    repeat: Option<PeriodRepeat>,
) -> Result<Vec<PeriodOccurrence>, ReviewError> {
    repeat
        .and_then(|repeat| repeat.preview(anchor, 0, 4))
        .ok_or_else(|| {
            ReviewError::Invalid(vec![ValidationIssue {
                field: "repeat".into(),
                message: "Check evaluation dates, the submission window, and the name template.",
            }])
        })
}

pub(crate) fn invalid_repeat() -> ReviewError {
    ReviewError::Invalid(vec![ValidationIssue {
        field: "repeat".into(),
        message: "Use a valid interval, distinct generated names, and a submission window. Lead time can be up to 365 days.",
    }])
}
