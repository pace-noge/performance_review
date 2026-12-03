use std::future::Future;

use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::access::AccessError;

/// Identity claims validated by the configured identity provider adapter.
/// Construct this only after verifying the token and its email_verified claim.
pub struct VerifiedIdentity {
    pub issuer: String,
    pub subject: String,
    pub email: String,
}

pub struct AcceptedInvitation {
    pub user_id: Uuid,
    pub company_id: Uuid,
    pub membership_id: Uuid,
}

pub trait InvitationRepository {
    fn claim(
        &self,
        token_hash: [u8; 32],
        identity: &VerifiedIdentity,
    ) -> impl Future<Output = Result<Option<AcceptedInvitation>, AccessError>> + Send;
}

pub async fn accept_invitation(
    repository: &impl InvitationRepository,
    token: &str,
    identity: &VerifiedIdentity,
) -> Result<Option<AcceptedInvitation>, AccessError> {
    if token.len() != 64 || !token.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Ok(None);
    }

    repository
        .claim(Sha256::digest(token).into(), identity)
        .await
}

pub struct MatchingInvitation {
    pub id: Uuid,
    pub company_id: Uuid,
    pub company_name: String,
    pub role: String,
}

pub trait EmailInvitationRepository {
    fn matching(
        &self,
        identity: &VerifiedIdentity,
    ) -> impl Future<Output = Result<Vec<MatchingInvitation>, AccessError>> + Send;

    fn claim_email(
        &self,
        invitation_id: Uuid,
        identity: &VerifiedIdentity,
    ) -> impl Future<Output = Result<Option<AcceptedInvitation>, AccessError>> + Send;
}

pub async fn list_matching_invitations(
    repository: &impl EmailInvitationRepository,
    identity: &VerifiedIdentity,
) -> Result<Vec<MatchingInvitation>, AccessError> {
    repository.matching(identity).await
}

pub async fn accept_email_invitation(
    repository: &impl EmailInvitationRepository,
    invitation_id: Uuid,
    identity: &VerifiedIdentity,
) -> Result<Option<AcceptedInvitation>, AccessError> {
    repository.claim_email(invitation_id, identity).await
}
