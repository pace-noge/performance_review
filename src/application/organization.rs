use std::future::Future;

use uuid::Uuid;

use super::access::CompanyContext;

pub use super::company_data::CompanyDataError as OrganizationError;

pub struct Unit {
    pub id: Uuid,
    pub name: String,
    pub parent_id: Option<Uuid>,
}
pub struct Job {
    pub id: Uuid,
    pub name: String,
}
pub struct Position {
    pub id: Uuid,
    pub name: String,
    pub branch_id: Uuid,
    pub unit_id: Uuid,
    pub job_id: Uuid,
    pub active: bool,
}
pub struct Directory {
    pub units: Vec<Unit>,
    pub jobs: Vec<Job>,
    pub positions: Vec<Position>,
    pub branches: Vec<super::branches::Branch>,
}
pub enum Change {
    Unit {
        id: Option<Uuid>,
        name: String,
        parent_id: Option<Uuid>,
    },
    Job {
        id: Option<Uuid>,
        name: String,
    },
    Position {
        id: Option<Uuid>,
        name: String,
        branch_id: Uuid,
        unit_id: Uuid,
        job_id: Uuid,
        active: bool,
    },
}
pub trait OrganizationDirectory {
    fn directory(
        &self,
        actor: &CompanyContext,
    ) -> impl Future<Output = Result<Directory, OrganizationError>> + Send;
}

pub trait OrganizationWriter {
    fn save(
        &self,
        actor: &CompanyContext,
        change: Change,
    ) -> impl Future<Output = Result<Uuid, OrganizationError>> + Send;
}

pub async fn read_directory(
    repo: &impl OrganizationDirectory,
    actor: &CompanyContext,
) -> Result<Directory, OrganizationError> {
    if !actor.policy.can_manage_any_branch() {
        return Err(OrganizationError::Forbidden);
    }
    repo.directory(actor).await
}

pub async fn save_record(
    repo: &impl OrganizationWriter,
    actor: &CompanyContext,
    mut change: Change,
) -> Result<Uuid, OrganizationError> {
    let name = match &mut change {
        Change::Unit { name, .. } | Change::Job { name, .. }
            if actor.policy.can_manage_company() =>
        {
            name
        }
        Change::Position {
            name, branch_id, ..
        } if actor.policy.can_manage_branch(*branch_id) => name,
        _ => return Err(OrganizationError::Forbidden),
    };
    *name = name.trim().to_owned();
    if name.is_empty() || name.chars().count() > 120 {
        return Err(OrganizationError::Invalid);
    }
    repo.save(actor, change).await
}
