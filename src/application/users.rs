use std::future::Future;
use uuid::Uuid;

use super::{access::CompanyContext, company_data::CompanyDataError};

pub struct Member {
    pub id: Uuid,
    pub email: Option<String>,
    pub employee_id: Option<Uuid>,
    pub active: bool,
    pub company_admin: bool,
    pub employee_access: bool,
    pub branch_ids: Vec<Uuid>,
}
pub struct MemberChanges {
    pub id: Uuid,
    pub active: bool,
    pub employee_id: Option<Uuid>,
    pub company_admin: bool,
    pub employee_access: bool,
    pub branch_ids: Vec<Uuid>,
}
type Result<T> = std::result::Result<T, CompanyDataError>;
pub trait MembershipReader {
    fn members(&self, company: Uuid) -> impl Future<Output = Result<Vec<Member>>> + Send;
}

pub trait MembershipWriter {
    fn update_member(
        &self,
        company: Uuid,
        changes: MemberChanges,
    ) -> impl Future<Output = Result<()>> + Send;
}
fn authorized(actor: &CompanyContext) -> Result<Uuid> {
    actor
        .policy
        .can_manage_company()
        .then_some(actor.company_id)
        .ok_or(CompanyDataError::Forbidden)
}
pub async fn members(repo: &impl MembershipReader, actor: &CompanyContext) -> Result<Vec<Member>> {
    repo.members(authorized(actor)?).await
}
pub async fn update_member(
    repo: &impl MembershipWriter,
    actor: &CompanyContext,
    mut changes: MemberChanges,
) -> Result<()> {
    let company = authorized(actor)?;
    changes.branch_ids.sort_unstable();
    changes.branch_ids.dedup();
    repo.update_member(company, changes).await
}
