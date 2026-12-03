use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use sqlx::{PgPool, Postgres, Transaction, types::Json};
use uuid::Uuid;

use crate::{
    application::{
        access::CompanyContext,
        review_releases::{
            ReleasedFeedback, ResultEntry, ResultPreview, ResultScore, ResultSnapshot,
            ReviewReleasesRepository,
        },
        review_reviewer_setup::{invalid, role_key},
        reviews::{ReviewError as Error, authorize},
    },
    domain::{
        review_cycles::{GoalMode, PeriodConfig},
        review_period_scoring::{PeriodScore, combine_breakdown, role_breakdown},
        review_scoring::Response,
        review_templates::Template,
    },
};

use super::{
    access::actor_scope, review_reviewer_setup::current_employee, review_tasks::score_role,
};

async fn admin_for_result(
    tx: &mut Transaction<'_, Postgres>,
    actor: &CompanyContext,
    employee: Uuid,
) -> Result<(), Error> {
    authorize(actor)?;
    actor_scope(&mut **tx, actor).await?;
    let linked = sqlx::query_scalar::<_, Option<Uuid>>(
        "SELECT employee_id FROM company_memberships WHERE company_id=$1 AND id=$2",
    )
    .bind(actor.company_id)
    .bind(actor.membership_id)
    .fetch_one(&mut **tx)
    .await?;
    if linked == Some(employee) {
        return Err(Error::Forbidden);
    }
    Ok(())
}

fn released_preview(snapshot: ResultSnapshot, released_at: DateTime<Utc>) -> ResultPreview {
    ResultPreview {
        snapshot,
        required_remaining: 0,
        submitted: 0,
        released_at: Some(released_at),
    }
}

async fn saved_result(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    period: Uuid,
    employee: Uuid,
) -> Result<Option<ResultPreview>, Error> {
    let row = sqlx::query_as::<_,(Json<ResultSnapshot>, DateTime<Utc>)>(
        "SELECT snapshot,released_at FROM review_releases WHERE company_id=$1 AND period_id=$2 AND employee_id=$3")
        .bind(company).bind(period).bind(employee).fetch_optional(&mut **tx).await?;
    Ok(row.map(|(Json(snapshot), time)| released_preview(snapshot, time)))
}

