use super::postgres_transactions::lock_company;
use crate::application::{
    access::CompanyContext,
    company_data::CompanyDataError as Error,
    goals::GoalCategory,
    settings::{
        Policy, Profile, ProgressDateSettings, Selector, Settings, SettingsReader, SettingsWriter,
        Stage, Workflow,
    },
};
use sqlx::PgPool;
use uuid::Uuid;

pub struct PostgresSettings {
    pool: PgPool,
}

impl PostgresSettings {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[derive(sqlx::FromRow)]
struct SelectorRow {
    stage: i32,
    all_required: bool,
    kind: String,
    employee_id: Option<Uuid>,
    job_id: Option<Uuid>,
    position_id: Option<Uuid>,
}
pub(super) struct EffectiveApprovalPolicy {
    pub id: Uuid,
    pub parallel: bool,
}

/// Resolve the branch override first. A disabled override deliberately masks the company default.
pub(super) async fn effective_approval_policy<'e>(
    executor: impl sqlx::PgExecutor<'e>,
    company: Uuid,
    workflow: Workflow,
    branch: Option<Uuid>,
) -> Result<Option<EffectiveApprovalPolicy>, sqlx::Error> {
    let selected = sqlx::query_as::<_, (Uuid, bool, bool)>(
        "SELECT id,enabled,parallel FROM approval_policies WHERE company_id=$1 AND workflow=$2
           AND (branch_id=$3 OR branch_id IS NULL)
         ORDER BY branch_id NULLS LAST LIMIT 1",
    )
    .bind(company)
    .bind(workflow.key())
    .bind(branch)
    .fetch_optional(executor)
    .await?;
    Ok(selected.and_then(|(id, enabled, parallel)| {
        enabled.then_some(EffectiveApprovalPolicy { id, parallel })
    }))
}

pub(super) async fn goal_categories<'e>(
    executor: impl sqlx::PgExecutor<'e>,
    company: Uuid,
) -> Result<Vec<GoalCategory>, sqlx::Error> {
    Ok(sqlx::query_as::<_, (Uuid, Option<Uuid>, String)>(
        "SELECT id,parent_id,name FROM goal_categories WHERE company_id=$1 ORDER BY lower(name),id",
    )
    .bind(company)
    .fetch_all(executor)
    .await?
    .into_iter()
    .map(|(id, parent_id, name)| GoalCategory {
        id,
        parent_id,
        name,
    })
    .collect())
}

