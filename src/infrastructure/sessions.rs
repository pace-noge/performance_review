use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

use crate::application::{
    access::AccessError,
    invitations::VerifiedIdentity,
    sessions::{PendingLogin, SessionRepository},
};

pub struct SessionStore {
    pool: PgPool,
}

fn token() -> String {
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}

fn hash(token: &str) -> [u8; 32] {
    Sha256::digest(token).into()
}

impl SessionStore {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl SessionRepository for SessionStore {
    async fn begin(&self, pending: PendingLogin) -> Result<String, AccessError> {
        let token = token();
        sqlx::query("DELETE FROM pending_logins WHERE expires_at <= now()")
            .execute(&self.pool)
            .await?;
        sqlx::query(
            "INSERT INTO pending_logins (browser_hash, state, nonce, verifier, invite_hash, expires_at)
             VALUES ($1, $2, $3, $4, $5, now() + interval '10 minutes')",
        )
        .bind(hash(&token).as_slice())
        .bind(pending.state)
        .bind(pending.nonce)
        .bind(pending.verifier)
        .bind(pending.invite_hash)
        .execute(&self.pool)
        .await?;
        Ok(token)
    }

    async fn consume(&self, token: &str, state: &str) -> Result<Option<PendingLogin>, AccessError> {
        let row = sqlx::query_as::<_, (String, String, String, Option<Vec<u8>>)>(
            "DELETE FROM pending_logins WHERE browser_hash = $1 AND state = $2 AND expires_at > now()
             RETURNING state, nonce, verifier, invite_hash",
        )
        .bind(hash(token).as_slice())
        .bind(state)
        .fetch_optional(&self.pool)
        .await?;
        Ok(
            row.map(|(state, nonce, verifier, invite_hash)| PendingLogin {
                state,
                nonce,
                verifier,
                invite_hash,
            }),
        )
    }

    async fn create(&self, user: Uuid) -> Result<String, AccessError> {
        let token = token();
        sqlx::query("DELETE FROM sessions WHERE expires_at <= now()")
            .execute(&self.pool)
            .await?;
        sqlx::query("INSERT INTO sessions VALUES ($1, $2, now() + interval '8 hours')")
            .bind(hash(&token).as_slice())
            .bind(user)
            .execute(&self.pool)
            .await?;
        Ok(token)
    }

    async fn user(&self, token: &str) -> Result<Option<Uuid>, AccessError> {
        Ok(sqlx::query_scalar(
            "SELECT s.user_id FROM sessions s JOIN users u ON u.id = s.user_id AND u.active
             WHERE s.token_hash = $1 AND s.expires_at > now()",
        )
        .bind(hash(token).as_slice())
        .fetch_optional(&self.pool)
        .await?)
    }

    async fn revoke(&self, token: &str) -> Result<(), AccessError> {
        sqlx::query("DELETE FROM sessions WHERE token_hash = $1")
            .bind(hash(token).as_slice())
            .execute(&self.pool)
            .await?;
        Ok(())
    }
    async fn create_onboarding(&self, identity: &VerifiedIdentity) -> Result<String, AccessError> {
        let token = token();
        sqlx::query("DELETE FROM onboarding_sessions WHERE expires_at <= now()")
            .execute(&self.pool)
            .await?;
        sqlx::query("INSERT INTO onboarding_sessions(token_hash,issuer,subject,email,expires_at) VALUES($1,$2,$3,$4,now()+interval '10 minutes')")
            .bind(hash(&token).as_slice()).bind(&identity.issuer).bind(&identity.subject).bind(&identity.email)
            .execute(&self.pool).await?;
        Ok(token)
    }

    async fn revoke_onboarding(&self, token: &str) -> Result<(), AccessError> {
        sqlx::query("DELETE FROM onboarding_sessions WHERE token_hash=$1")
            .bind(hash(token).as_slice())
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    async fn identity_for_invitations(
        &self,
        session: Option<&str>,
        onboarding: Option<&str>,
    ) -> Result<Option<VerifiedIdentity>, AccessError> {
        if let Some(token) = session
            && let Some(identity) = self.session_identity(token).await?
        {
            return Ok(Some(identity));
        }
        match onboarding {
            Some(token) => Ok(self.onboarding_identity(token).await?),
            None => Ok(None),
        }
    }
}

impl SessionStore {
    async fn onboarding_identity(
        &self,
        token: &str,
    ) -> Result<Option<VerifiedIdentity>, sqlx::Error> {
        let record = sqlx::query_as::<_, (String, String, String)>(
            "SELECT issuer,subject,email FROM onboarding_sessions WHERE token_hash=$1 AND expires_at>now()",
        ).bind(hash(token).as_slice()).fetch_optional(&self.pool).await?;
        Ok(record.map(|(issuer, subject, email)| VerifiedIdentity {
            issuer,
            subject,
            email,
        }))
    }

    async fn session_identity(&self, token: &str) -> Result<Option<VerifiedIdentity>, sqlx::Error> {
        let record = sqlx::query_as::<_, (String, String, String)>(
            "SELECT u.issuer,u.subject,coalesce(u.email,'') FROM sessions s JOIN users u ON u.id=s.user_id
             WHERE s.token_hash=$1 AND s.expires_at>now() AND u.active",
        )
        .bind(hash(token).as_slice())
        .fetch_optional(&self.pool)
        .await?;
        Ok(record.map(|(issuer, subject, email)| VerifiedIdentity {
            issuer,
            subject,
            email,
        }))
    }
}
