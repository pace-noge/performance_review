use std::sync::Arc;

use crate::application::organization::{Change, Directory, read_directory, save_record};
use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use super::{
    AuthState, company_data_status,
    session::{company_context, trusted_origin},
};

#[derive(Serialize, ToSchema)]
struct UnitDto {
    id: Uuid,
    name: String,
    parent_id: Option<Uuid>,
}
#[derive(Serialize, ToSchema)]
struct NamedDto {
    id: Uuid,
    name: String,
}
#[derive(Serialize, ToSchema)]
struct PositionDto {
    id: Uuid,
    name: String,
    branch_id: Uuid,
    unit_id: Uuid,
    job_id: Uuid,
    active: bool,
}
#[derive(Serialize, ToSchema)]
pub(super) struct DirectoryDto {
    units: Vec<UnitDto>,
    jobs: Vec<NamedDto>,
    positions: Vec<PositionDto>,
    branches: Vec<NamedDto>,
}
impl From<Directory> for DirectoryDto {
    fn from(directory: Directory) -> Self {
        Self {
            units: directory
                .units
                .into_iter()
                .map(|r| UnitDto {
                    id: r.id,
                    name: r.name,
                    parent_id: r.parent_id,
                })
                .collect(),
            jobs: directory
                .jobs
                .into_iter()
                .map(|r| NamedDto {
                    id: r.id,
                    name: r.name,
                })
                .collect(),
            positions: directory
                .positions
                .into_iter()
                .map(|r| PositionDto {
                    id: r.id,
                    name: r.name,
                    branch_id: r.branch_id,
                    unit_id: r.unit_id,
                    job_id: r.job_id,
                    active: r.active,
                })
                .collect(),
            branches: directory
                .branches
                .into_iter()
                .map(|r| NamedDto {
                    id: r.id,
                    name: r.name,
                })
                .collect(),
        }
    }
}
#[derive(Deserialize, ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum OrganizationInput {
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
impl From<OrganizationInput> for Change {
    fn from(input: OrganizationInput) -> Self {
        match input {
            OrganizationInput::Unit {
                id,
                name,
                parent_id,
            } => Self::Unit {
                id,
                name,
                parent_id,
            },
            OrganizationInput::Job { id, name } => Self::Job { id, name },
            OrganizationInput::Position {
                id,
                name,
                branch_id,
                unit_id,
                job_id,
                active,
            } => Self::Position {
                id,
                name,
                branch_id,
                unit_id,
                job_id,
                active,
            },
        }
    }
}
#[utoipa::path(operation_id = "list_organization", get,path="/api/companies/{company_id}/organization",params(("company_id"=Uuid,Path)),responses((status=200,body=DirectoryDto),(status=403,description="Organization access required")))]
pub(super) async fn list(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<DirectoryDto>, StatusCode> {
    let actor = company_context(&state, &headers, company).await?;
    Ok(Json(
        read_directory(state.organization_directory(), &actor)
            .await
            .map_err(company_data_status)?
            .into(),
    ))
}
#[utoipa::path(operation_id = "save_organization_record", post,path="/api/companies/{company_id}/organization",params(("company_id"=Uuid,Path)),request_body=OrganizationInput,responses((status=204,description="Saved"),(status=422,description="Invalid organization record")))]
pub(super) async fn save(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
    Json(input): Json<OrganizationInput>,
) -> Result<StatusCode, StatusCode> {
    if !trusted_origin(&headers, &state) {
        return Err(StatusCode::FORBIDDEN);
    }
    let actor = company_context(&state, &headers, company).await?;
    save_record(state.organization_writes(), &actor, input.into())
        .await
        .map_err(company_data_status)?;
    Ok(StatusCode::NO_CONTENT)
}
