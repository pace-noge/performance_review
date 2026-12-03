use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::application::{
    access::CompanyContext,
    branches::{Branch, BranchChanges, BranchError, create_branch, list_branches, update_branch},
};

use super::{
    AuthState,
    session::{company_context, internal_error, trusted_origin},
};

#[derive(Serialize, ToSchema)]
pub(super) struct BranchDto {
    id: String,
    name: String,
    active: bool,
    code: Option<String>,
    country_code: Option<String>,
    parent_id: Option<Uuid>,
    address: Option<String>,
    locality: Option<String>,
    region: Option<String>,
    postal_code: Option<String>,
    phone_number: Option<String>,
}

impl From<Branch> for BranchDto {
    fn from(branch: Branch) -> Self {
        Self {
            id: branch.id.to_string(),
            name: branch.name,
            active: branch.active,
            code: branch.code,
            country_code: branch.country_code,
            parent_id: branch.parent_id,
            address: branch.address,
            locality: branch.locality,
            region: branch.region,
            postal_code: branch.postal_code,
            phone_number: branch.phone_number,
        }
    }
}

#[derive(Deserialize, ToSchema)]
pub(super) struct BranchInput {
    name: String,
    active: bool,
    code: String,
    country_code: String,
    parent_id: Option<Uuid>,
    address: Option<String>,
    locality: Option<String>,
    region: Option<String>,
    postal_code: Option<String>,
    phone_number: Option<String>,
}

impl From<BranchInput> for BranchChanges {
    fn from(input: BranchInput) -> Self {
        Self {
            name: input.name,
            active: input.active,
            code: input.code,
            country_code: input.country_code,
            parent_id: input.parent_id,
            address: input.address,
            locality: input.locality,
            region: input.region,
            postal_code: input.postal_code,
            phone_number: input.phone_number,
        }
    }
}

fn status(error: BranchError) -> StatusCode {
    match error {
        BranchError::Forbidden => StatusCode::FORBIDDEN,
        BranchError::InvalidName | BranchError::InvalidDetails | BranchError::InvalidParent => {
            StatusCode::UNPROCESSABLE_ENTITY
        }
        BranchError::DuplicateCode => StatusCode::CONFLICT,
        BranchError::NotFound => StatusCode::NOT_FOUND,
        BranchError::Storage(error) => internal_error(error),
    }
}

async fn editor(
    state: &AuthState,
    headers: &HeaderMap,
    company: Uuid,
) -> Result<CompanyContext, StatusCode> {
    if !trusted_origin(headers, state) {
        return Err(StatusCode::FORBIDDEN);
    }
    company_context(state, headers, company).await
}

#[utoipa::path(get, path = "/api/companies/{company_id}/branches", params(("company_id" = String, Path)), responses((status = 200, body = Vec<BranchDto>), (status = 401, description = "Sign-in required"), (status = 403, description = "Company admin required"), (status = 404, description = "Company unavailable")))]
pub(super) async fn list(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<Vec<BranchDto>>, StatusCode> {
    let actor = company_context(&state, &headers, company).await?;
    let branches = list_branches(state.branch_reads(), &actor)
        .await
        .map_err(status)?;
    Ok(Json(branches.into_iter().map(BranchDto::from).collect()))
}

#[utoipa::path(post, path = "/api/companies/{company_id}/branches", params(("company_id" = String, Path)), request_body = BranchInput, responses((status = 201, body = BranchDto), (status = 401, description = "Sign-in required"), (status = 403, description = "Company admin and trusted origin required"), (status = 404, description = "Company unavailable"), (status = 409, description = "Branch code already exists"), (status = 422, description = "Invalid branch input or parent")))]
pub(super) async fn create(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
    Json(input): Json<BranchInput>,
) -> Result<(StatusCode, Json<BranchDto>), StatusCode> {
    let actor = editor(&state, &headers, company).await?;
    let branch = create_branch(state.branch_writes(), &actor, input.into())
        .await
        .map_err(status)?;
    Ok((StatusCode::CREATED, Json(branch.into())))
}

#[utoipa::path(put, path = "/api/companies/{company_id}/branches/{branch_id}", params(("company_id" = String, Path), ("branch_id" = String, Path)), request_body = BranchInput, responses((status = 200, body = BranchDto), (status = 401, description = "Sign-in required"), (status = 403, description = "Company admin and trusted origin required"), (status = 404, description = "Company or branch unavailable"), (status = 409, description = "Branch code already exists"), (status = 422, description = "Invalid branch input or parent")))]
pub(super) async fn update(
    State(state): State<Arc<AuthState>>,
    Path((company, branch)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<BranchInput>,
) -> Result<Json<BranchDto>, StatusCode> {
    let actor = editor(&state, &headers, company).await?;
    let branch = update_branch(state.branch_writes(), &actor, branch, input.into())
        .await
        .map_err(status)?;
    Ok(Json(branch.into()))
}
