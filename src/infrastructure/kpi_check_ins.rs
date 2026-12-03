use std::collections::HashSet;

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::{
    application::{
        access::CompanyContext,
        kpi_check_ins::{
            AssignmentKey, CheckInEntry, CheckInHistory, CheckInInput, KpiCheckInRepository,
            KpiUpdaterRepository, UpdatableAssignment, UpdaterConfiguration,
        },
        kpi_reviewers::ReviewerOption,
        kpis::KpiError,
    },
    domain::kpi_check_ins::{ProgressMode, valid_date},
};

use super::{
    access::{ActorScope, ActorScopeError, actor_scope},
    kpi_reviewers::{ELIGIBLE, current_admin},
    postgres_transactions::lock_company,
};

pub struct PostgresKpiCheckIns {
    pool: PgPool,
}

impl PostgresKpiCheckIns {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    async fn read(&self) -> Result<Transaction<'_, Postgres>, KpiError> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await?;
        Ok(tx)
    }
}

async fn scope(
    tx: &mut Transaction<'_, Postgres>,
    actor: &CompanyContext,
) -> Result<ActorScope, KpiError> {
    actor_scope(&mut **tx, actor)
        .await
        .map_err(|error| match error {
            ActorScopeError::Inactive => KpiError::Forbidden,
            ActorScopeError::Storage(error) => error.into(),
        })
}

async fn lock_assignment(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    key: AssignmentKey,
) -> Result<i64, KpiError> {
    sqlx::query_scalar(
        "SELECT updater_revision FROM kpi_assignments
         WHERE company_id=$1 AND kpi_id=$2 AND employee_id=$3 FOR UPDATE",
    )
    .bind(company)
    .bind(key.kpi_id)
    .bind(key.employee_id)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(KpiError::NotFound)
}

async fn updater_ids(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    key: AssignmentKey,
) -> Result<Vec<Uuid>, KpiError> {
    Ok(sqlx::query_scalar(
        "SELECT updater_id FROM kpi_progress_updaters
         WHERE company_id=$1 AND kpi_id=$2 AND employee_id=$3 ORDER BY updater_id",
    )
    .bind(company)
    .bind(key.kpi_id)
    .bind(key.employee_id)
    .fetch_all(&mut **tx)
    .await?)
}

