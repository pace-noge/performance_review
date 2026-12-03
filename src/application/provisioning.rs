use std::future::Future;

use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::access::AccessError;

pub struct ProvisionCompany {
    pub display_name: String,
    pub legal_name: String,
    pub code: String,
    pub admin_email: String,
}

pub struct ProvisionedCompany {
    pub company_id: Uuid,
    pub invitation_token: String,
}

pub trait CompanyProvisioning {
    fn create_with_admin_invite(
        &self,
        company_id: Uuid,
        command: &ProvisionCompany,
        token_hash: [u8; 32],
    ) -> impl Future<Output = Result<(), AccessError>> + Send;
}

pub async fn provision_company(
    repository: &impl CompanyProvisioning,
    command: &ProvisionCompany,
) -> Result<ProvisionedCompany, AccessError> {
    let company_id = Uuid::new_v4();
    let invitation_token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let token_hash = Sha256::digest(invitation_token.as_bytes()).into();
    repository
        .create_with_admin_invite(company_id, command, token_hash)
        .await?;
    Ok(ProvisionedCompany {
        company_id,
        invitation_token,
    })
}
