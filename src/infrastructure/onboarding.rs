use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::application::{
    access::AccessError,
    onboarding::{CompanyInvite, DeliveryAttempt, OnboardingRepository, ProviderIdentity},
};

pub struct PostgresOnboarding {
    pool: PgPool,
}

impl PostgresOnboarding {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl OnboardingRepository for PostgresOnboarding {
    async fn create_email_invite(
        &self,
        company: Uuid,
        email: &str,
        role: &str,
    ) -> Result<Option<Uuid>, AccessError> {
        let mut tx = self.pool.begin().await?;
        sqlx::query(
            "UPDATE company_email_invitations SET revoked_at=now()
             WHERE company_id=$1 AND email=$2 AND expires_at<=now()
             AND revoked_at IS NULL AND accepted_at IS NULL",
        )
        .bind(company)
        .bind(email)
        .execute(&mut *tx)
        .await?;
        let id = sqlx::query_scalar(
            "INSERT INTO company_email_invitations (id,company_id,email,role,expires_at)
             VALUES ($1,$2,$3,$4,now()+interval '24 hours')
             ON CONFLICT (company_id,email) WHERE accepted_at IS NULL AND revoked_at IS NULL DO NOTHING
             RETURNING id",
        ).bind(Uuid::new_v4()).bind(company).bind(email).bind(role).fetch_optional(&mut *tx).await?;
        tx.commit().await?;
        Ok(id)
    }

    async fn company_invites(&self, company: Uuid) -> Result<Vec<CompanyInvite>, AccessError> {
        let rows = sqlx::query_as::<_, (Uuid, String, String, DateTime<Utc>, String)>(
            "SELECT id,email,role,expires_at,
               CASE WHEN accepted_at IS NOT NULL THEN 'accepted'
                    WHEN revoked_at IS NOT NULL THEN 'revoked'
                    WHEN expires_at <= now() THEN 'expired'
                    WHEN delivery_status='sending' AND delivery_lease_until <= now() THEN 'failed'
                    ELSE delivery_status END
             FROM company_email_invitations WHERE company_id=$1 ORDER BY created_at DESC,id",
        )
        .bind(company)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|(id, email, role, expires_at, status)| CompanyInvite {
                id,
                email,
                role,
                expires_at,
                status,
            })
            .collect())
    }

    async fn revoke_email_invite(&self, company: Uuid, id: Uuid) -> Result<bool, AccessError> {
        let result = sqlx::query(
            "UPDATE company_email_invitations SET revoked_at=coalesce(revoked_at,now())
             WHERE company_id=$1 AND id=$2 AND accepted_at IS NULL",
        )
        .bind(company)
        .bind(id)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() != 0)
    }

    async fn begin_delivery(
        &self,
        company: Uuid,
        id: Uuid,
    ) -> Result<Option<DeliveryAttempt>, AccessError> {
        let lease = Uuid::new_v4();
        let email = sqlx::query_scalar::<_, String>(
            "UPDATE company_email_invitations SET delivery_status='sending',
                delivery_lease_id=$3,delivery_lease_until=now()+interval '2 minutes',
                expires_at=now()+interval '24 hours'
             WHERE company_id=$1 AND id=$2 AND accepted_at IS NULL AND revoked_at IS NULL
               AND (delivery_lease_until IS NULL OR delivery_lease_until <= now())
             RETURNING email",
        )
        .bind(company)
        .bind(id)
        .bind(lease)
        .fetch_optional(&self.pool)
        .await?;
        Ok(email.map(|email| DeliveryAttempt {
            id,
            lease,
            company_id: company,
            email,
        }))
    }

    async fn bind_delivery(
        &self,
        attempt: &DeliveryAttempt,
        identity: &ProviderIdentity,
    ) -> Result<bool, AccessError> {
        let result = sqlx::query(
            "UPDATE company_email_invitations SET issuer=$4,subject=$5
             WHERE company_id=$1 AND id=$2 AND delivery_lease_id=$3
               AND revoked_at IS NULL AND accepted_at IS NULL AND delivery_lease_until > now()
               AND (issuer IS NULL OR (issuer=$4 AND subject=$5))",
        )
        .bind(attempt.company_id)
        .bind(attempt.id)
        .bind(attempt.lease)
        .bind(&identity.issuer)
        .bind(&identity.subject)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() != 0)
    }

    async fn finish_delivery(
        &self,
        attempt: &DeliveryAttempt,
        sent: bool,
    ) -> Result<bool, AccessError> {
        let result = sqlx::query(
            "UPDATE company_email_invitations SET delivery_status=$4,delivery_lease_id=NULL,delivery_lease_until=NULL
             WHERE company_id=$1 AND id=$2 AND delivery_lease_id=$3",
        ).bind(attempt.company_id).bind(attempt.id).bind(attempt.lease)
            .bind(if sent {"sent"} else {"failed"}).execute(&self.pool).await?;
        Ok(result.rows_affected() != 0)
    }
}
