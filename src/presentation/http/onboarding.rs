use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::application::{
    invitations::{MatchingInvitation, accept_email_invitation, list_matching_invitations},
    onboarding::{
        CompanyInvite, Delivery, OnboardingRepository, admin_company, deliver, normalized_email,
    },
};

use super::{
    AuthState,
    session::{
        authenticated_user, company_context, establish_session, internal_error,
        invitation_identity, trusted_origin,
    },
};

#[derive(Deserialize, ToSchema)]
pub(super) struct EmailInviteInput {
    email: String,
    company_admin: bool,
}
#[derive(Serialize, ToSchema)]
pub(super) struct CompanyInviteDto {
    id: Uuid,
    email: String,
    role: String,
    expires_at: DateTime<Utc>,
    status: String,
}
impl From<CompanyInvite> for CompanyInviteDto {
    fn from(i: CompanyInvite) -> Self {
        Self {
            id: i.id,
            email: i.email,
            role: i.role,
            expires_at: i.expires_at,
            status: i.status,
        }
    }
}
#[derive(Serialize, ToSchema)]
pub(super) struct DeliveryDto {
    id: Uuid,
    sent: bool,
}
#[derive(Serialize, ToSchema)]
pub(super) struct MatchingInviteDto {
    id: Uuid,
    company_id: Uuid,
    company_name: String,
    role: String,
}
impl From<MatchingInvitation> for MatchingInviteDto {
    fn from(i: MatchingInvitation) -> Self {
        Self {
            id: i.id,
            company_id: i.company_id,
            company_name: i.company_name,
            role: i.role,
        }
    }
}
#[derive(Serialize, ToSchema)]
pub(super) struct AcceptedDto {
    company_id: Uuid,
}

async fn require_admin(
    state: &AuthState,
    headers: &HeaderMap,
    company: Uuid,
) -> Result<(), StatusCode> {
    let actor = company_context(state, headers, company).await?;
    admin_company(&actor)
        .map(|_| ())
        .ok_or(StatusCode::FORBIDDEN)
}

