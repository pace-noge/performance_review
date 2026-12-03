use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use utoipa::ToSchema;
use uuid::Uuid;

use super::{
    AuthState, company_data_status,
    session::{company_context, trusted_origin},
};
use crate::application::users::{self, Member, MemberChanges};

#[derive(Serialize, ToSchema)]
pub(super) struct MemberDto {
    id: Uuid,
    email: Option<String>,
    employee_id: Option<Uuid>,
    active: bool,
    company_admin: bool,
    employee_access: bool,
    branch_ids: Vec<Uuid>,
}
impl From<Member> for MemberDto {
    fn from(r: Member) -> Self {
        Self {
            id: r.id,
            email: r.email,
            employee_id: r.employee_id,
            active: r.active,
            company_admin: r.company_admin,
            employee_access: r.employee_access,
            branch_ids: r.branch_ids,
        }
    }
}
#[derive(Deserialize, ToSchema)]
pub(super) struct MemberInput {
    id: Uuid,
    employee_id: Option<Uuid>,
    active: bool,
    company_admin: bool,
    employee_access: bool,
    branch_ids: Vec<Uuid>,
}
impl From<MemberInput> for MemberChanges {
    fn from(r: MemberInput) -> Self {
        Self {
            id: r.id,
            employee_id: r.employee_id,
            active: r.active,
            company_admin: r.company_admin,
            employee_access: r.employee_access,
            branch_ids: r.branch_ids,
        }
    }
}
#[utoipa::path(operation_id = "list_company_members", get,path="/api/companies/{company_id}/members",params(("company_id"=Uuid,Path)),responses((status=200,body=Vec<MemberDto>),(status=403,description="Company admin required")))]
pub(super) async fn list(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<Vec<MemberDto>>, StatusCode> {
    let actor = company_context(&state, &headers, company).await?;
    Ok(Json(
        users::members(state.membership_reads(), &actor)
            .await
            .map_err(company_data_status)?
            .into_iter()
            .map(MemberDto::from)
            .collect(),
    ))
}
#[utoipa::path(operation_id = "update_company_member", put,path="/api/companies/{company_id}/members",params(("company_id"=Uuid,Path)),request_body=MemberInput,responses((status=204,description="Membership updated"),(status=422,description="Invalid access or final administrator")))]
pub(super) async fn update(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
    Json(input): Json<MemberInput>,
) -> Result<StatusCode, StatusCode> {
    if !trusted_origin(&headers, &state) {
        return Err(StatusCode::FORBIDDEN);
    }
    let actor = company_context(&state, &headers, company).await?;
    users::update_member(state.membership_writes(), &actor, input.into())
        .await
        .map_err(company_data_status)?;
    Ok(StatusCode::NO_CONTENT)
}
