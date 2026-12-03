use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::application::{
    access::AccessError,
    invitations::{
        AcceptedInvitation, EmailInvitationRepository, InvitationRepository, MatchingInvitation,
        VerifiedIdentity,
    },
};

pub struct PostgresInvitations {
    pool: PgPool,
}

impl PostgresInvitations {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl InvitationRepository for PostgresInvitations {
    async fn claim(
        &self,
        token_hash: [u8; 32],
        identity: &VerifiedIdentity,
    ) -> Result<Option<AcceptedInvitation>, AccessError> {
        let mut tx = self.pool.begin().await?;
        let invitation = sqlx::query_as::<_, (Uuid, Uuid, String)>(
            "SELECT i.id, i.company_id, i.role
             FROM company_invitations i
             JOIN companies c ON c.id = i.company_id AND c.active
             WHERE i.token_hash = $1 AND lower(i.email) = lower($2)
               AND i.expires_at > clock_timestamp() AND i.accepted_at IS NULL
             FOR UPDATE OF i",
        )
        .bind(token_hash.as_slice())
        .bind(identity.email.trim())
        .fetch_optional(&mut *tx)
        .await?;
        let Some((invitation_id, company_id, role)) = invitation else {
            return Ok(None);
        };

        let Some(accepted) = grant_membership(&mut tx, company_id, &role, identity).await? else {
            return Ok(None);
        };

        sqlx::query("UPDATE company_invitations SET accepted_at = clock_timestamp() WHERE id = $1")
            .bind(invitation_id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;

        Ok(Some(accepted))
    }
}

async fn grant_membership(
    tx: &mut Transaction<'_, Postgres>,
    company_id: Uuid,
    role: &str,
    identity: &VerifiedIdentity,
) -> Result<Option<AcceptedInvitation>, AccessError> {
    let user_id = sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO users (id, issuer, subject, email) VALUES ($1, $2, $3, $4)
             ON CONFLICT (issuer, subject) DO UPDATE SET email = EXCLUDED.email
             WHERE users.active
             RETURNING id",
    )
    .bind(Uuid::new_v4())
    .bind(&identity.issuer)
    .bind(&identity.subject)
    .bind(&identity.email)
    .fetch_optional(&mut **tx)
    .await?;
    let Some(user_id) = user_id else {
        return Ok(None);
    };

    let membership_id = sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO company_memberships (id, company_id, user_id) VALUES ($1, $2, $3)
             ON CONFLICT (company_id, user_id) DO UPDATE SET user_id = EXCLUDED.user_id
             WHERE company_memberships.active
             RETURNING id",
    )
    .bind(Uuid::new_v4())
    .bind(company_id)
    .bind(user_id)
    .fetch_optional(&mut **tx)
    .await?;
    let Some(membership_id) = membership_id else {
        return Ok(None);
    };

    sqlx::query(
        "INSERT INTO access_grants (id, company_id, membership_id, role)
             VALUES ($1, $2, $3, $4)
             ON CONFLICT (company_id, membership_id, role, branch_id) DO NOTHING",
    )
    .bind(Uuid::new_v4())
    .bind(company_id)
    .bind(membership_id)
    .bind(role)
    .execute(&mut **tx)
    .await?;

    Ok(Some(AcceptedInvitation {
        user_id,
        company_id,
        membership_id,
    }))
}

#[derive(sqlx::FromRow)]
struct MatchingRow {
    id: Uuid,
    company_id: Uuid,
    company_name: String,
    role: String,
}

impl EmailInvitationRepository for PostgresInvitations {
    async fn matching(
        &self,
        identity: &VerifiedIdentity,
    ) -> Result<Vec<MatchingInvitation>, AccessError> {
        let rows = sqlx::query_as::<_, MatchingRow>(
            "SELECT i.id, i.company_id, c.display_name AS company_name, i.role
             FROM company_email_invitations i
             JOIN companies c ON c.id=i.company_id AND c.active
             LEFT JOIN users u ON u.issuer=i.issuer AND u.subject=i.subject
             LEFT JOIN company_memberships m ON m.company_id=i.company_id AND m.user_id=u.id
             WHERE i.issuer=$1 AND i.subject=$2 AND i.email=lower(btrim($3))
               AND i.revoked_at IS NULL AND i.accepted_at IS NULL AND i.expires_at>now()
               AND u.active IS DISTINCT FROM false AND m.active IS DISTINCT FROM false
             ORDER BY c.display_name, i.created_at, i.id",
        )
        .bind(&identity.issuer)
        .bind(&identity.subject)
        .bind(&identity.email)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|row| MatchingInvitation {
                id: row.id,
                company_id: row.company_id,
                company_name: row.company_name,
                role: row.role,
            })
            .collect())
    }

    async fn claim_email(
        &self,
        invitation_id: Uuid,
        identity: &VerifiedIdentity,
    ) -> Result<Option<AcceptedInvitation>, AccessError> {
        let mut tx = self.pool.begin().await?;
        let row = sqlx::query_as::<_, (Uuid, String, Option<Uuid>)>(
            "SELECT i.company_id, i.role, i.accepted_membership_id
             FROM company_email_invitations i
             JOIN companies c ON c.id=i.company_id AND c.active
             WHERE i.id=$1 AND i.issuer=$2 AND i.subject=$3 AND i.email=lower(btrim($4))
               AND i.revoked_at IS NULL AND (i.accepted_at IS NOT NULL OR i.expires_at>clock_timestamp())
             FOR UPDATE OF i",
        )
        .bind(invitation_id).bind(&identity.issuer).bind(&identity.subject).bind(&identity.email)
        .fetch_optional(&mut *tx).await?;
        let Some((company_id, role, already_accepted)) = row else {
            return Ok(None);
        };

        if let Some(membership_id) = already_accepted {
            let user_id = sqlx::query_scalar::<_, Uuid>(
                "SELECT m.user_id FROM company_memberships m JOIN users u ON u.id=m.user_id AND u.active
                 WHERE m.company_id=$1 AND m.id=$2 AND m.active AND u.issuer=$3 AND u.subject=$4",
            )
            .bind(company_id).bind(membership_id).bind(&identity.issuer).bind(&identity.subject)
            .fetch_optional(&mut *tx).await?;
            tx.commit().await?;
            return Ok(user_id.map(|user_id| AcceptedInvitation {
                user_id,
                company_id,
                membership_id,
            }));
        }

        let Some(accepted) = grant_membership(&mut tx, company_id, &role, identity).await? else {
            return Ok(None);
        };
        sqlx::query(
            "UPDATE company_email_invitations SET accepted_at=clock_timestamp(), accepted_membership_id=$2 WHERE id=$1",
        )
        .bind(invitation_id).bind(accepted.membership_id).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(Some(accepted))
    }
}
