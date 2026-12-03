use std::sync::Arc;

use axum::{
    Form, Json,
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::application::{
    access::{CompanyDirectory, list_companies, require_company},
    invitations::{InvitationRepository, VerifiedIdentity, list_matching_invitations},
    sessions::{SessionRepository, SignInIdentity},
};

use super::AuthState;

const FLOW_COOKIE: &str = "ep_login";
pub(super) const ONBOARDING_COOKIE: &str = "ep_onboarding";
const SESSION_COOKIE: &str = "ep_session";

#[derive(Deserialize)]
pub(super) struct SignInForm {
    invitation: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct CallbackQuery {
    code: Option<String>,
    state: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub(super) struct CompanyDto {
    company_id: String,
    display_name: String,
}

#[derive(Serialize, ToSchema)]
pub(super) struct CompanyWorkspaceDto {
    company_id: String,
    display_name: String,
    can_manage_company: bool,
    can_manage_any_branch: bool,
    has_employee_access: bool,
}

pub(super) fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    let prefix = format!("{name}=");
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|line| line.to_str().ok())
        .flat_map(|line| line.split(';'))
        .find_map(|entry| entry.trim().strip_prefix(&prefix))
        .filter(|token| token.len() == 64 && token.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .map(str::to_owned)
}

pub(super) fn set_cookie(
    response: &mut Response,
    name: &str,
    value: &str,
    max_age: u32,
    secure: bool,
) {
    let secure = if secure { "; Secure" } else { "" };
    let cookie =
        format!("{name}={value}; Max-Age={max_age}; Path=/; HttpOnly; SameSite=Lax{secure}");
    response.headers_mut().append(
        header::SET_COOKIE,
        HeaderValue::from_str(&cookie).expect("cookie contains only controlled values"),
    );
}

pub(super) fn trusted_origin(headers: &HeaderMap, state: &AuthState) -> bool {
    headers
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
        == Some(&state.ui_origin)
}

pub(super) fn internal_error(error: impl std::fmt::Display) -> StatusCode {
    eprintln!("Session operation failed: {error}");
    StatusCode::INTERNAL_SERVER_ERROR
}

pub(super) async fn start(
    State(state): State<Arc<AuthState>>,
    headers: HeaderMap,
    Form(form): Form<SignInForm>,
) -> Result<Response, StatusCode> {
    if !trusted_origin(&headers, &state) {
        return Err(StatusCode::FORBIDDEN);
    }

    let invitation = form.invitation.as_deref().unwrap_or_default().trim();
    let invite_hash = if invitation.is_empty() {
        None
    } else if invitation.len() == 64 && invitation.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Some(Sha256::digest(invitation).to_vec())
    } else {
        return Ok(Redirect::to(&format!("{}/?sign_in=failed", state.ui_origin)).into_response());
    };
    let (provider, pending) = state.oidc.begin(invite_hash);
    let flow = state
        .sessions()
        .begin(pending)
        .await
        .map_err(internal_error)?;
    let mut response = Redirect::to(&provider).into_response();
    set_cookie(&mut response, FLOW_COOKIE, &flow, 600, state.secure_cookies);
    Ok(response)
}

pub(super) async fn callback(
    State(state): State<Arc<AuthState>>,
    headers: HeaderMap,
    Query(query): Query<CallbackQuery>,
) -> Result<Response, StatusCode> {
    let failed = || Redirect::to(&format!("{}/?sign_in=failed", state.ui_origin)).into_response();
    let (Some(flow), Some(code), Some(returned_state)) =
        (cookie(&headers, FLOW_COOKIE), query.code, query.state)
    else {
        return Ok(failed());
    };
    let Some(pending) = state
        .sessions()
        .consume(&flow, &returned_state)
        .await
        .map_err(internal_error)?
    else {
        return Ok(failed());
    };
    let Ok(identity) = state.oidc.verify(code, &pending).await else {
        return Ok(failed());
    };

    let user = if let Some(hash) = pending.invite_hash {
        let hash = hash
            .try_into()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        state
            .legacy_invitations()
            .claim(hash, &identity)
            .await
            .map_err(internal_error)?
            .map(|accepted| accepted.user_id)
    } else {
        state
            .sign_in_identity()
            .find_active_user(&identity)
            .await
            .map_err(internal_error)?
    };
    let has_invitation = !list_matching_invitations(state.email_invitations(), &identity)
        .await
        .map_err(internal_error)?
        .is_empty();
    if user.is_none() && !has_invitation {
        return Ok(failed());
    }
    revoke_browser_sessions(&state, &headers).await?;
    let destination = if has_invitation {
        format!("{}/invitations", state.ui_origin)
    } else {
        state.ui_origin.clone()
    };
    let mut response = Redirect::to(&destination).into_response();
    set_cookie(&mut response, FLOW_COOKIE, "", 0, state.secure_cookies);
    if let Some(user) = user {
        establish_session(&state, user, &mut response).await?;
    } else {
        set_cookie(&mut response, SESSION_COOKIE, "", 0, state.secure_cookies);
    }
    if has_invitation {
        let token = state
            .sessions()
            .create_onboarding(&identity)
            .await
            .map_err(internal_error)?;
        set_cookie(
            &mut response,
            ONBOARDING_COOKIE,
            &token,
            600,
            state.secure_cookies,
        );
    } else {
        set_cookie(
            &mut response,
            ONBOARDING_COOKIE,
            "",
            0,
            state.secure_cookies,
        );
    }
    Ok(response)
}

#[utoipa::path(post, path = "/api/auth/logout", responses((status = 204, description = "Session ended"), (status = 403, description = "Invalid origin")))]
pub(super) async fn logout(
    State(state): State<Arc<AuthState>>,
    headers: HeaderMap,
) -> Result<Response, StatusCode> {
    if !trusted_origin(&headers, &state) {
        return Err(StatusCode::FORBIDDEN);
    }
    revoke_browser_sessions(&state, &headers).await?;
    let mut response = StatusCode::NO_CONTENT.into_response();
    set_cookie(&mut response, SESSION_COOKIE, "", 0, state.secure_cookies);
    set_cookie(
        &mut response,
        ONBOARDING_COOKIE,
        "",
        0,
        state.secure_cookies,
    );
    Ok(response)
}

async fn revoke_browser_sessions(state: &AuthState, headers: &HeaderMap) -> Result<(), StatusCode> {
    if let Some(token) = cookie(headers, SESSION_COOKIE) {
        state
            .sessions()
            .revoke(&token)
            .await
            .map_err(internal_error)?;
    }
    if let Some(token) = cookie(headers, ONBOARDING_COOKIE) {
        state
            .sessions()
            .revoke_onboarding(&token)
            .await
            .map_err(internal_error)?;
    }
    Ok(())
}

pub(super) async fn establish_session(
    state: &AuthState,
    user: Uuid,
    response: &mut Response,
) -> Result<(), StatusCode> {
    let token = state
        .sessions()
        .create(user)
        .await
        .map_err(internal_error)?;
    set_cookie(
        response,
        SESSION_COOKIE,
        &token,
        28_800,
        state.secure_cookies,
    );
    Ok(())
}

pub(super) async fn invitation_identity(
    state: &AuthState,
    headers: &HeaderMap,
) -> Result<VerifiedIdentity, StatusCode> {
    let session = cookie(headers, SESSION_COOKIE);
    let onboarding = cookie(headers, ONBOARDING_COOKIE);
    state
        .sessions()
        .identity_for_invitations(session.as_deref(), onboarding.as_deref())
        .await
        .map_err(internal_error)?
        .ok_or(StatusCode::UNAUTHORIZED)
}

pub(super) async fn authenticated_user(
    state: &AuthState,
    headers: &HeaderMap,
) -> Result<Uuid, StatusCode> {
    let token = cookie(headers, SESSION_COOKIE).ok_or(StatusCode::UNAUTHORIZED)?;
    state
        .sessions()
        .user(&token)
        .await
        .map_err(internal_error)?
        .ok_or(StatusCode::UNAUTHORIZED)
}

pub(super) async fn company_context(
    state: &AuthState,
    headers: &HeaderMap,
    company: Uuid,
) -> Result<crate::application::access::CompanyContext, StatusCode> {
    let user = authenticated_user(state, headers).await?;
    require_company(state.company_access(), user, company)
        .await
        .map_err(internal_error)?
        .ok_or(StatusCode::NOT_FOUND)
}

#[utoipa::path(get, path = "/api/companies", responses((status = 200, body = Vec<CompanyDto>), (status = 401, description = "Sign-in required")))]
pub(super) async fn companies(
    State(state): State<Arc<AuthState>>,
    headers: HeaderMap,
) -> Result<Json<Vec<CompanyDto>>, StatusCode> {
    let user = authenticated_user(&state, &headers).await?;
    let companies = list_companies(state.company_directory(), user)
        .await
        .map_err(internal_error)?;
    Ok(Json(
        companies
            .into_iter()
            .map(|company| CompanyDto {
                company_id: company.company_id.to_string(),
                display_name: company.display_name,
            })
            .collect(),
    ))
}

#[utoipa::path(get, path = "/api/companies/{company_id}", params(("company_id" = String, Path)), responses((status = 200, body = CompanyWorkspaceDto), (status = 401, description = "Sign-in required"), (status = 404, description = "Company unavailable")))]
pub(super) async fn company(
    State(state): State<Arc<AuthState>>,
    Path(company_id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<CompanyWorkspaceDto>, StatusCode> {
    let user = authenticated_user(&state, &headers).await?;
    let context = require_company(state.company_access(), user, company_id)
        .await
        .map_err(internal_error)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let company = state
        .company_directory()
        .active_companies(user)
        .await
        .map_err(internal_error)?
        .into_iter()
        .find(|company| company.company_id == company_id)
        .ok_or(StatusCode::NOT_FOUND)?;
    Ok(Json(CompanyWorkspaceDto {
        company_id: company_id.to_string(),
        display_name: company.display_name,
        can_manage_company: context.policy.can_manage_company(),
        can_manage_any_branch: context.policy.can_manage_any_branch(),
        has_employee_access: context.policy.has_employee_access(),
    }))
}
