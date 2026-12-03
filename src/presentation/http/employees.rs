use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use super::{
    AuthState, company_data_status,
    session::{company_context, trusted_origin},
};
use crate::application::employees::{self, AssignmentChanges, EmployeeChanges, Workforce};

#[derive(Serialize, ToSchema)]
struct EmployeeDto {
    id: Uuid,
    company_employee_id: String,
    name: String,
    active: bool,
}
#[derive(Serialize, ToSchema)]
struct AssignmentDto {
    id: Uuid,
    employee_id: Uuid,
    branch_id: Uuid,
    position_id: Option<Uuid>,
    manager_id: Option<Uuid>,
    starts_on: NaiveDate,
    ends_on: Option<NaiveDate>,
}
#[derive(Serialize, ToSchema)]
pub(super) struct WorkforceDto {
    today: NaiveDate,
    employees: Vec<EmployeeDto>,
    assignments: Vec<AssignmentDto>,
}
impl From<Workforce> for WorkforceDto {
    fn from(value: Workforce) -> Self {
        Self {
            today: value.today,
            employees: value
                .employees
                .into_iter()
                .map(|r| EmployeeDto {
                    id: r.id,
                    company_employee_id: r.company_employee_id,
                    name: r.name,
                    active: r.active,
                })
                .collect(),
            assignments: value
                .assignments
                .into_iter()
                .map(|r| AssignmentDto {
                    id: r.id,
                    employee_id: r.employee_id,
                    branch_id: r.branch_id,
                    position_id: r.position_id,
                    manager_id: r.manager_id,
                    starts_on: r.starts_on,
                    ends_on: r.ends_on,
                })
                .collect(),
        }
    }
}
#[derive(Deserialize, ToSchema)]
pub(super) struct EmployeeInput {
    id: Option<Uuid>,
    company_employee_id: String,
    name: String,
    active: bool,
}
impl From<EmployeeInput> for EmployeeChanges {
    fn from(r: EmployeeInput) -> Self {
        Self {
            id: r.id,
            company_employee_id: r.company_employee_id,
            name: r.name,
            active: r.active,
        }
    }
}
#[derive(Deserialize, ToSchema)]
pub(super) struct AssignmentInput {
    branch_id: Uuid,
    position_id: Option<Uuid>,
    manager_id: Option<Uuid>,
    starts_on: NaiveDate,
    ends_on: Option<NaiveDate>,
}
impl From<AssignmentInput> for AssignmentChanges {
    fn from(r: AssignmentInput) -> Self {
        Self {
            branch_id: r.branch_id,
            position_id: r.position_id,
            manager_id: r.manager_id,
            starts_on: r.starts_on,
            ends_on: r.ends_on,
        }
    }
}
#[derive(Serialize, ToSchema)]
pub(super) struct EmployeeIdDto {
    id: Uuid,
}

#[utoipa::path(operation_id = "list_employees", get,path="/api/companies/{company_id}/employees",params(("company_id"=Uuid,Path)),responses((status=200,body=WorkforceDto),(status=403,description="Workforce administration required")))]
pub(super) async fn list(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<WorkforceDto>, StatusCode> {
    let actor = company_context(&state, &headers, company).await?;
    Ok(Json(
        employees::workforce(state.employee_directory(), &actor)
            .await
            .map_err(company_data_status)?
            .into(),
    ))
}

#[utoipa::path(operation_id = "save_employee", post,path="/api/companies/{company_id}/employees",params(("company_id"=Uuid,Path)),request_body=EmployeeInput,responses((status=200,body=EmployeeIdDto),(status=422,description="Invalid or duplicate employee record")))]
pub(super) async fn save(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
    Json(input): Json<EmployeeInput>,
) -> Result<Json<EmployeeIdDto>, StatusCode> {
    if !trusted_origin(&headers, &state) {
        return Err(StatusCode::FORBIDDEN);
    }
    let actor = company_context(&state, &headers, company).await?;
    let id = employees::save_employee(state.employee_writes(), &actor, input.into())
        .await
        .map_err(company_data_status)?;
    Ok(Json(EmployeeIdDto { id }))
}

#[utoipa::path(operation_id = "replace_work_assignment", post,path="/api/companies/{company_id}/employees/{employee_id}/assignments",params(("company_id"=Uuid,Path),("employee_id"=Uuid,Path)),request_body=AssignmentInput,responses((status=204,description="Assignment saved"),(status=422,description="Invalid assignment or effective dates")))]
pub(super) async fn assign(
    State(state): State<Arc<AuthState>>,
    Path((company, employee)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<AssignmentInput>,
) -> Result<StatusCode, StatusCode> {
    if !trusted_origin(&headers, &state) {
        return Err(StatusCode::FORBIDDEN);
    }
    let actor = company_context(&state, &headers, company).await?;
    employees::replace_assignment(state.employee_writes(), &actor, employee, input.into())
        .await
        .map_err(company_data_status)?;
    Ok(StatusCode::NO_CONTENT)
}
