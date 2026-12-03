use super::access::{AccessError, CompanyContext};
use crate::domain::review_templates::ValidationIssue;

#[derive(Debug)]
pub enum ReviewError {
    Forbidden,
    NotFound,
    Conflict,
    Invalid(Vec<ValidationIssue>),
    Storage(AccessError),
}

pub fn authorize(actor: &CompanyContext) -> Result<(), ReviewError> {
    if actor.policy.can_manage_company() {
        Ok(())
    } else {
        Err(ReviewError::Forbidden)
    }
}
