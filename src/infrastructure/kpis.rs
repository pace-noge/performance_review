use chrono::NaiveDate;
use rust_decimal::Decimal;
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    application::kpis::{DraftRecord, DraftSummary, ExistingDraft, KpiDraftRepository, KpiError},
    domain::{
        kpi_check_ins::ProgressMode,
        kpis::{Assignment, Draft},
    },
};

pub struct PostgresKpis {
    pool: PgPool,
}

impl PostgresKpis {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl From<sqlx::Error> for KpiError {
    fn from(error: sqlx::Error) -> Self {
        Self::Storage(error.into())
    }
}

#[derive(sqlx::FromRow)]
struct DraftRow {
    progress_mode: String,
    revision: i64,
    submitted: bool,
    name: String,
    description: String,
    unit: String,
    default_target: Decimal,
    starts_on: NaiveDate,
    ends_on: NaiveDate,
}

impl KpiDraftRepository for PostgresKpis {
    async fn list(&self, company: Uuid, offset: u32) -> Result<Vec<DraftSummary>, KpiError> {
        let rows = sqlx::query_as::<_, (Uuid, String, bool)>(
            "SELECT id,name,submitted_at IS NOT NULL FROM kpis
             WHERE company_id=$1 ORDER BY lower(name),id LIMIT 51 OFFSET $2",
        )
        .bind(company)
        .bind(i64::from(offset))
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|(id, name, submitted)| DraftSummary {
                id,
                name,
                submitted,
            })
            .collect())
    }
    async fn save(
        &self,
        company: Uuid,
        existing: Option<ExistingDraft>,
        draft: Draft,
    ) -> Result<Uuid, KpiError> {
        let mut tx = self.pool.begin().await?;
        let id = if let Some(existing) = existing {
            let (revision, submitted): (i64, bool) = sqlx::query_as(
                "SELECT revision,submitted_at IS NOT NULL FROM kpis WHERE company_id=$1 AND id=$2 FOR UPDATE",
            )
            .bind(company)
            .bind(existing.id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(KpiError::NotFound)?;
            if submitted || revision != existing.revision {
                return Err(KpiError::Conflict);
            }
            existing.id
        } else {
            Uuid::new_v4()
        };

        let (employees, targets): (Vec<_>, Vec<_>) = draft
            .assignments
            .into_iter()
            .map(|row| (row.employee_id, row.target_override))
            .unzip();
        let found: i64 =
            sqlx::query_scalar("SELECT count(*) FROM employees WHERE company_id=$1 AND id=ANY($2)")
                .bind(company)
                .bind(&employees)
                .fetch_one(&mut *tx)
                .await?;
        if found as usize != employees.len() {
            return Err(KpiError::InvalidEmployee);
        }

        sqlx::query(
            "INSERT INTO kpis(company_id,id,name,description,unit,default_target,starts_on,ends_on,progress_mode)
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,coalesce($10,'latest_value'))
             ON CONFLICT (company_id,id) DO UPDATE SET name=EXCLUDED.name,
                description=EXCLUDED.description,unit=EXCLUDED.unit,
                default_target=EXCLUDED.default_target,starts_on=EXCLUDED.starts_on,
                ends_on=EXCLUDED.ends_on,progress_mode=coalesce($10,kpis.progress_mode),revision=kpis.revision+1,
                reviewer_revision=kpis.reviewer_revision + CASE WHEN EXISTS (
                    SELECT 1 FROM kpi_assignments a WHERE a.company_id=$1 AND a.kpi_id=$2
                      AND NOT (a.employee_id=ANY($9))
                ) OR (SELECT count(*) FROM kpi_assignments a WHERE a.company_id=$1 AND a.kpi_id=$2)
                    <> cardinality($9::uuid[]) THEN 1 ELSE 0 END",
        )
        .bind(company)
        .bind(id)
        .bind(draft.name.trim())
        .bind(draft.description)
        .bind(draft.unit.trim())
        .bind(draft.default_target)
        .bind(draft.starts_on)
        .bind(draft.ends_on)
        .bind(&employees)
        .bind(draft.progress_mode.map(ProgressMode::key))
        .execute(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM kpi_assignments WHERE company_id=$1 AND kpi_id=$2 AND NOT (employee_id=ANY($3))")
            .bind(company)
            .bind(id)
            .bind(&employees)
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "WITH inserted AS (
                INSERT INTO kpi_assignments(company_id,kpi_id,employee_id,target_override)
                SELECT $1,$2,employee,target FROM unnest($3::uuid[],$4::numeric[]) AS data(employee,target)
                ON CONFLICT DO NOTHING RETURNING employee_id
             )
             INSERT INTO kpi_progress_updaters(company_id,kpi_id,employee_id,updater_id)
             SELECT $1,$2,employee_id,employee_id FROM inserted",
        )
        .bind(company).bind(id).bind(&employees).bind(&targets).execute(&mut *tx).await?;
        sqlx::query(
            "UPDATE kpi_assignments a SET target_override=data.target
             FROM unnest($3::uuid[],$4::numeric[]) AS data(employee,target)
             WHERE a.company_id=$1 AND a.kpi_id=$2 AND a.employee_id=data.employee
               AND a.target_override IS DISTINCT FROM data.target",
        )
        .bind(company)
        .bind(id)
        .bind(&employees)
        .bind(&targets)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(id)
    }

    async fn find(&self, company: Uuid, id: Uuid) -> Result<DraftRecord, KpiError> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await?;
        let row = sqlx::query_as::<_, DraftRow>(
            "SELECT revision,progress_mode,submitted_at IS NOT NULL AS submitted,name,description,unit,default_target,starts_on,ends_on
             FROM kpis WHERE company_id=$1 AND id=$2",
        )
        .bind(company)
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(KpiError::NotFound)?;
        let assignments = sqlx::query_as::<_, (Uuid, Option<Decimal>)>(
            "SELECT employee_id,target_override FROM kpi_assignments
             WHERE company_id=$1 AND kpi_id=$2 ORDER BY employee_id",
        )
        .bind(company)
        .bind(id)
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .map(|(employee_id, target_override)| Assignment {
            employee_id,
            target_override,
        })
        .collect();
        tx.commit().await?;
        Ok(DraftRecord {
            id,
            revision: row.revision,
            submitted: row.submitted,
            draft: Draft {
                progress_mode: Some(
                    ProgressMode::from_key(&row.progress_mode)
                        .ok_or_else(|| KpiError::Storage("invalid KPI progress mode".into()))?,
                ),
                name: row.name,
                description: row.description,
                unit: row.unit,
                default_target: row.default_target,
                starts_on: row.starts_on,
                ends_on: row.ends_on,
                assignments,
            },
        })
    }
}