async fn preview(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    period_id: Uuid,
    employee_id: Uuid,
) -> Result<ResultPreview, Error> {
    if let Some(snapshot) = saved_result(tx, company, period_id, employee_id).await? {
        return Ok(snapshot);
    }
    let (period, employee, Json(config)) =
        sqlx::query_as::<_, (String, String, Json<PeriodConfig>)>(
            "SELECT p.name,e.name,p.config FROM review_period_participants pa
         JOIN review_periods p ON p.company_id=pa.company_id AND p.id=pa.period_id
         JOIN employees e ON e.company_id=pa.company_id AND e.id=pa.employee_id
         WHERE pa.company_id=$1 AND pa.period_id=$2 AND pa.employee_id=$3",
        )
        .bind(company)
        .bind(period_id)
        .bind(employee_id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(Error::NotFound)?;
    let required_remaining = sqlx::query_scalar::<_,i64>(
        "SELECT count(*) FROM review_assignments WHERE company_id=$1 AND period_id=$2 AND employee_id=$3
         AND required AND state IN ('assigned','draft')")
        .bind(company).bind(period_id).bind(employee_id).fetch_one(&mut **tx).await?;
    let rows = sqlx::query_as::<_,(Uuid,i64,String,Option<Decimal>,Option<Json<Template>>,Option<Json<Vec<Response>>>)>(
        "SELECT a.id,s.revision,a.role,
           CASE WHEN s.score->>'status'='complete' THEN (s.score->>'total')::numeric END,
           CASE WHEN a.role<>'peer' THEN v.definition END,
           CASE WHEN a.role<>'peer' THEN s.answers END
         FROM review_assignments a
         JOIN review_submissions s ON s.company_id=a.company_id AND s.assignment_id=a.id AND s.revision=a.revision
         JOIN review_template_versions v ON v.company_id=a.company_id AND v.template_id=a.template_id AND v.version=a.template_version
         WHERE a.company_id=$1 AND a.period_id=$2 AND a.employee_id=$3 AND a.state='submitted'
         ORDER BY a.stage,a.role,a.id")
        .bind(company).bind(period_id).bind(employee_id).fetch_all(&mut **tx).await?;
    let submitted = rows.len() as i64;
    let mut scores = Vec::new();
    let mut feedback = Vec::new();
    for (assignment_id, revision, role, total, definition, answers) in rows {
        let role = score_role(&role)?;
        if let Some(total) = total {
            scores.push((role, total));
        }
        if let (Some(Json(mut template)), Some(Json(answers))) = (definition, answers) {
            let legacy = template.is_legacy();
            for category in &mut template.categories {
                category
                    .indicators
                    .retain(|item| !legacy || item.roles.contains(&role));
            }
            template
                .categories
                .retain(|category| !category.indicators.is_empty());
            feedback.push(ReleasedFeedback {
                role,
                template,
                answers,
                assignment_id,
                revision,
            });
        }
    }
    let mut goal_scores = Vec::new();
    if let Some(settings) = config
        .role_settings
        .iter()
        .flatten()
        .find(|row| row.goal_mode == GoalMode::Score)
    {
        goal_scores = sqlx::query_scalar::<_,Decimal>(
            "SELECT progress FROM review_goal_snapshots WHERE company_id=$1 AND period_id=$2 AND employee_id=$3
             AND role=$4 AND outcome<>'dropped' AND progress IS NOT NULL")
            .bind(company).bind(period_id).bind(employee_id).bind(role_key(settings.role)).fetch_all(&mut **tx).await?;
    }
    let roles = role_breakdown(&config, &scores, &goal_scores);
    let score = match combine_breakdown(&config, &roles) {
        PeriodScore::Off => ResultScore::Off,
        PeriodScore::Incomplete => ResultScore::Incomplete,
        PeriodScore::Complete { total, band } => ResultScore::Complete {
            total,
            band: band.clone(),
        },
    };
    Ok(ResultPreview {
        snapshot: ResultSnapshot {
            period,
            employee,
            score,
            roles,
            legend: config.final_legend.unwrap_or_default(),
            feedback,
        },
        required_remaining,
        submitted,
        released_at: None,
    })
}

pub struct PostgresReviewReleases {
    pool: PgPool,
}

impl PostgresReviewReleases {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl ReviewReleasesRepository for PostgresReviewReleases {
    async fn period_results(
        &self,
        actor: &CompanyContext,
        period: Uuid,
        offset: u32,
    ) -> Result<Vec<ResultEntry>, Error> {
        authorize(actor)?;
        let rows = sqlx::query_as::<_, (Uuid,String,Option<DateTime<Utc>>)>(
            "SELECT e.id,e.name,r.released_at FROM review_period_participants p
             JOIN employees e ON e.company_id=p.company_id AND e.id=p.employee_id
             LEFT JOIN review_releases r ON r.company_id=p.company_id AND r.period_id=p.period_id AND r.employee_id=p.employee_id
             WHERE p.company_id=$1 AND p.period_id=$2 ORDER BY lower(e.name),e.id LIMIT 50 OFFSET $3")
            .bind(actor.company_id).bind(period).bind(i64::from(offset)).fetch_all(&self.pool).await?;
        Ok(rows
            .into_iter()
            .map(|(id, name, released_at)| ResultEntry {
                id,
                name,
                released_at,
            })
            .collect())
    }

    async fn result_preview(
        &self,
        actor: &CompanyContext,
        period: Uuid,
        employee: Uuid,
    ) -> Result<ResultPreview, Error> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await?;
        admin_for_result(&mut tx, actor, employee).await?;
        let mut result = preview(&mut tx, actor.company_id, period, employee).await?;
        result.snapshot.feedback.clear();
        Ok(result)
    }

    async fn release_result(
        &self,
        actor: &CompanyContext,
        period: Uuid,
        employee: Uuid,
    ) -> Result<(), Error> {
        let mut tx = self.pool.begin().await?;
        admin_for_result(&mut tx, actor, employee).await?;
        let company = actor.company_id;
        // Submission and task corrections use the same lock.
        let state = sqlx::query_scalar::<_, String>(
            "SELECT state FROM review_periods WHERE company_id=$1 AND id=$2 FOR UPDATE",
        )
        .bind(company)
        .bind(period)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Error::NotFound)?;
        if !matches!(state.as_str(), "open" | "closed") {
            return Err(Error::Conflict);
        }
        let result = preview(&mut tx, company, period, employee).await?;
        if result.released_at.is_some() {
            return Ok(());
        }
        if result.required_remaining > 0 {
            return Err(invalid(
                "tasks",
                "Finish or waive all required reviews before releasing the result.",
            ));
        }
        if result.submitted == 0 {
            return Err(invalid(
                "tasks",
                "At least one submitted review is required to release a result.",
            ));
        }
        sqlx::query("INSERT INTO review_releases(company_id,period_id,employee_id,released_by,snapshot,submission_revisions)
             SELECT $1,$2,$3,$4,$5,jsonb_object_agg(id,revision)
             FROM review_assignments WHERE company_id=$1 AND period_id=$2 AND employee_id=$3 AND state='submitted' ")
            .bind(company).bind(period).bind(employee).bind(actor.membership_id).bind(Json(result.snapshot)).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }

    async fn my_results(
        &self,
        actor: &CompanyContext,
        offset: u32,
    ) -> Result<Vec<ResultEntry>, Error> {
        let mut tx = self.pool.begin().await?;
        let (employee, _) = current_employee(&mut tx, actor).await?;
        let rows = sqlx::query_as::<_,(Uuid,String,DateTime<Utc>)>(
            "SELECT period_id,snapshot->>'period',released_at FROM review_releases WHERE company_id=$1 AND employee_id=$2
             ORDER BY released_at DESC,period_id LIMIT 50 OFFSET $3")
            .bind(actor.company_id).bind(employee).bind(i64::from(offset)).fetch_all(&mut *tx).await?;
        Ok(rows
            .into_iter()
            .map(|(id, name, time)| ResultEntry {
                id,
                name,
                released_at: Some(time),
            })
            .collect())
    }

    async fn my_result(
        &self,
        actor: &CompanyContext,
        period: Uuid,
    ) -> Result<ResultPreview, Error> {
        let mut tx = self.pool.begin().await?;
        let (employee, _) = current_employee(&mut tx, actor).await?;
        saved_result(&mut tx, actor.company_id, period, employee)
            .await?
            .ok_or(Error::NotFound)
    }
}