impl SettingsReader for PostgresSettings {
    async fn settings(&self, actor: &CompanyContext) -> Result<Settings, Error> {
        let company = actor.company_id;
        let (display_name, legal_name, code, time_zone) =
            sqlx::query_as::<_, (String, String, String, String)>(
                "SELECT display_name,legal_name,code,time_zone FROM companies WHERE id=$1",
            )
            .bind(company)
            .fetch_one(&self.pool)
            .await?;
        let mut tx = self.pool.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await?;
        let rows=sqlx::query_as::<_,(Uuid,Option<Uuid>,bool,String,bool)>(
            "SELECT id,branch_id,enabled,workflow,parallel FROM approval_policies WHERE company_id=$1 ORDER BY branch_id NULLS FIRST,workflow"
        ).bind(company).fetch_all(&mut *tx).await?;
        let mut policies = Vec::new();
        for (id, branch_id, enabled, workflow, parallel) in rows {
            let workflow = Workflow::from_key(&workflow)
                .ok_or_else(|| Error::Storage("invalid stored approval workflow".into()))?;
            if branch_id.is_some_and(|branch| !actor.policy.can_manage_branch(branch)) {
                continue;
            }
            let rows=sqlx::query_as::<_,SelectorRow>(
                "SELECT s.stage,s.all_required,r.kind,r.employee_id,r.job_id,r.position_id
                 FROM approval_policy_stages s JOIN approval_policy_selectors r USING(company_id,policy_id,stage)
                 WHERE s.company_id=$1 AND s.policy_id=$2 ORDER BY s.stage,r.ordinal"
            ).bind(company).bind(id).fetch_all(&mut *tx).await?;
            let mut stages: Vec<Stage> = Vec::new();
            let mut stage_number = None;
            for r in rows {
                if stage_number != Some(r.stage) {
                    stages.push(Stage {
                        all_required: r.all_required,
                        selectors: Vec::new(),
                    });
                    stage_number = Some(r.stage);
                }
                let selector = match (r.kind.as_str(), r.employee_id, r.job_id, r.position_id) {
                    ("manager", None, None, None) => Selector::Manager,
                    ("goal_owner", None, None, None) => Selector::GoalOwner,
                    ("employee", Some(id), None, None) => Selector::Employee(id),
                    ("job", None, Some(id), None) => Selector::Job(id),
                    ("position", None, None, Some(id)) => Selector::Position(id),
                    _ => return Err(Error::Storage("invalid stored approval selector".into())),
                };
                if let Some(stage) = stages.last_mut() {
                    stage.selectors.push(selector);
                }
            }
            policies.push(Policy {
                parallel,
                workflow,
                branch_id,
                enabled,
                stages,
            });
        }
        let employees = sqlx::query_as::<_, (Uuid, String)>(
            "SELECT id,name FROM employees WHERE company_id=$1 AND active ORDER BY lower(name),id",
        )
        .bind(company)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        let (individual,team,organization,company_required) = sqlx::query_as::<_,(bool,bool,bool,bool)>(
            "SELECT require_individual_progress_date,require_team_progress_date,
                    require_organization_progress_date,require_company_progress_date FROM companies WHERE id=$1"
        ).bind(company).fetch_one(&self.pool).await?;
        Ok(Settings {
            goal_categories: goal_categories(&self.pool, company).await?,
            progress_dates: ProgressDateSettings {
                individual,
                team,
                organization,
                company: company_required,
            },
            profile: Profile {
                display_name,
                legal_name,
                code,
                time_zone,
            },
            policies,
            employees,
        })
    }
}

