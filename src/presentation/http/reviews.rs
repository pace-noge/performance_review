use axum::{
    Json,
    http::{HeaderMap, StatusCode},
};
use serde::Serialize;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    application::{
        access::CompanyContext,
        reviews::{ReviewError, authorize},
    },
    domain::review_templates::ValidationIssue,
};

use super::{
    AuthState,
    session::{company_context, trusted_origin},
};

#[derive(Serialize, ToSchema)]
pub(super) struct FieldIssue {
    field: String,
    message: &'static str,
}

pub(super) type HttpError = (StatusCode, Json<Vec<FieldIssue>>);

pub(super) fn problem(error: ReviewError) -> HttpError {
    let (status, issues) = match error {
        ReviewError::Forbidden => (StatusCode::FORBIDDEN, vec![]),
        ReviewError::NotFound => (StatusCode::NOT_FOUND, vec![]),
        ReviewError::Conflict => (StatusCode::CONFLICT, vec![]),
        ReviewError::Invalid(issues) => (StatusCode::UNPROCESSABLE_ENTITY, issues),
        ReviewError::Storage(_) => (StatusCode::INTERNAL_SERVER_ERROR, vec![]),
    };
    (
        status,
        Json(
            issues
                .into_iter()
                .map(|ValidationIssue { field, message }| FieldIssue { field, message })
                .collect(),
        ),
    )
}

pub(super) async fn actor(
    state: &AuthState,
    headers: &HeaderMap,
    company: Uuid,
    mutation: bool,
) -> Result<CompanyContext, HttpError> {
    if mutation && !trusted_origin(headers, state) {
        return Err(problem(ReviewError::Forbidden));
    }
    let actor = company_context(state, headers, company)
        .await
        .map_err(|status| (status, Json(vec![])))?;
    authorize(&actor).map_err(problem)?;
    Ok(actor)
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn review_errors_keep_status_and_field_messages() {
        for (error, expected) in [
            (ReviewError::Forbidden, StatusCode::FORBIDDEN),
            (ReviewError::NotFound, StatusCode::NOT_FOUND),
            (ReviewError::Conflict, StatusCode::CONFLICT),
            (
                ReviewError::Storage("private storage detail".into()),
                StatusCode::INTERNAL_SERVER_ERROR,
            ),
        ] {
            let (status, Json(issues)) = problem(error);
            assert_eq!(status, expected);
            assert!(issues.is_empty());
        }

        let (status, Json(issues)) = problem(ReviewError::Invalid(vec![ValidationIssue {
            field: "categories".into(),
            message: "Enter a category name.",
        }]));
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            serde_json::to_value(issues).unwrap(),
            serde_json::json!([{"field": "categories", "message": "Enter a category name."}])
        );
    }
}
