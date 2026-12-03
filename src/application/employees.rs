use chrono::NaiveDate;
use std::future::Future;
use uuid::Uuid;

use super::{access::CompanyContext, company_data::CompanyDataError};

pub struct Employee {
    pub id: Uuid,
    pub company_employee_id: String,
    pub name: String,
    pub active: bool,
}
pub struct EmployeeChanges {
    pub id: Option<Uuid>,
    pub company_employee_id: String,
    pub name: String,
    pub active: bool,
}
pub struct WorkAssignment {
    pub id: Uuid,
    pub employee_id: Uuid,
    pub branch_id: Uuid,
    pub position_id: Option<Uuid>,
    pub manager_id: Option<Uuid>,
    pub starts_on: NaiveDate,
    pub ends_on: Option<NaiveDate>,
}
pub struct AssignmentChanges {
    pub branch_id: Uuid,
    pub position_id: Option<Uuid>,
    pub manager_id: Option<Uuid>,
    pub starts_on: NaiveDate,
    pub ends_on: Option<NaiveDate>,
}
pub struct Workforce {
    pub today: NaiveDate,
    pub employees: Vec<Employee>,
    pub assignments: Vec<WorkAssignment>,
}
type Result<T> = std::result::Result<T, CompanyDataError>;

pub trait EmployeeDirectory {
    fn workforce(&self, actor: &CompanyContext) -> impl Future<Output = Result<Workforce>> + Send;
}

pub trait EmployeeWriter {
    fn save_employee(
        &self,
        company: Uuid,
        changes: EmployeeChanges,
    ) -> impl Future<Output = Result<Uuid>> + Send;
    fn replace_assignment(
        &self,
        actor: &CompanyContext,
        employee: Uuid,
        changes: AssignmentChanges,
    ) -> impl Future<Output = Result<()>> + Send;
}

pub async fn workforce(repo: &impl EmployeeDirectory, actor: &CompanyContext) -> Result<Workforce> {
    if !actor.policy.can_manage_any_branch() {
        return Err(CompanyDataError::Forbidden);
    }
    repo.workforce(actor).await
}

pub async fn save_employee(
    repo: &impl EmployeeWriter,
    actor: &CompanyContext,
    mut changes: EmployeeChanges,
) -> Result<Uuid> {
    if !actor.policy.can_manage_company() {
        return Err(CompanyDataError::Forbidden);
    }
    changes.company_employee_id = changes.company_employee_id.trim().to_owned();
    changes.name = changes.name.trim().to_owned();
    if [&changes.company_employee_id, &changes.name]
        .iter()
        .any(|value| value.is_empty() || value.chars().count() > 120)
    {
        return Err(CompanyDataError::Invalid);
    }
    repo.save_employee(actor.company_id, changes).await
}

pub async fn replace_assignment(
    repo: &impl EmployeeWriter,
    actor: &CompanyContext,
    employee: Uuid,
    changes: AssignmentChanges,
) -> Result<()> {
    if !actor.policy.can_manage_branch(changes.branch_id) {
        return Err(CompanyDataError::Forbidden);
    }
    if changes.manager_id == Some(employee)
        || changes.ends_on.is_some_and(|end| end <= changes.starts_on)
    {
        return Err(CompanyDataError::Invalid);
    }
    repo.replace_assignment(actor, employee, changes).await
}