impl KpiUpdaterRepository for PostgresKpiCheckIns {
    async fn updaters(
        &self,
        actor: &CompanyContext,
        key: AssignmentKey,
    ) -> Result<UpdaterConfiguration, KpiError> {
        let mut tx = self.read().await?;
        current_admin(&mut tx, actor).await?;
        let company = actor.company_id;
        let revision=sqlx::query_scalar(
            "SELECT updater_revision FROM kpi_assignments WHERE company_id=$1 AND kpi_id=$2 AND employee_id=$3",
        ).bind(company).bind(key.kpi_id).bind(key.employee_id).fetch_optional(&mut *tx).await?.ok_or(KpiError::NotFound)?;
        let updater_ids = updater_ids(&mut tx, company, key).await?;
        let candidates = sqlx::query_as::<_, (Uuid, String, String)>(ELIGIBLE)
            .bind(company)
            .bind(None::<&[Uuid]>)
            .fetch_all(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(UpdaterConfiguration {
            revision,
            updater_ids,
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

    async fn replace_updaters(
        &self,
        actor: &CompanyContext,
        key: AssignmentKey,
        revision: i64,
        ids: Vec<Uuid>,
    ) -> Result<(), KpiError> {
        let mut tx = self.pool.begin().await?;
        let company = actor.company_id;
        lock_company(&mut tx, company).await?;
        current_admin(&mut tx, actor).await?;
        if lock_assignment(&mut tx, company, key).await? != revision {
            return Err(KpiError::Conflict);
        }
        super::legacy_kpi_migration::ensure_unlinked(&mut tx, company, key.kpi_id, key.employee_id)
            .await?;
        let existing: HashSet<_> = updater_ids(&mut tx, company, key)
            .await?
            .into_iter()
            .collect();
        let unique: HashSet<_> = ids.iter().copied().collect();
        if unique.len() != ids.len() {
            return Err(KpiError::InvalidUpdater);
        }
        let added: Vec<_> = unique.difference(&existing).copied().collect();
        if !added.is_empty() {
            let found = sqlx::query_as::<_, (Uuid, String, String)>(ELIGIBLE)
                .bind(company)
                .bind(&added)
                .fetch_all(&mut *tx)
                .await?;
            if found.len() != added.len() {
                return Err(KpiError::InvalidUpdater);
            }
        }
        sqlx::query("DELETE FROM kpi_progress_updaters WHERE company_id=$1 AND kpi_id=$2 AND employee_id=$3 AND NOT (updater_id=ANY($4))")
            .bind(company).bind(key.kpi_id).bind(key.employee_id).bind(&ids).execute(&mut *tx).await?;
        sqlx::query(
            "INSERT INTO kpi_progress_updaters(company_id,kpi_id,employee_id,updater_id)
            SELECT $1,$2,$3,unnest($4::uuid[])",
        )
        .bind(company)
        .bind(key.kpi_id)
        .bind(key.employee_id)
        .bind(added)
        .execute(&mut *tx)
        .await?;
        sqlx::query("UPDATE kpi_assignments SET updater_revision=nextval('kpi_updater_revision_seq') WHERE company_id=$1 AND kpi_id=$2 AND employee_id=$3")
            .bind(company).bind(key.kpi_id).bind(key.employee_id).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }
}

#[derive(sqlx::FromRow)]
struct ActiveAssignment {
    name: String,
    unit: String,
    progress_mode: String,
    starts_on: NaiveDate,
    ends_on: NaiveDate,
    target: Decimal,
    target_revision: i64,
    reviewer_id: Option<Uuid>,
    can_submit: bool,
    linked_goal_id: Option<Uuid>,
}

async fn active(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    key: AssignmentKey,
    actor: Uuid,
) -> Result<ActiveAssignment, KpiError> {
    sqlx::query_as(
        "SELECT k.name,k.unit,k.progress_mode,k.starts_on,k.ends_on,
                coalesce(a.target_override,k.default_target) AS target,a.target_revision,
                coalesce(a.reviewer_override_id,k.reviewer_id) AS reviewer_id,
                EXISTS(SELECT 1 FROM kpi_progress_updaters u
                 WHERE (u.company_id,u.kpi_id,u.employee_id)=(a.company_id,a.kpi_id,a.employee_id)
                 AND u.updater_id=$4) AS can_submit,
                l.goal_id AS linked_goal_id
         FROM kpi_assignments a
         JOIN kpis k ON (k.company_id,k.id)=(a.company_id,a.kpi_id)
         JOIN kpi_branch_requests r ON (r.company_id,r.kpi_id,r.branch_id)=(a.company_id,a.kpi_id,a.branch_id)
         LEFT JOIN legacy_kpi_goal_links l ON (l.company_id,l.kpi_id,l.employee_id)=(a.company_id,a.kpi_id,a.employee_id)
         WHERE a.company_id=$1 AND a.kpi_id=$2 AND a.employee_id=$3 AND r.status='active'",
    ).bind(company).bind(key.kpi_id).bind(key.employee_id).bind(actor)
    .fetch_optional(&mut **tx).await?.ok_or(KpiError::NotFound)
}

async fn actual(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    key: AssignmentKey,
    mode: ProgressMode,
) -> Result<Option<Decimal>, KpiError> {
    let query = match mode {
        ProgressMode::LatestValue => {
            "SELECT actual::text FROM kpi_check_ins WHERE company_id=$1 AND kpi_id=$2 AND employee_id=$3 ORDER BY effective_on DESC,id DESC LIMIT 1"
        }
        ProgressMode::Accumulate => {
            "SELECT sum(actual)::text FROM kpi_check_ins WHERE company_id=$1 AND kpi_id=$2 AND employee_id=$3"
        }
    };
    let value: Option<Option<String>> = sqlx::query_scalar(query)
        .bind(company)
        .bind(key.kpi_id)
        .bind(key.employee_id)
        .fetch_optional(&mut **tx)
        .await?;
    value
        .flatten()
        .map(|value| Decimal::from_str_exact(&value).map_err(|_| KpiError::ActualOutOfRange))
        .transpose()
}

fn progress_mode(key: &str) -> Result<ProgressMode, KpiError> {
    ProgressMode::from_key(key).ok_or_else(|| KpiError::Storage("invalid KPI progress mode".into()))
}

#[derive(sqlx::FromRow)]
struct EntryRow {
    id: i64,
    author_id: Uuid,
    name: String,
    company_employee_id: String,
    actual: Decimal,
    effective_on: NaiveDate,
    recorded_at: DateTime<Utc>,
    target_revision: i64,
    target: Decimal,
    note: Option<String>,
    evidence_url: Option<String>,
}

impl KpiCheckInRepository for PostgresKpiCheckIns {
    async fn append(
        &self,
        actor: &CompanyContext,
        key: AssignmentKey,
        input: CheckInInput,
    ) -> Result<(), KpiError> {
        let mut tx = self.pool.begin().await?;
        let company = actor.company_id;
        lock_assignment(&mut tx, company, key).await?;
        super::legacy_kpi_migration::ensure_unlinked(&mut tx, company, key.kpi_id, key.employee_id)
            .await?;
        let scope = scope(&mut tx, actor).await?;
        let employee = scope.employee_id.ok_or(KpiError::Forbidden)?;
        let assignment = active(&mut tx, company, key, employee).await?;
        if !assignment.can_submit {
            return Err(KpiError::Forbidden);
        }
        if !valid_date(
            input.effective_on,
            assignment.starts_on,
            assignment.ends_on,
            scope.today,
        ) {
            return Err(KpiError::InvalidCheckInDate);
        }
        sqlx::query(
            "INSERT INTO kpi_check_ins(company_id,kpi_id,employee_id,author_id,actual,effective_on,target_revision,target,note,evidence_url)
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)",
        ).bind(company).bind(key.kpi_id).bind(key.employee_id).bind(employee).bind(input.actual)
        .bind(input.effective_on).bind(assignment.target_revision).bind(assignment.target)
        .bind(input.note).bind(input.evidence_url).execute(&mut *tx).await?;
        if progress_mode(&assignment.progress_mode)? == ProgressMode::Accumulate {
            actual(&mut tx, company, key, ProgressMode::Accumulate).await?;
        }
        tx.commit().await?;
        Ok(())
    }

    async fn history(
        &self,
        actor: &CompanyContext,
        key: AssignmentKey,
        offset: u32,
    ) -> Result<CheckInHistory, KpiError> {
        let mut tx = self.read().await?;
        let company = actor.company_id;
        let scope = scope(&mut tx, actor).await?;
        let employee = scope.employee_id.ok_or(KpiError::NotFound)?;
        let assignment = active(&mut tx, company, key, employee).await?;
        if employee != key.employee_id
            && assignment.reviewer_id != Some(employee)
            && !assignment.can_submit
        {
            return Err(KpiError::NotFound);
        }
        let mode = progress_mode(&assignment.progress_mode)?;
        let current_actual = actual(&mut tx, company, key, mode).await?;
        let entries=sqlx::query_as::<_,EntryRow>(
            "SELECT c.id,c.author_id,e.name,e.company_employee_id,c.actual,c.effective_on,c.recorded_at,
                    c.target_revision,c.target,c.note,c.evidence_url
             FROM kpi_check_ins c JOIN employees e ON (e.company_id,e.id)=(c.company_id,c.author_id)
             WHERE c.company_id=$1 AND c.kpi_id=$2 AND c.employee_id=$3
             ORDER BY c.effective_on DESC,c.id DESC LIMIT 51 OFFSET $4",
        ).bind(company).bind(key.kpi_id).bind(key.employee_id).bind(i64::from(offset)).fetch_all(&mut *tx).await?;
        tx.commit().await?;
        Ok(CheckInHistory {
            linked_goal_id: assignment.linked_goal_id,
            name: assignment.name,
            unit: assignment.unit,
            mode,
            starts_on: assignment.starts_on,
            ends_on: assignment.ends_on,
            today: scope.today,
            target: assignment.target,
            current_actual,
            can_submit: assignment.can_submit && assignment.linked_goal_id.is_none(),
            entries: entries
                .into_iter()
                .map(|row| CheckInEntry {
                    id: row.id,
                    author: ReviewerOption {
                        id: row.author_id,
                        name: row.name,
                        company_employee_id: row.company_employee_id,
                    },
                    actual: row.actual,
                    effective_on: row.effective_on,
                    recorded_at: row.recorded_at,
                    target_revision: row.target_revision,
                    target: row.target,
                    note: row.note,
                    evidence_url: row.evidence_url,
                })
                .collect(),
        })
    }

    async fn updatable(
        &self,
        actor: &CompanyContext,
        offset: u32,
    ) -> Result<Vec<UpdatableAssignment>, KpiError> {
        let mut tx = self.read().await?;
        let Some(employee) = scope(&mut tx, actor).await?.employee_id else {
            return Ok(Vec::new());
        };
        let rows=sqlx::query_as::<_,(Uuid,Uuid,String,String,String)>(
            "SELECT u.kpi_id,u.employee_id,k.name,e.name,e.company_employee_id
             FROM kpi_progress_updaters u
             JOIN kpi_assignments a USING(company_id,kpi_id,employee_id)
             JOIN kpis k ON (k.company_id,k.id)=(a.company_id,a.kpi_id)
             JOIN employees e ON (e.company_id,e.id)=(a.company_id,a.employee_id)
             JOIN kpi_branch_requests r ON (r.company_id,r.kpi_id,r.branch_id)=(a.company_id,a.kpi_id,a.branch_id)
             WHERE u.company_id=$1 AND u.updater_id=$2 AND r.status='active'
               AND NOT EXISTS (SELECT 1 FROM legacy_kpi_goal_links l
                 WHERE (l.company_id,l.kpi_id,l.employee_id)=(u.company_id,u.kpi_id,u.employee_id))
             ORDER BY k.starts_on DESC,k.id,e.id LIMIT 51 OFFSET $3",
        ).bind(actor.company_id).bind(employee).bind(i64::from(offset)).fetch_all(&mut *tx).await?;
        tx.commit().await?;
        Ok(rows
            .into_iter()
            .map(
                |(kpi_id, employee_id, name, employee_name, company_employee_id)| {
                    UpdatableAssignment {
                        key: AssignmentKey {
                            kpi_id,
                            employee_id,
                        },
                        name,
                        employee: ReviewerOption {
                            id: employee_id,
                            name: employee_name,
                            company_employee_id,
                        },
                    }
                },
            )
            .collect())
    }
}
