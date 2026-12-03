use std::{error::Error, future::Future};

use uuid::Uuid;

use crate::domain::access::AccessPolicy;

pub type AccessError = Box<dyn Error + Send + Sync>;

pub struct CompanyContext {
    pub membership_id: Uuid,
    pub company_id: Uuid,
    pub user_id: Uuid,
    pub policy: AccessPolicy<Uuid>,
}

pub trait AccessPorts {
    fn active_membership(
        &self,
        user_id: Uuid,
        company_id: Uuid,
    ) -> impl Future<Output = Result<Option<CompanyContext>, AccessError>> + Send;
}

pub async fn require_company(
    ports: &impl AccessPorts,
    user_id: Uuid,
    company_id: Uuid,
) -> Result<Option<CompanyContext>, AccessError> {
    ports.active_membership(user_id, company_id).await
}

pub struct CompanySummary {
    pub company_id: Uuid,
    pub display_name: String,
}

pub trait CompanyDirectory {
    fn active_companies(
        &self,
        user_id: Uuid,
    ) -> impl Future<Output = Result<Vec<CompanySummary>, AccessError>> + Send;
}

pub async fn list_companies(
    directory: &impl CompanyDirectory,
    user_id: Uuid,
) -> Result<Vec<CompanySummary>, AccessError> {
    directory.active_companies(user_id).await
}
