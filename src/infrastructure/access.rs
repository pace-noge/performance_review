use chrono::NaiveDate;
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    application::access::{AccessError, AccessPorts, CompanyContext},
    domain::access::{AccessGrant, AccessPolicy},
};

pub struct PostgresAccess {
    pool: PgPool,
}

impl PostgresAccess {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[derive(sqlx::FromRow)]
pub(super) struct ActorScope {
    pub(super) employee_id: Option<Uuid>,
    pub(super) today: NaiveDate,
}

pub(super) enum ActorScopeError {
    Inactive,
    Storage(sqlx::Error),
}

/// Resolve a current employee link and local date for an existing company context.
pub(super) async fn actor_scope<'e>(
    executor: impl sqlx::PgExecutor<'e>,
    actor: &CompanyContext,
) -> Result<ActorScope, ActorScopeError> {
    sqlx::query_as(
        "SELECT e.id AS employee_id, (now() AT TIME ZONE c.time_zone)::date AS today
         FROM company_memberships m JOIN users u ON u.id=m.user_id AND u.active
         JOIN companies c ON c.id=m.company_id AND c.active
         LEFT JOIN employees e ON e.company_id=m.company_id AND e.id=m.employee_id AND e.active
         WHERE m.company_id=$1 AND m.id=$2 AND m.user_id=$3 AND m.active",
    )
    .bind(actor.company_id)
    .bind(actor.membership_id)
    .bind(actor.user_id)
    .fetch_optional(executor)
    .await
    .map_err(ActorScopeError::Storage)?
    .ok_or(ActorScopeError::Inactive)
}

#[derive(sqlx::FromRow)]
struct MembershipGrantRow {
    membership_id: Uuid,
    role: Option<String>,
    branch_id: Option<Uuid>,
}

impl AccessPorts for PostgresAccess {
    async fn active_membership(
        &self,
        user_id: Uuid,
        company_id: Uuid,
    ) -> Result<Option<CompanyContext>, AccessError> {
        load_membership(&self.pool, user_id, company_id).await
    }
}

pub(super) async fn load_membership<'e>(
    executor: impl sqlx::PgExecutor<'e>,
    user_id: Uuid,
    company_id: Uuid,
) -> Result<Option<CompanyContext>, AccessError> {
    let rows = sqlx::query_as::<_, MembershipGrantRow>(
        "SELECT m.id AS membership_id, g.role, g.branch_id
             FROM company_memberships m
             JOIN companies c ON c.id = m.company_id AND c.active
             JOIN users u ON u.id = m.user_id AND u.active
             LEFT JOIN access_grants g ON g.company_id = m.company_id AND g.membership_id = m.id
             WHERE m.user_id = $1 AND m.company_id = $2 AND m.active",
    )
    .bind(user_id)
    .bind(company_id)
    .fetch_all(executor)
    .await?;

    let Some(first) = rows.first() else {
        return Ok(None);
    };
    let membership_id = first.membership_id;
    let mut grants = Vec::new();
    for row in rows {
        let grant = match (row.role.as_deref(), row.branch_id) {
            (Some("company_admin"), None) => AccessGrant::CompanyAdmin,
            (Some("branch_admin"), Some(branch)) => AccessGrant::BranchAdmin(branch),
            (Some("employee"), None) => AccessGrant::Employee,
            (None, None) => continue,
            _ => return Err("invalid stored access grant".into()),
        };
        grants.push(grant);
    }

    Ok(Some(CompanyContext {
        membership_id,
        company_id,
        user_id,
        policy: AccessPolicy::new(grants),
    }))
}

impl crate::application::access::CompanyDirectory for PostgresAccess {
    async fn active_companies(
        &self,
        user_id: Uuid,
    ) -> Result<Vec<crate::application::access::CompanySummary>, AccessError> {
        let companies = sqlx::query_as::<_, (Uuid, String)>(
            "SELECT c.id, c.display_name
             FROM company_memberships m
             JOIN companies c ON c.id = m.company_id AND c.active
             JOIN users u ON u.id = m.user_id AND u.active
             WHERE m.user_id = $1 AND m.active
             ORDER BY c.display_name, c.id",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(companies
            .into_iter()
            .map(
                |(company_id, display_name)| crate::application::access::CompanySummary {
                    company_id,
                    display_name,
                },
            )
            .collect())
    }
}

impl crate::application::sessions::SignInIdentity for PostgresAccess {
    async fn find_active_user(
        &self,
        identity: &crate::application::invitations::VerifiedIdentity,
    ) -> Result<Option<Uuid>, AccessError> {
        Ok(
            sqlx::query_scalar(
                "UPDATE users SET email = $3 WHERE issuer = $1 AND subject = $2 AND active RETURNING id",
            )
            .bind(&identity.issuer)
            .bind(&identity.subject)
            .bind(&identity.email)
            .fetch_optional(&self.pool)
            .await?,
        )
    }
}