#[utoipa::path(operation_id="list_company_email_invitations",get,path="/api/companies/{company_id}/invitations",params(("company_id"=Uuid,Path)),responses((status=200,body=Vec<CompanyInviteDto>),(status=403,description="Company admin required")))]
pub(super) async fn list(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<Vec<CompanyInviteDto>>, StatusCode> {
    require_admin(&state, &headers, company).await?;
    Ok(Json(
        state
            .onboarding_repository()
            .company_invites(company)
            .await
            .map_err(internal_error)?
            .into_iter()
            .map(CompanyInviteDto::from)
            .collect(),
    ))
}

async fn dispatch(state: &AuthState, company: Uuid, id: Uuid) -> Result<DeliveryDto, StatusCode> {
    let (provider, mail) = state
        .onboarding_delivery()
        .ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    match deliver(state.onboarding_repository(), provider, mail, company, id)
        .await
        .map_err(internal_error)?
    {
        Delivery::Unavailable => Err(StatusCode::CONFLICT),
        result => Ok(DeliveryDto {
            id,
            sent: result == Delivery::Sent,
        }),
    }
}

#[utoipa::path(operation_id="create_company_email_invitation",post,path="/api/companies/{company_id}/invitations",params(("company_id"=Uuid,Path)),request_body=EmailInviteInput,responses((status=201,body=DeliveryDto),(status=409,description="Invitation already pending"),(status=422,description="Invalid email"),(status=503,description="Email delivery is not configured")))]
pub(super) async fn create(
    State(state): State<Arc<AuthState>>,
    Path(company): Path<Uuid>,
    headers: HeaderMap,
    Json(input): Json<EmailInviteInput>,
) -> Result<(StatusCode, Json<DeliveryDto>), StatusCode> {
    if !trusted_origin(&headers, &state) {
        return Err(StatusCode::FORBIDDEN);
    }
    require_admin(&state, &headers, company).await?;
    if state.onboarding_delivery().is_none() {
        return Err(StatusCode::SERVICE_UNAVAILABLE);
    }
    let email = normalized_email(&input.email).ok_or(StatusCode::UNPROCESSABLE_ENTITY)?;
    let role = if input.company_admin {
        "company_admin"
    } else {
        "employee"
    };
    let id = state
        .onboarding_repository()
        .create_email_invite(company, &email, role)
        .await
        .map_err(internal_error)?
        .ok_or(StatusCode::CONFLICT)?;
    Ok((
        StatusCode::CREATED,
        Json(dispatch(&state, company, id).await?),
    ))
}
#[utoipa::path(operation_id="resend_company_email_invitation",post,path="/api/companies/{company_id}/invitations/{invitation_id}/resend",params(("company_id"=Uuid,Path),("invitation_id"=Uuid,Path)),responses((status=200,body=DeliveryDto),(status=409,description="Invitation unavailable or delivery in progress"),(status=503,description="Email delivery is not configured")))]
pub(super) async fn resend(
    State(state): State<Arc<AuthState>>,
    Path((company, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<DeliveryDto>, StatusCode> {
    if !trusted_origin(&headers, &state) {
        return Err(StatusCode::FORBIDDEN);
    }
    require_admin(&state, &headers, company).await?;
    Ok(Json(dispatch(&state, company, id).await?))
}
#[utoipa::path(operation_id="revoke_company_email_invitation",delete,path="/api/companies/{company_id}/invitations/{invitation_id}",params(("company_id"=Uuid,Path),("invitation_id"=Uuid,Path)),responses((status=204,description="Revoked"),(status=404,description="Invitation unavailable")))]
pub(super) async fn revoke(
    State(state): State<Arc<AuthState>>,
    Path((company, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<StatusCode, StatusCode> {
    if !trusted_origin(&headers, &state) {
        return Err(StatusCode::FORBIDDEN);
    }
    require_admin(&state, &headers, company).await?;
    if !state
        .onboarding_repository()
        .revoke_email_invite(company, id)
        .await
        .map_err(internal_error)?
    {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(StatusCode::NO_CONTENT)
}
#[utoipa::path(operation_id="list_my_email_invitations",get,path="/api/invitations",responses((status=200,body=Vec<MatchingInviteDto>),(status=401,description="Sign-in required")))]
pub(super) async fn matching(
    State(state): State<Arc<AuthState>>,
    headers: HeaderMap,
) -> Result<Json<Vec<MatchingInviteDto>>, StatusCode> {
    let identity = invitation_identity(&state, &headers).await?;
    let invitations = list_matching_invitations(state.email_invitations(), &identity)
        .await
        .map_err(internal_error)?;
    Ok(Json(
        invitations
            .into_iter()
            .map(MatchingInviteDto::from)
            .collect(),
    ))
}
#[utoipa::path(operation_id="accept_my_email_invitation",post,path="/api/invitations/{invitation_id}/accept",params(("invitation_id"=Uuid,Path)),responses((status=200,body=AcceptedDto),(status=401,description="Sign-in required"),(status=403,description="Invalid origin"),(status=404,description="Invitation unavailable")))]
pub(super) async fn accept(
    State(state): State<Arc<AuthState>>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Response, StatusCode> {
    if !trusted_origin(&headers, &state) {
        return Err(StatusCode::FORBIDDEN);
    }
    let identity = invitation_identity(&state, &headers).await?;
    let accepted = accept_email_invitation(state.email_invitations(), id, &identity)
        .await
        .map_err(internal_error)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let mut response = Json(AcceptedDto {
        company_id: accepted.company_id,
    })
    .into_response();
    match authenticated_user(&state, &headers).await {
        Ok(user) if user == accepted.user_id => {}
        Ok(_) => return Err(StatusCode::FORBIDDEN),
        Err(StatusCode::UNAUTHORIZED) => {
            establish_session(&state, accepted.user_id, &mut response).await?
        }
        Err(error) => return Err(error),
    }
    Ok(response)
}
