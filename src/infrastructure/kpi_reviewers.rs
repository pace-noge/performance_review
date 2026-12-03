use std::collections::HashSet;

use chrono::NaiveDate;
use rust_decimal::Decimal;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::application::{
    access::CompanyContext,
    kpi_reviewers::{
        KpiReviewItem, KpiReviewerRepository, ReviewerAssignment, ReviewerChange,
        ReviewerConfiguration, ReviewerOption,
    },
    kpis::KpiError,
};

use super::access::{ActorScopeError, actor_scope, load_membership};

pub struct PostgresKpiReviewers {
    pool: PgPool,
}

impl PostgresKpiReviewers {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

pub(super) async fn current_admin(
    tx: &mut Transaction<'_, Postgres>,
    actor: &CompanyContext,
) -> Result<(), KpiError> {
    let current = load_membership(&mut **tx, actor.user_id, actor.company_id)
        .await
        .map_err(KpiError::Storage)?;
    if current.is_some_and(|row| {
        row.membership_id == actor.membership_id && row.policy.can_manage_company()
    }) {
        Ok(())
    } else {
        Err(KpiError::Forbidden)
    }
}

pub(super) const ELIGIBLE: &str = "SELECT e.id,e.name,e.company_employee_id FROM employees e
     JOIN company_memberships m ON m.company_id=e.company_id AND m.employee_id=e.id AND m.active
     JOIN users u ON u.id=m.user_id AND u.active
     WHERE e.company_id=$1 AND e.active AND ($2::uuid[] IS NULL OR e.id=ANY($2))
     ORDER BY lower(e.name),e.id";

#[derive(sqlx::FromRow)]
struct ReviewRow {
    kpi_id: Uuid,
    name: String,
    employee_id: Uuid,
    employee_name: String,
    company_employee_id: String,
    effective_target: Decimal,
    unit: String,
    starts_on: NaiveDate,
    ends_on: NaiveDate,
}

impl KpiReviewerRepository for PostgresKpiReviewers {
    async fn configuration(
        &self,
        actor: &CompanyContext,
        kpi: Uuid,
    ) -> Result<ReviewerConfiguration, KpiError> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await?;
        current_admin(&mut tx, actor).await?;
        let company = actor.company_id;
        let (revision, shared_reviewer_id) = sqlx::query_as(
            "SELECT reviewer_revision,reviewer_id FROM kpis WHERE company_id=$1 AND id=$2",
        )
        .bind(company)
        .bind(kpi)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(KpiError::NotFound)?;
        let assignments = sqlx::query_as::<_, (Uuid, String, String, Option<Uuid>)>(
            "SELECT e.id,e.name,e.company_employee_id,a.reviewer_override_id
             FROM kpi_assignments a JOIN employees e ON (e.company_id,e.id)=(a.company_id,a.employee_id)
             WHERE a.company_id=$1 AND a.kpi_id=$2 ORDER BY lower(e.name),e.id",
        ).bind(company).bind(kpi).fetch_all(&mut *tx).await?;
        let candidates = sqlx::query_as::<_, (Uuid, String, String)>(ELIGIBLE)
            .bind(company)
            .bind(None::<&[Uuid]>)
            .fetch_all(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(ReviewerConfiguration {
            revision,
            shared_reviewer_id,
            assignments: assignments
                .into_iter()
                .map(
                    |(id, name, company_employee_id, override_id)| ReviewerAssignment {
                        employee: ReviewerOption {
                            id,
                            name,
                            company_employee_id,
                        },
                        override_id,
                    },
                )
                .collect(),
            candidates: candidates
                .into_iter()
                .map(|(id, name, company_employee_id)| ReviewerOption {
                    id,
                    name,
                    company_employee_id,
                })
                .collect(),
        })
    }