impl SettingsWriter for PostgresSettings {
    async fn update_progress_dates(
        &self,
        company: Uuid,
        settings: ProgressDateSettings,
    ) -> Result<(), Error> {
        let mut tx = self.pool.begin().await?;
        lock_company(&mut tx, company).await?;
        sqlx::query("UPDATE companies SET require_individual_progress_date=$2,require_team_progress_date=$3,
                      require_organization_progress_date=$4,require_company_progress_date=$5 WHERE id=$1")
            .bind(company).bind(settings.individual).bind(settings.team).bind(settings.organization)
            .bind(settings.company).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }

    async fn add_goal_category(
        &self,
        company: Uuid,
        parent: Option<Uuid>,
        name: String,
    ) -> Result<Uuid, Error> {
        let id = Uuid::new_v4();
        let inserted = sqlx::query(
            "INSERT INTO goal_categories(id,company_id,parent_id,name)
             SELECT $1,$2,$3,$4 WHERE $3::uuid IS NULL OR EXISTS (
                 SELECT 1 FROM goal_categories WHERE company_id=$2 AND id=$3 AND parent_id IS NULL
             ) ON CONFLICT DO NOTHING",
        )
        .bind(id)
        .bind(company)
        .bind(parent)
        .bind(name)
        .execute(&self.pool)
        .await?;
        if inserted.rows_affected() == 0 {
            return Err(Error::Invalid);
        }
        Ok(id)
    }

    async fn update_profile(&self, company: Uuid, p: Profile) -> Result<(), Error> {
        let updated=sqlx::query(
            "UPDATE companies SET display_name=$2,legal_name=$3,code=$4,time_zone=$5
             WHERE id=$1 AND EXISTS(SELECT 1 FROM pg_timezone_names WHERE name=$5) AND ($5='UTC' OR $5 LIKE '%/%')"
        ).bind(company).bind(p.display_name).bind(p.legal_name).bind(p.code).bind(p.time_zone)
            .execute(&self.pool).await?;
        if updated.rows_affected() == 0 {
            return Err(Error::Invalid);
        }
        Ok(())
    }
    async fn set_policy(
        &self,
        company: Uuid,
        workflow: Workflow,
        branch: Option<Uuid>,
        enabled: Option<bool>,
        stages: Vec<Stage>,
        parallel: Option<bool>,
    ) -> Result<(), Error> {
        let mut tx = self.pool.begin().await?;
        lock_company(&mut tx, company).await?;
        if let Some(branch) = branch {
            let exists = sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM branches WHERE company_id=$1 AND id=$2)",
            )
            .bind(company)
            .bind(branch)
            .fetch_one(&mut *tx)
            .await?;
            if !exists {
                return Err(Error::NotFound);
            }
        }
        if let Some(enabled) = enabled {
            let id = sqlx::query_scalar::<_, Uuid>(
                "INSERT INTO approval_policies(id,company_id,branch_id,workflow,enabled,parallel)
                 VALUES($1,$2,$3,$4,$5,coalesce($6,false))
                 ON CONFLICT(company_id,branch_id,workflow) DO UPDATE SET enabled=excluded.enabled,
                     parallel=coalesce($6,approval_policies.parallel)
                 RETURNING id",
            )
            .bind(Uuid::new_v4())
            .bind(company)
            .bind(branch)
            .bind(workflow.key())
            .bind(enabled)
            .bind(parallel)
            .fetch_one(&mut *tx)
            .await?;
            if !enabled {
                tx.commit().await?;
                return Ok(());
            }
            sqlx::query("DELETE FROM approval_policy_stages WHERE company_id=$1 AND policy_id=$2")
                .bind(company)
                .bind(id)
                .execute(&mut *tx)
                .await?;
            for (index, stage) in stages.into_iter().enumerate() {
                let index = index as i32;
                sqlx::query("INSERT INTO approval_policy_stages(company_id,policy_id,stage,all_required) VALUES($1,$2,$3,$4)")
                    .bind(company).bind(id).bind(index).bind(stage.all_required).execute(&mut *tx).await?;
                for (ordinal, selector) in stage.selectors.into_iter().enumerate() {
                    let (kind, employee, job, position) = match selector {
                        Selector::Manager => ("manager", None, None, None),
                        Selector::GoalOwner => ("goal_owner", None, None, None),
                        Selector::Employee(id) => ("employee", Some(id), None, None),
                        Selector::Job(id) => ("job", None, Some(id), None),
                        Selector::Position(id) => ("position", None, None, Some(id)),
                    };
                    if let (Some(branch), Some(position)) = (branch, position) {
                        let matches = sqlx::query_scalar::<_, bool>(
                            "SELECT EXISTS(SELECT 1 FROM positions WHERE company_id=$1 AND branch_id=$2 AND id=$3)",
                        ).bind(company).bind(branch).bind(position).fetch_one(&mut *tx).await?;
                        if !matches {
                            return Err(Error::Invalid);
                        }
                    }
                    sqlx::query("INSERT INTO approval_policy_selectors(company_id,policy_id,stage,ordinal,kind,employee_id,job_id,position_id) VALUES($1,$2,$3,$4,$5,$6,$7,$8)")
                        .bind(company).bind(id).bind(index).bind(ordinal as i32).bind(kind).bind(employee).bind(job).bind(position)
                        .execute(&mut *tx).await?;
                }
            }
        } else {
            sqlx::query("DELETE FROM approval_policies WHERE company_id=$1 AND branch_id=$2 AND workflow=$3")
                .bind(company).bind(branch).bind(workflow.key()).execute(&mut *tx).await?;
        }
        tx.commit().await?;
        Ok(())
    }
}
