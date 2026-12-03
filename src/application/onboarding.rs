use std::future::Future;

use chrono::{DateTime, Utc};
use uuid::Uuid;

use super::access::{AccessError, CompanyContext};

pub struct CompanyInvite {
    pub id: Uuid,
    pub email: String,
    pub role: String,
    pub expires_at: DateTime<Utc>,
    pub status: String,
}

pub struct DeliveryAttempt {
    pub id: Uuid,
    pub lease: Uuid,
    pub company_id: Uuid,
    pub email: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Delivery {
    Sent,
    Failed,
    Unavailable,
}

pub struct ProviderIdentity {
    pub issuer: String,
    pub subject: String,
    pub needs_setup: bool,
}

pub trait OnboardingRepository {
    fn create_email_invite(
        &self,
        company: Uuid,
        email: &str,
        role: &str,
    ) -> impl Future<Output = Result<Option<Uuid>, AccessError>> + Send;
    fn company_invites(
        &self,
        company: Uuid,
    ) -> impl Future<Output = Result<Vec<CompanyInvite>, AccessError>> + Send;
    fn revoke_email_invite(
        &self,
        company: Uuid,
        id: Uuid,
    ) -> impl Future<Output = Result<bool, AccessError>> + Send;
    fn begin_delivery(
        &self,
        company: Uuid,
        id: Uuid,
    ) -> impl Future<Output = Result<Option<DeliveryAttempt>, AccessError>> + Send;
    fn bind_delivery(
        &self,
        attempt: &DeliveryAttempt,
        identity: &ProviderIdentity,
    ) -> impl Future<Output = Result<bool, AccessError>> + Send;
    fn finish_delivery(
        &self,
        attempt: &DeliveryAttempt,
        sent: bool,
    ) -> impl Future<Output = Result<bool, AccessError>> + Send;
}

pub trait AccountProvider {
    fn resolve(
        &self,
        email: &str,
    ) -> impl Future<Output = Result<ProviderIdentity, AccessError>> + Send;
    fn send_setup(
        &self,
        identity: &ProviderIdentity,
    ) -> impl Future<Output = Result<(), AccessError>> + Send;
}

pub trait InvitationMail {
    fn send_existing(&self, email: &str) -> impl Future<Output = Result<(), AccessError>> + Send;
}

pub fn admin_company(actor: &CompanyContext) -> Option<Uuid> {
    actor
        .policy
        .can_manage_company()
        .then_some(actor.company_id)
}

pub fn normalized_email(email: &str) -> Option<String> {
    let email = email.trim();
    (email.is_ascii()
        && email.len() <= 254
        && !email
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
        && email.split_once('@').is_some_and(|(local, domain)| {
            !local.is_empty() && !domain.is_empty() && !domain.contains('@')
        }))
    .then(|| email.to_ascii_lowercase())
}

pub async fn deliver(
    repository: &impl OnboardingRepository,
    provider: &impl AccountProvider,
    mail: &impl InvitationMail,
    company: Uuid,
    invitation: Uuid,
) -> Result<Delivery, AccessError> {
    let Some(attempt) = repository.begin_delivery(company, invitation).await? else {
        return Ok(Delivery::Unavailable);
    };
    let sent = match provider.resolve(&attempt.email).await {
        Ok(identity) if repository.bind_delivery(&attempt, &identity).await? => {
            let delivery = if identity.needs_setup {
                provider.send_setup(&identity).await
            } else {
                mail.send_existing(&attempt.email).await
            };
            if let Err(error) = &delivery {
                eprintln!("Invitation {invitation} delivery failed: {error}");
            }
            delivery.is_ok()
        }
        Ok(_) => false,
        Err(error) => {
            eprintln!("Invitation {invitation} identity resolution failed: {error}");
            false
        }
    };
    if !repository.finish_delivery(&attempt, sent).await? {
        return Ok(Delivery::Unavailable);
    }
    Ok(if sent {
        Delivery::Sent
    } else {
        Delivery::Failed
    })
}
