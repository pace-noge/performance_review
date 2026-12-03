use std::future::Future;

use uuid::Uuid;

use super::{access::AccessError, invitations::VerifiedIdentity};

pub struct PendingLogin {
    pub state: String,
    pub nonce: String,
    pub verifier: String,
    pub invite_hash: Option<Vec<u8>>,
}

pub trait SessionRepository {
    fn begin(
        &self,
        pending: PendingLogin,
    ) -> impl Future<Output = Result<String, AccessError>> + Send;
    fn consume(
        &self,
        token: &str,
        state: &str,
    ) -> impl Future<Output = Result<Option<PendingLogin>, AccessError>> + Send;
    fn create(&self, user: Uuid) -> impl Future<Output = Result<String, AccessError>> + Send;
    fn user(&self, token: &str) -> impl Future<Output = Result<Option<Uuid>, AccessError>> + Send;
    fn revoke(&self, token: &str) -> impl Future<Output = Result<(), AccessError>> + Send;
    fn create_onboarding(
        &self,
        identity: &VerifiedIdentity,
    ) -> impl Future<Output = Result<String, AccessError>> + Send;
    fn revoke_onboarding(
        &self,
        token: &str,
    ) -> impl Future<Output = Result<(), AccessError>> + Send;
    fn identity_for_invitations(
        &self,
        session: Option<&str>,
        onboarding: Option<&str>,
    ) -> impl Future<Output = Result<Option<VerifiedIdentity>, AccessError>> + Send;
}

pub trait SignInIdentity {
    /// Resolve an active account and synchronize its verified email.
    fn find_active_user(
        &self,
        identity: &VerifiedIdentity,
    ) -> impl Future<Output = Result<Option<Uuid>, AccessError>> + Send;
}