impl crate::application::kpis::KpiSubmissionRepository for PostgresKpis {
    async fn submit(
        &self,
        actor: &crate::application::access::CompanyContext,
        existing: ExistingDraft,
    ) -> Result<Vec<crate::application::kpis::BranchSubmission>, KpiError> {
        use crate::application::{kpis::BranchSubmission, settings::Workflow};

        use super::{
            access::{ActorScopeError, actor_scope},
            approvals::resolve_kpi_stages,
            postgres_transactions::lock_company,
            settings::effective_approval_policy,
        };

        let company = actor.company_id;
        let mut tx = self.pool.begin().await?;
        lock_company(&mut tx, company).await?;
        let scope = actor_scope(&mut *tx, actor)
            .await
            .map_err(|error| match error {
                ActorScopeError::Inactive => KpiError::Forbidden,
                ActorScopeError::Storage(error) => KpiError::Storage(error.into()),
            })?;
        let (revision, submitted_at): (i64, bool) = sqlx::query_as(
            "SELECT revision,submitted_at IS NOT NULL FROM kpis
             WHERE company_id=$1 AND id=$2 FOR UPDATE",
        )
        .bind(company)
        .bind(existing.id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(KpiError::NotFound)?;
        if submitted_at || revision != existing.revision {
            return Err(KpiError::Conflict);
        }

        let assignments: Vec<(Uuid, Option<Uuid>)> = sqlx::query_as(
            "SELECT a.employee_id,w.branch_id
             FROM kpi_assignments a
             JOIN employees e ON e.company_id=a.company_id AND e.id=a.employee_id
             LEFT JOIN work_assignments w ON w.company_id=a.company_id AND w.employee_id=a.employee_id
                 AND e.active AND w.starts_on<=$3 AND (w.ends_on IS NULL OR w.ends_on>$3)
             WHERE a.company_id=$1 AND a.kpi_id=$2 ORDER BY a.employee_id",
        )
        .bind(company)
        .bind(existing.id)
        .bind(scope.today)
        .fetch_all(&mut *tx)
        .await?;
        if assignments.is_empty() {
            return Err(KpiError::NoAssignments);
        }
        let mut branches = std::collections::BTreeMap::<Uuid, Vec<Uuid>>::new();
        for (employee, branch) in assignments {
            let branch = branch.ok_or(KpiError::InvalidAssignment(employee))?;
            branches.entry(branch).or_default().push(employee);
        }
        let mut routes = Vec::with_capacity(branches.len());
        for (branch, employees) in branches {
            let policy =
                effective_approval_policy(&mut *tx, company, Workflow::KpiCreation, Some(branch))
                    .await?;
            let (parallel, stages) = match policy {
                Some(policy) => (
                    policy.parallel,
                    resolve_kpi_stages(
                        &mut tx,
                        company,
                        policy.id,
                        branch,
                        &employees,
                        scope.employee_id,
                        scope.today,
                    )
                    .await?,
                ),
                None => (false, Vec::new()),
            };
            routes.push((branch, employees, parallel, stages));
        }

        let mut outcomes = Vec::with_capacity(routes.len());
        for (branch, employees, parallel, stages) in routes {
            let requires_approval = !stages.is_empty();
            sqlx::query(
                "INSERT INTO kpi_branch_requests(company_id,kpi_id,branch_id,submitted_by,status,parallel)
                 VALUES($1,$2,$3,$4,$5,$6)",
            )
            .bind(company).bind(existing.id).bind(branch).bind(actor.membership_id)
            .bind(if requires_approval { "pending" } else { "active" })
            .bind(parallel).execute(&mut *tx).await?;
            sqlx::query(
                "UPDATE kpi_assignments a SET branch_id=$3,
                     submitted_target=coalesce(a.target_override,k.default_target)
                 FROM kpis k WHERE k.company_id=a.company_id AND k.id=a.kpi_id
                   AND a.company_id=$1 AND a.kpi_id=$2 AND a.employee_id=ANY($4)",
            )
            .bind(company)
            .bind(existing.id)
            .bind(branch)
            .bind(employees)
            .execute(&mut *tx)
            .await?;
            for stage in stages {
                sqlx::query(
                    "INSERT INTO kpi_branch_stages(company_id,kpi_id,branch_id,stage,all_required)
                     VALUES($1,$2,$3,$4,$5)",
                )
                .bind(company)
                .bind(existing.id)
                .bind(branch)
                .bind(stage.stage)
                .bind(stage.all_required)
                .execute(&mut *tx)
                .await?;
                sqlx::query(
                    "INSERT INTO kpi_branch_approvers(company_id,kpi_id,branch_id,stage,employee_id)
                     SELECT $1,$2,$3,$4,unnest($5::uuid[])",
                )
                .bind(company).bind(existing.id).bind(branch).bind(stage.stage).bind(stage.approvers)
                .execute(&mut *tx).await?;
            }
            outcomes.push(BranchSubmission {
                branch_id: branch,
                requires_approval,
            });
        }
        sqlx::query(
            "UPDATE kpis SET submitted_at=now(),revision=revision+1 WHERE company_id=$1 AND id=$2",
        )
        .bind(company)
        .bind(existing.id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(outcomes)
    }
}
