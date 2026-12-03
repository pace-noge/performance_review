use chrono::NaiveDate;
use sqlx::{PgPool, Postgres, Transaction, types::Json};
use uuid::Uuid;

use crate::{
    application::{
        access::CompanyContext,
        review_cycles::{ReviewCycle, ReviewCyclesRepository, ReviewPeriod, WorkspaceOptions},
        reviews::{ReviewError as Error, authorize},
    },
    domain::{
        review_cycles::{
            CycleDefaults, GoalMode, PeriodConfig, ReviewCycleInput, ReviewPeriodInput,
            RoleTemplate,
        },
        review_templates::{Template, ValidationIssue},
    },
};

pub struct PostgresReviewCycles {
    pool: PgPool,
}

impl PostgresReviewCycles {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

pub(super) async fn validate_references(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    employees: &[Uuid],
    roles: &[RoleTemplate],
) -> Result<(), Error> {
    let count = sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM employees WHERE company_id=$1 AND id=ANY($2) AND active",
    )
    .bind(company)
    .bind(employees)
    .fetch_one(&mut **tx)
    .await?;
    if count != employees.len() as i64 {
        return Err(Error::Invalid(vec![ValidationIssue {
            field: "employees".into(),
            message: "Select active employees from this company.",
        }]));
    }
    for role in roles {
        let valid=sqlx::query_scalar::<_,bool>(
            "SELECT EXISTS(SELECT 1 FROM review_template_versions v JOIN review_templates t
               ON t.company_id=v.company_id AND t.id=v.template_id
               WHERE v.company_id=$1 AND v.template_id=$2 AND v.version=$3 AND v.published_at IS NOT NULL AND NOT t.archived)",
        ).bind(company).bind(role.template_id).bind(role.version).fetch_one(&mut **tx).await?;
        if !valid {
            return Err(Error::Invalid(vec![ValidationIssue {
                field: "roles".into(),
                message: "A selected template version is unpublished, archived, or unavailable.",
            }]));
        }
    }
    Ok(())
}

pub(super) async fn validate_policy_references(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    config: &PeriodConfig,
) -> Result<(), Error> {
    let goal_cycles: std::collections::HashSet<_> = config
        .role_settings
        .iter()
        .flatten()
        .filter(|row| row.goal_mode != GoalMode::Off)
        .filter_map(|row| row.goal_cycle_id.or(config.goal_cycle_id))
        .collect();
    for id in goal_cycles {
        let found = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM goal_cycles WHERE company_id=$1 AND id=$2)",
        )
        .bind(company)
        .bind(id)
        .fetch_one(&mut **tx)
        .await?;
        if !found {
            return Err(Error::Invalid(vec![ValidationIssue {
                field: "goal_cycle_id".into(),
                message: "Select a goal cycle from this company.",
            }]));
        }
    }
    for row in config
        .role_settings
        .iter()
        .flatten()
        .filter(|row| row.role_weight.is_some())
    {
        let choice = config
            .roles
            .iter()
            .find(|choice| choice.role == row.role)
            .ok_or(Error::Conflict)?;
        let Json(template)=sqlx::query_scalar::<_,Json<Template>>(
            "SELECT definition FROM review_template_versions WHERE company_id=$1 AND template_id=$2 AND version=$3",
        ).bind(company).bind(choice.template_id).bind(choice.version).fetch_one(&mut **tx).await?;
        if !template.scores_submission(row.role) {
            return Err(Error::Invalid(vec![ValidationIssue {
                field: "roles".into(),
                message: "Each weighted role needs a template that scores its submission.",
            }]));
        }
    }
    Ok(())
}

impl ReviewCyclesRepository for PostgresReviewCycles {
    async fn review_cycles(
        &self,
        actor: &CompanyContext,
        offset: u32,
    ) -> Result<Vec<ReviewCycle>, Error> {
        authorize(actor)?;
        let rows=sqlx::query_as::<_,(Uuid,String,Json<CycleDefaults>,i64)>("SELECT id,name,defaults,revision FROM review_cycles WHERE company_id=$1 ORDER BY lower(name),id LIMIT 51 OFFSET $2")
            .bind(actor.company_id).bind(i64::from(offset)).fetch_all(&self.pool).await?;
        Ok(rows
            .into_iter()
            .map(|(id, name, Json(defaults), revision)| ReviewCycle {
                id,
                revision,
                data: ReviewCycleInput { name, defaults },
            })
            .collect())
    }