    async fn save(
        &self,
        actor: &CompanyContext,
        kpi: Uuid,
        change: ReviewerChange,
    ) -> Result<(), KpiError> {
        let mut tx = self.pool.begin().await?;
        let company = actor.company_id;
        super::postgres_transactions::lock_company(&mut tx, company).await?;
        current_admin(&mut tx, actor).await?;
        let (revision, existing_shared): (i64, Option<Uuid>) = sqlx::query_as(
            "SELECT reviewer_revision,reviewer_id FROM kpis WHERE company_id=$1 AND id=$2 FOR UPDATE",
        ).bind(company).bind(kpi).fetch_optional(&mut *tx).await?.ok_or(KpiError::NotFound)?;
        if revision != change.revision {
            return Err(KpiError::Conflict);
        }
        let current: std::collections::HashMap<Uuid, Option<Uuid>> =
            sqlx::query_as::<_, (Uuid, Option<Uuid>)>(
                "SELECT employee_id,reviewer_override_id FROM kpi_assignments WHERE company_id=$1 AND kpi_id=$2",
            ).bind(company).bind(kpi).fetch_all(&mut *tx).await?.into_iter().collect();
        let mut new_reviewers = HashSet::new();
        if let Some(reviewer) = change
            .shared_reviewer_id
            .filter(|id| Some(*id) != existing_shared)
        {
            new_reviewers.insert(reviewer);
        }
        for (employee, reviewer) in &change.overrides {
            let existing = current.get(employee).ok_or(KpiError::InvalidEmployee)?;
            if *existing != Some(*reviewer) {
                new_reviewers.insert(*reviewer);
            }
        }
        if !new_reviewers.is_empty() {
            let ids: Vec<_> = new_reviewers.into_iter().collect();
            let found = sqlx::query_as::<_, (Uuid, String, String)>(ELIGIBLE)
                .bind(company)
                .bind(&ids)
                .fetch_all(&mut *tx)
                .await?;
            if found.len() != ids.len() {
                return Err(KpiError::InvalidReviewer);
            }
        }
        let (employees, reviewers): (Vec<_>, Vec<_>) = change.overrides.into_iter().unzip();
        sqlx::query(
            "UPDATE kpi_assignments a SET reviewer_override_id=(
                 SELECT reviewer_id FROM unnest($3::uuid[],$4::uuid[]) AS choices(employee_id,reviewer_id)
                 WHERE choices.employee_id=a.employee_id)
             WHERE a.company_id=$1 AND a.kpi_id=$2",
        ).bind(company).bind(kpi).bind(employees).bind(reviewers).execute(&mut *tx).await?;
        sqlx::query("UPDATE kpis SET reviewer_id=$3,reviewer_revision=reviewer_revision+1 WHERE company_id=$1 AND id=$2")
            .bind(company).bind(kpi).bind(change.shared_reviewer_id).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }

    async fn assigned(
        &self,
        actor: &CompanyContext,
        offset: u32,
    ) -> Result<Vec<KpiReviewItem>, KpiError> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await?;
        let scope = actor_scope(&mut *tx, actor)
            .await
            .map_err(|error| match error {
                ActorScopeError::Inactive => KpiError::Forbidden,
                ActorScopeError::Storage(error) => error.into(),
            })?;
        let Some(reviewer) = scope.employee_id else {
            return Ok(Vec::new());
        };
        let rows = sqlx::query_as::<_, ReviewRow>(
            "SELECT k.id AS kpi_id,k.name,e.id AS employee_id,e.name AS employee_name,e.company_employee_id,
                    coalesce(a.target_override,k.default_target) AS effective_target,k.unit,k.starts_on,k.ends_on
             FROM kpi_assignments a
             JOIN kpis k ON (k.company_id,k.id)=(a.company_id,a.kpi_id)
             JOIN employees e ON (e.company_id,e.id)=(a.company_id,a.employee_id)
             JOIN kpi_branch_requests r ON (r.company_id,r.kpi_id,r.branch_id)=(a.company_id,a.kpi_id,a.branch_id)
             WHERE a.company_id=$1 AND r.status='active'
               AND (a.reviewer_override_id=$2 OR (a.reviewer_override_id IS NULL AND k.reviewer_id=$2))
             ORDER BY k.starts_on DESC,k.id,e.id LIMIT 51 OFFSET $3",
        ).bind(actor.company_id).bind(reviewer).bind(i64::from(offset)).fetch_all(&mut *tx).await?;
        tx.commit().await?;
        Ok(rows
            .into_iter()
            .map(|row| KpiReviewItem {
                kpi_id: row.kpi_id,
                name: row.name,
                employee: ReviewerOption {
                    id: row.employee_id,
                    name: row.employee_name,
                    company_employee_id: row.company_employee_id,
                },
                effective_target: row.effective_target,
                unit: row.unit,
                starts_on: row.starts_on,
                ends_on: row.ends_on,
            })
            .collect())
    }
}
