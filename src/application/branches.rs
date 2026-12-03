use std::{future::Future, sync::LazyLock};

use uuid::Uuid;

use super::access::{AccessError, CompanyContext};

pub struct Branch {
    pub id: Uuid,
    pub name: String,
    pub active: bool,
    pub code: Option<String>,
    pub country_code: Option<String>,
    pub parent_id: Option<Uuid>,
    pub address: Option<String>,
    pub locality: Option<String>,
    pub region: Option<String>,
    pub postal_code: Option<String>,
    pub phone_number: Option<String>,
}

pub struct BranchChanges {
    pub name: String,
    pub active: bool,
    pub code: String,
    pub country_code: String,
    pub parent_id: Option<Uuid>,
    pub address: Option<String>,
    pub locality: Option<String>,
    pub region: Option<String>,
    pub postal_code: Option<String>,
    pub phone_number: Option<String>,
}

#[derive(Debug)]
pub enum BranchError {
    Forbidden,
    InvalidName,
    InvalidDetails,
    InvalidParent,
    DuplicateCode,
    NotFound,
    Storage(AccessError),
}

pub trait BranchReader {
    fn list(&self, company: Uuid) -> impl Future<Output = Result<Vec<Branch>, AccessError>> + Send;
}

pub trait BranchWriter {
    fn insert(
        &self,
        company: Uuid,
        changes: BranchChanges,
    ) -> impl Future<Output = Result<Branch, BranchError>> + Send;
    fn update(
        &self,
        company: Uuid,
        branch: Uuid,
        changes: BranchChanges,
    ) -> impl Future<Output = Result<Option<Branch>, BranchError>> + Send;
}

fn admin_company(actor: &CompanyContext) -> Result<Uuid, BranchError> {
    actor
        .policy
        .can_manage_company()
        .then_some(actor.company_id)
        .ok_or(BranchError::Forbidden)
}

fn validated(mut changes: BranchChanges) -> Result<BranchChanges, BranchError> {
    changes.name = changes.name.trim().to_owned();
    if changes.name.is_empty() || changes.name.chars().count() > 120 {
        return Err(BranchError::InvalidName);
    }
    changes.code = changes.code.trim().to_owned();
    changes.country_code = changes.country_code.trim().to_ascii_uppercase();
    static COUNTRY_CODES: LazyLock<Vec<String>> = LazyLock::new(|| {
        serde_json::from_str(include_str!("../../web/src/data/country-codes.json"))
            .expect("bundled country codes must be valid JSON")
    });
    if changes.code.is_empty()
        || changes.code.chars().count() > 120
        || COUNTRY_CODES.binary_search(&changes.country_code).is_err()
    {
        return Err(BranchError::InvalidDetails);
    }

    for (field, max_length) in [
        (&mut changes.address, 1000),
        (&mut changes.locality, 200),
        (&mut changes.region, 200),
        (&mut changes.postal_code, 40),
        (&mut changes.phone_number, 80),
    ] {
        *field = field.take().and_then(|value| {
            let trimmed = value.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        });
        if field
            .as_ref()
            .is_some_and(|value| value.chars().count() > max_length)
        {
            return Err(BranchError::InvalidDetails);
        }
    }
    Ok(changes)
}

pub async fn list_branches(
    repo: &impl BranchReader,
    actor: &CompanyContext,
) -> Result<Vec<Branch>, BranchError> {
    repo.list(admin_company(actor)?)
        .await
        .map_err(BranchError::Storage)
}

pub async fn create_branch(
    repo: &impl BranchWriter,
    actor: &CompanyContext,
    changes: BranchChanges,
) -> Result<Branch, BranchError> {
    repo.insert(admin_company(actor)?, validated(changes)?)
        .await
}

pub async fn update_branch(
    repo: &impl BranchWriter,
    actor: &CompanyContext,
    branch: Uuid,
    changes: BranchChanges,
) -> Result<Branch, BranchError> {
    repo.update(admin_company(actor)?, branch, validated(changes)?)
        .await?
        .ok_or(BranchError::NotFound)
}
