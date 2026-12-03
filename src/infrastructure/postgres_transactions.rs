use sqlx::{Postgres, Transaction};
use uuid::Uuid;

/// Acquire the tenant's shared write lock before taking workflow-specific locks.
pub(super) async fn lock_company(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT id FROM companies WHERE id = $1 FOR UPDATE")
        .bind(company)
        .fetch_one(&mut **tx)
        .await?;
    Ok(())
}

impl From<sqlx::Error> for crate::application::company_data::CompanyDataError {
    fn from(error: sqlx::Error) -> Self {
        if error.as_database_error().is_some_and(|error| {
            error.is_foreign_key_violation()
                || error.is_check_violation()
                || error.is_unique_violation()
                || error.code().as_deref() == Some("23P01")
        }) {
            return Self::Invalid;
        }
        Self::Storage(error.into())
    }
}

impl From<super::access::ActorScopeError> for crate::application::reviews::ReviewError {
    fn from(error: super::access::ActorScopeError) -> Self {
        match error {
            super::access::ActorScopeError::Inactive => Self::Forbidden,
            super::access::ActorScopeError::Storage(error) => Self::Storage(error.into()),
        }
    }
}

impl From<sqlx::Error> for crate::application::reviews::ReviewError {
    fn from(error: sqlx::Error) -> Self {
        if error
            .as_database_error()
            .is_some_and(|error| error.is_unique_violation())
        {
            Self::Conflict
        } else {
            Self::Storage(error.into())
        }
    }
}
