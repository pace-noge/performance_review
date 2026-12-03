use sqlx::PgPool;
use uuid::Uuid;

use crate::application::{
    access::AccessError,
    provisioning::{CompanyProvisioning, ProvisionCompany},
};

pub struct PostgresProvisioning {
    pool: PgPool,
}

impl PostgresProvisioning {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl CompanyProvisioning for PostgresProvisioning {
    async fn create_with_admin_invite(
        &self,
        company_id: Uuid,
        command: &ProvisionCompany,
        token_hash: [u8; 32],
    ) -> Result<(), AccessError> {
        let mut transaction = self.pool.begin().await?;
        sqlx::query(
            "INSERT INTO companies (id, display_name, legal_name, code)
             VALUES ($1, $2, $3, $4)",
        )
        .bind(company_id)
        .bind(command.display_name.trim())
        .bind(command.legal_name.trim())
        .bind(command.code.trim())
        .execute(&mut *transaction)
        .await?;
        sqlx::query(
            "INSERT INTO company_invitations (id, company_id, email, token_hash, expires_at, role)
             VALUES ($1, $2, $3, $4, now() + interval '24 hours', 'company_admin')",
        )
        .bind(Uuid::new_v4())
        .bind(company_id)
        .bind(command.admin_email.trim())
        .bind(token_hash.as_slice())
        .execute(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(())
    }
}