    async fn review_periods(
        &self,
        actor: &CompanyContext,
        cycle: Uuid,
        offset: u32,
    ) -> Result<Vec<ReviewPeriod>, Error> {
        authorize(actor)?;
        let exists = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM review_cycles WHERE company_id=$1 AND id=$2)",
        )
        .bind(actor.company_id)
        .bind(cycle)
        .fetch_one(&self.pool)
        .await?;
        if !exists {
            return Err(Error::NotFound);
        }
        type Row = (
            Uuid,
            String,
            NaiveDate,
            NaiveDate,
            Json<PeriodConfig>,
            String,
            i64,
        );
        let rows=sqlx::query_as::<_,Row>(
            "SELECT id,name,evaluation_start,evaluation_end,config,state,revision FROM review_periods
             WHERE company_id=$1 AND cycle_id=$2 ORDER BY evaluation_start DESC,id LIMIT 51 OFFSET $3")
            .bind(actor.company_id).bind(cycle).bind(i64::from(offset)).fetch_all(&self.pool).await?;
        Ok(rows
            .into_iter()
            .map(
                |(id, name, evaluation_start, evaluation_end, Json(config), state, revision)| {
                    ReviewPeriod {
                        id,
                        revision,
                        state,
                        data: ReviewPeriodInput {
                            name,
                            evaluation_start,
                            evaluation_end,
                            config,
                        },
                    }
                },
            )
            .collect())
    }

    async fn review_cycle_options(
        &self,
        actor: &CompanyContext,
    ) -> Result<WorkspaceOptions, Error> {
        authorize(actor)?;
        let employees = sqlx::query_as(
            "SELECT id,name FROM employees WHERE company_id=$1 AND active ORDER BY lower(name),id",
        )
        .bind(actor.company_id)
        .fetch_all(&self.pool)
        .await?;
        let templates=sqlx::query_as(
            "SELECT v.template_id,v.version,v.definition->>'name' FROM review_template_versions v JOIN review_templates t
               ON t.company_id=v.company_id AND t.id=v.template_id
               WHERE v.company_id=$1 AND v.published_at IS NOT NULL AND NOT t.archived
               ORDER BY lower(v.definition->>'name'),v.template_id,v.version DESC",
        ).bind(actor.company_id).fetch_all(&self.pool).await?;
        let goal_cycles = sqlx::query_as(
            "SELECT id,name FROM goal_cycles WHERE company_id=$1 ORDER BY starts_on DESC,id",
        )
        .bind(actor.company_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(WorkspaceOptions {
            employees,
            templates,
            goal_cycles,
        })
    }

    async fn persist_review_cycle(
        &self,
        actor: &CompanyContext,
        existing: Option<(Uuid, i64)>,
        input: ReviewCycleInput,
    ) -> Result<Uuid, Error> {
        authorize(actor)?;
        let company = actor.company_id;
        let mut tx = self.pool.begin().await?;
        validate_references(&mut tx, company, &input.defaults.employees, &[]).await?;
        let id = match existing {
            Some((id, revision)) => {
                let changed=sqlx::query("UPDATE review_cycles SET name=$4,defaults=$5,revision=revision+1 WHERE company_id=$1 AND id=$2 AND revision=$3")
                    .bind(company).bind(id).bind(revision).bind(input.name.trim()).bind(Json(input.defaults)).execute(&mut *tx).await?;
                if changed.rows_affected() == 0 {
                    return Err(Error::Conflict);
                }
                id
            }
            None => {
                let id = Uuid::new_v4();
                sqlx::query(
                    "INSERT INTO review_cycles(id,company_id,name,defaults) VALUES($1,$2,$3,$4)",
                )
                .bind(id)
                .bind(company)
                .bind(input.name.trim())
                .bind(Json(input.defaults))
                .execute(&mut *tx)
                .await?;
                id
            }
        };
        tx.commit().await?;
        Ok(id)
    }

    async fn persist_review_period(
        &self,
        actor: &CompanyContext,
        cycle: Uuid,
        existing: Option<(Uuid, i64)>,
        input: ReviewPeriodInput,
    ) -> Result<Uuid, Error> {
        authorize(actor)?;
        let company = actor.company_id;
        let mut tx = self.pool.begin().await?;
        let parent = sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM review_cycles WHERE company_id=$1 AND id=$2 FOR SHARE",
        )
        .bind(company)
        .bind(cycle)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Error::NotFound)?;
        validate_references(
            &mut tx,
            company,
            &input.config.employees,
            &input.config.roles,
        )
        .await?;
        validate_policy_references(&mut tx, company, &input.config).await?;
        let id = match existing {
            Some((id, revision)) => {
                let changed=sqlx::query("UPDATE review_periods SET name=$5,evaluation_start=$6,evaluation_end=$7,config=$8,revision=revision+1
                    WHERE company_id=$1 AND cycle_id=$2 AND id=$3 AND revision=$4 AND state='draft'")
                    .bind(company).bind(parent).bind(id).bind(revision).bind(input.name.trim()).bind(input.evaluation_start)
                    .bind(input.evaluation_end).bind(Json(input.config)).execute(&mut *tx).await?;
                if changed.rows_affected() == 0 {
                    return Err(Error::Conflict);
                }
                id
            }
            None => {
                let id = Uuid::new_v4();
                sqlx::query("INSERT INTO review_periods(id,company_id,cycle_id,name,evaluation_start,evaluation_end,config) VALUES($1,$2,$3,$4,$5,$6,$7)")
                    .bind(id).bind(company).bind(parent).bind(input.name.trim()).bind(input.evaluation_start).bind(input.evaluation_end)
                    .bind(Json(input.config)).execute(&mut *tx).await?;
                id
            }
        };
        tx.commit().await?;
        Ok(id)
    }
}
