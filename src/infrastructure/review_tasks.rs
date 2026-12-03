use chrono::NaiveDate;
use sqlx::{PgPool, Postgres, Transaction, types::Json};
use uuid::Uuid;

use crate::{
    application::{
        access::CompanyContext,
        review_tasks::{
            ReviewTasksRepository, TaskChange, TaskCorrection, TaskDetail, TaskGoal, TaskSummary,
            TaskWrite,
        },
        reviews::{ReviewError as Error, authorize},
    },
    domain::{
        review_cycles::{GoalMode, PeriodConfig, SubmissionOrder},
        review_scoring::{Response, Score, score},
        review_templates::{ReviewerRole, Template},
    },
};

use super::{
    access::actor_scope,
    goals::review_read,
    review_reviewer_setup::{current_employee, preview_config},
};
use crate::application::review_reviewer_setup::{invalid, role_key};

impl<'r> sqlx::FromRow<'r, sqlx::postgres::PgRow> for TaskSummary {
    fn from_row(row: &'r sqlx::postgres::PgRow) -> Result<Self, sqlx::Error> {
        use sqlx::Row;
        Ok(Self {
            id: row.try_get("id")?,
            period: row.try_get("period")?,
            employee: row.try_get("employee")?,
            reviewer: row.try_get("reviewer")?,
            role: row.try_get("role")?,
            required: row.try_get("required")?,
            opens_on: row.try_get("opens_on")?,
            due_on: row.try_get("due_on")?,
            availability: row.try_get("availability")?,
            can_reopen: row.try_get("can_reopen")?,
            revision: row.try_get("revision")?,
        })
    }
}

const SUMMARY: &str = "SELECT a.id,p.name AS period,e.name AS employee,r.name AS reviewer,a.role,a.required,a.opens_on,a.due_on,a.availability,a.revision,
    (p.state='open' AND a.state='submitted' AND NOT EXISTS (
        SELECT 1 FROM review_releases x WHERE x.company_id=a.company_id AND x.period_id=a.period_id AND x.employee_id=a.employee_id
    )) AS can_reopen
    FROM review_task_availability a
    JOIN review_periods p ON p.company_id=a.company_id AND p.id=a.period_id
    JOIN employees e ON e.company_id=a.company_id AND e.id=a.employee_id
    JOIN employees r ON r.company_id=a.company_id AND r.id=a.reviewer_id";

const NOTIFY: &str = "INSERT INTO review_task_notifications(company_id,assignment_id)
    SELECT company_id,id FROM review_task_availability
    WHERE availability='available'
      AND EXISTS (SELECT 1 FROM employees e
                  JOIN company_memberships m ON m.company_id=e.company_id AND m.employee_id=e.id AND m.active
                  JOIN users u ON u.id=m.user_id AND u.active
                  JOIN access_grants g ON g.company_id=m.company_id AND g.membership_id=m.id AND g.role='employee'
                  WHERE e.company_id=review_task_availability.company_id AND e.id=review_task_availability.reviewer_id AND e.active)
      AND NOT EXISTS (SELECT 1 FROM review_task_notifications n WHERE n.company_id=review_task_availability.company_id AND n.assignment_id=review_task_availability.id)";

pub async fn enqueue_due_review_notifications(pool: &PgPool) -> Result<(), Error> {
    let sql = format!("{NOTIFY} LIMIT 500 ON CONFLICT DO NOTHING");
    sqlx::query(sqlx::AssertSqlSafe(sql)).execute(pool).await?;
    Ok(())
}

async fn notify_period(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    period: Uuid,
) -> Result<(), Error> {
    let sql = format!("{NOTIFY} AND company_id=$1 AND period_id=$2 ON CONFLICT DO NOTHING");
    sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(company)
        .bind(period)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

async fn lock_period(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    period: Uuid,
) -> Result<String, Error> {
    sqlx::query_scalar("SELECT state FROM review_periods WHERE company_id=$1 AND id=$2 FOR UPDATE")
        .bind(company)
        .bind(period)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(Error::NotFound)
}

pub(super) fn score_role(role: &str) -> Result<ReviewerRole, Error> {
    match role {
        "self_review" => Ok(ReviewerRole::SelfReview),
        "manager" => Ok(ReviewerRole::Manager),
        "peer" => Ok(ReviewerRole::Peer),
        "evaluator" => Ok(ReviewerRole::Evaluator),
        _ => Err(invalid("role", "Unknown reviewer role.")),
    }
}

async fn snapshot_goals(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    period: Uuid,
    employee: Uuid,
    role: ReviewerRole,
    cycle: Uuid,
) -> Result<(), Error> {
    let goals = review_read::snapshot_source(&mut **tx, company, employee, cycle).await?;
    if goals.is_empty() {
        return Ok(());
    }
    let mut ids = Vec::with_capacity(goals.len());
    let mut titles = Vec::with_capacity(goals.len());
    let mut outcomes = Vec::with_capacity(goals.len());
    let mut progress = Vec::with_capacity(goals.len());
    for goal in goals {
        ids.push(goal.id);
        titles.push(goal.title);
        outcomes.push(goal.outcome);
        progress.push(goal.progress);
    }
    sqlx::query(
        "INSERT INTO review_goal_snapshots(company_id,period_id,employee_id,role,goal_id,title,outcome,progress)
         SELECT $1,$2,$3,$4,g.id,g.title,g.outcome,g.progress::numeric
         FROM unnest($5::uuid[],$6::text[],$7::text[],$8::text[]) AS g(id,title,outcome,progress)",
    )
    .bind(company)
    .bind(period)
    .bind(employee)
    .bind(role_key(role))
    .bind(ids)
    .bind(titles)
    .bind(outcomes)
    .bind(progress)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub struct PostgresReviewTasks {
    pool: PgPool,
}

impl PostgresReviewTasks {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl ReviewTasksRepository for PostgresReviewTasks {
    async fn launch(
        &self,
        actor: &CompanyContext,
        period: Uuid,
        allow_missing_scores: bool,
    ) -> Result<(), Error> {
        authorize(actor)?;
        let company = actor.company_id;
        let mut tx = self.pool.begin().await?;
        match lock_period(&mut tx, company, period).await?.as_str() {
            "open" => return Ok(()),
            "draft" => {}
            _ => return Err(Error::Conflict),
        }
        let today = actor_scope(&mut *tx, actor).await?.today;
        let Json(mut config) = sqlx::query_scalar::<_, Json<PeriodConfig>>(
            "SELECT config FROM review_periods WHERE company_id=$1 AND id=$2",
        )
        .bind(company)
        .bind(period)
        .fetch_one(&mut *tx)
        .await?;
        config.apply_legacy_goal_cycle();
        let preview = preview_config(
            &mut tx,
            company,
            period,
            today,
            config.clone(),
            0,
            config.employees.len(),
        )
        .await?;
        if !preview.blockers.is_empty() || preview.employees.len() != config.employees.len() {
            return Err(invalid(
                "period",
                "Resolve the period setup warnings shown in launch preview.",
            ));
        }
        for employee in preview.employees {
            if !employee.active {
                return Err(invalid(
                    "employees",
                    "Remove inactive employees from the review roster or reactivate their employee records.",
                ));
            }
            sqlx::query("INSERT INTO review_period_participants(company_id,period_id,employee_id) VALUES($1,$2,$3)")
                .bind(company).bind(period).bind(employee.id).execute(&mut *tx).await?;
            for preview_role in employee.roles {
                if preview_role.role == "self_review" && !employee.available {
                    return Err(invalid(
                        "reviewers",
                        "Self-review requires a linked, active user with Employee access. Check the affected participants in launch preview.",
                    ));
                }
                if preview_role.needs_reviewers {
                    return Err(invalid(
                        "reviewers",
                        "Resolve pending nominations and unavailable or missing required reviewers before launch.",
                    ));
                }
                if preview_role.score_input_missing && !allow_missing_scores {
                    return Err(invalid(
                        "goals",
                        "Some participants have no eligible goal score. Acknowledge this in the launch preview to continue.",
                    ));
                }
                let role = score_role(preview_role.role)?;
                let pinned = config
                    .roles
                    .iter()
                    .find(|item| item.role == role)
                    .ok_or(Error::Conflict)?;
                let (opens, due) = config.role_window(role).ok_or(Error::Conflict)?;
                let stage = match config.order {
                    SubmissionOrder::Parallel => 0,
                    SubmissionOrder::InOrder => config
                        .stages
                        .iter()
                        .position(|stage| stage.roles.contains(&role))
                        .ok_or(Error::Conflict)?
                        as i32,
                };
                if let Some(cycle) = config
                    .role_settings
                    .iter()
                    .flatten()
                    .find(|item| item.role == role && item.goal_mode != GoalMode::Off)
                    .and_then(|item| item.goal_cycle_id)
                {
                    snapshot_goals(&mut tx, company, period, employee.id, role, cycle).await?;
                }
                for reviewer in preview_role.reviewers.into_iter().filter(|row| {
                    row.available
                        && matches!(row.status.as_str(), "automatic" | "direct" | "approved")
                }) {
                    sqlx::query("INSERT INTO review_assignments(id,company_id,period_id,employee_id,reviewer_id,role,stage,template_id,template_version,required,opens_on,due_on)
                                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)")
                        .bind(Uuid::new_v4()).bind(company).bind(period).bind(employee.id).bind(reviewer.reviewer_id)
                        .bind(role_key(role)).bind(stage).bind(pinned.template_id).bind(pinned.version).bind(reviewer.required)
                        .bind(opens).bind(due).execute(&mut *tx).await?;
                }
            }
        }
        sqlx::query("UPDATE review_periods SET state='open',launched_at=now(),launched_by=$3,revision=revision+1 WHERE company_id=$1 AND id=$2")
            .bind(company).bind(period).bind(actor.membership_id).execute(&mut *tx).await?;
        notify_period(&mut tx, company, period).await?;
        tx.commit().await?;
        Ok(())
    }

    async fn my_reviews(
        &self,
        actor: &CompanyContext,
        offset: u32,
    ) -> Result<Vec<TaskSummary>, Error> {
        let mut tx = self.pool.begin().await?;
        let (employee, _) = current_employee(&mut tx, actor).await?;
        let sql = format!(
            "{SUMMARY} WHERE a.company_id=$1 AND a.reviewer_id=$2 AND a.state<>'replaced' ORDER BY a.due_on DESC,a.id LIMIT 50 OFFSET $3"
        );
        Ok(sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(actor.company_id)
            .bind(employee)
            .bind(i64::from(offset))
            .fetch_all(&mut *tx)
            .await?)
    }

    async fn period_tasks(
        &self,
        actor: &CompanyContext,
        period: Uuid,
        offset: u32,
    ) -> Result<Vec<TaskSummary>, Error> {
        authorize(actor)?;
        let sql = format!(
            "{SUMMARY} WHERE a.company_id=$1 AND a.period_id=$2 ORDER BY e.name,e.id,a.stage,a.role,a.id LIMIT 50 OFFSET $3"
        );
        Ok(sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(actor.company_id)
            .bind(period)
            .bind(i64::from(offset))
            .fetch_all(&self.pool)
            .await?)
    }

    async fn task(&self, actor: &CompanyContext, id: Uuid) -> Result<TaskDetail, Error> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await?;
        let (employee, _) = current_employee(&mut tx, actor).await?;
        let sql = format!(
            "{SUMMARY} WHERE a.company_id=$1 AND a.id=$2 AND a.reviewer_id=$3 AND a.state<>'replaced'"
        );
        let summary = sqlx::query_as::<_, TaskSummary>(sqlx::AssertSqlSafe(sql))
            .bind(actor.company_id)
            .bind(id)
            .bind(employee)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(Error::NotFound)?;
        if matches!(
            summary.availability.as_str(),
            "scheduled" | "blocked" | "stage_expired"
        ) {
            return Err(Error::Forbidden);
        }
        let (Json(mut template), Json(answers), submitted_score) = sqlx::query_as::<_, (Json<Template>, Json<Vec<Response>>, Option<Json<Score>>)>(
            "SELECT v.definition,COALESCE(s.answers,a.draft),s.score FROM review_assignments a
             JOIN review_template_versions v ON v.company_id=a.company_id AND v.template_id=a.template_id AND v.version=a.template_version
             LEFT JOIN review_submissions s ON s.company_id=a.company_id AND s.assignment_id=a.id AND s.revision=a.revision
             WHERE a.company_id=$1 AND a.id=$2")
            .bind(actor.company_id).bind(id).fetch_one(&mut *tx).await?;
        let role = score_role(&summary.role)?;
        let legacy = template.is_legacy();
        for category in &mut template.categories {
            category
                .indicators
                .retain(|indicator| !legacy || indicator.roles.contains(&role));
        }
        template
            .categories
            .retain(|category| !category.indicators.is_empty());
        let goals = sqlx::query_as::<_, (String, Option<String>, Option<String>)>(
            "SELECT g.title,g.outcome,g.progress::text FROM review_goal_snapshots g
             JOIN review_assignments a ON a.company_id=g.company_id AND a.period_id=g.period_id AND a.employee_id=g.employee_id AND a.role=g.role
             WHERE a.company_id=$1 AND a.id=$2 ORDER BY g.title,g.goal_id")
            .bind(actor.company_id).bind(id).fetch_all(&mut *tx).await?
            .into_iter().map(|(title,outcome,progress)| TaskGoal { title,outcome,progress }).collect();
        Ok(TaskDetail {
            summary,
            template,
            goals,
            answers,
            submitted_score: submitted_score.map(|Json(score)| score),
        })
    }

    async fn write_task(
        &self,
        actor: &CompanyContext,
        id: Uuid,
        input: TaskWrite,
    ) -> Result<(), Error> {
        let company = actor.company_id;
        let mut tx = self.pool.begin().await?;
        let (employee, _) = current_employee(&mut tx, actor).await?;
        let period = sqlx::query_scalar::<_,Uuid>("SELECT period_id FROM review_assignments WHERE company_id=$1 AND id=$2 AND reviewer_id=$3 AND state<>'replaced'")
            .bind(company).bind(id).bind(employee).fetch_optional(&mut *tx).await?.ok_or(Error::NotFound)?;
        lock_period(&mut tx, company, period).await?;
        let (availability, role, revision, Json(template)) = sqlx::query_as::<_,(String,String,i64,Json<Template>)>(
            "SELECT a.availability,a.role,a.revision,v.definition FROM review_task_availability a
             JOIN review_template_versions v ON v.company_id=a.company_id AND v.template_id=a.template_id AND v.version=a.template_version
             WHERE a.company_id=$1 AND a.id=$2")
            .bind(company).bind(id).fetch_one(&mut *tx).await?;
        if revision != input.revision || availability != "available" {
            return Err(Error::Conflict);
        }
        if input.submit {
            let result =
                score(&template, score_role(&role)?, &input.answers).map_err(Error::Invalid)?;
            sqlx::query("INSERT INTO review_submissions(company_id,assignment_id,revision,answers,score) VALUES($1,$2,$3,$4,$5)")
                .bind(company).bind(id).bind(revision+1).bind(Json(&input.answers)).bind(Json(&result)).execute(&mut *tx).await?;
        }
        let (next, answers) = if input.submit {
            ("submitted", Vec::new())
        } else {
            ("draft", input.answers)
        };
        sqlx::query("UPDATE review_assignments SET state=$3,draft=$4,finished_at=CASE WHEN $3='submitted' THEN now() END,revision=revision+1 WHERE company_id=$1 AND id=$2")
            .bind(company).bind(id).bind(next).bind(Json(answers)).execute(&mut *tx).await?;
        if input.submit {
            notify_period(&mut tx, company, period).await?;
        }
        tx.commit().await?;
        Ok(())
    }

    async fn correct_task(
        &self,
        actor: &CompanyContext,
        id: Uuid,
        input: TaskCorrection,
    ) -> Result<(), Error> {
        authorize(actor)?;
        let reason = input.reason.trim();
        if reason.is_empty() || reason.chars().count() > 2000 {
            return Err(invalid(
                "reason",
                "Enter a reason of up to 2000 characters.",
            ));
        }
        let company = actor.company_id;
        let mut tx = self.pool.begin().await?;
        let today = actor_scope(&mut *tx, actor).await?.today;
        let period = sqlx::query_scalar::<_, Uuid>(
            "SELECT period_id FROM review_assignments WHERE company_id=$1 AND id=$2",
        )
        .bind(company)
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Error::NotFound)?;
        if lock_period(&mut tx, company, period).await? != "open" {
            return Err(Error::Conflict);
        }
        let (employee, reviewer, role, revision, state, due) = sqlx::query_as::<_,(Uuid,Uuid,String,i64,String,NaiveDate)>(
            "SELECT employee_id,reviewer_id,role,revision,state,due_on FROM review_assignments WHERE company_id=$1 AND id=$2")
            .bind(company).bind(id).fetch_one(&mut *tx).await?;
        let allowed = match &input.change {
            TaskChange::Reopen(_) => state == "submitted",
            _ => matches!(state.as_str(), "assigned" | "draft"),
        };
        if revision != input.revision || !allowed {
            return Err(Error::Conflict);
        }
        let (action, details) = match input.change {
            TaskChange::Reopen(new_due) => {
                let released = sqlx::query_scalar::<_, bool>(
                    "SELECT EXISTS (SELECT 1 FROM review_releases WHERE company_id=$1 AND period_id=$2 AND employee_id=$3)",
                )
                .bind(company).bind(period).bind(employee).fetch_one(&mut *tx).await?;
                if released {
                    return Err(invalid(
                        "task",
                        "A submission cannot be reopened after the employee's result is released.",
                    ));
                }
                let due_on = new_due.unwrap_or(due);
                if due_on < due || due_on < today {
                    return Err(invalid(
                        "due_on",
                        "Choose a deadline on or after both the current deadline and today.",
                    ));
                }
                let changed = sqlx::query(
                    "UPDATE review_assignments a
                     SET state='draft',draft=s.answers,finished_at=NULL,due_on=$3,revision=a.revision+1
                     FROM review_submissions s
                     WHERE a.company_id=$1 AND a.id=$2
                       AND s.company_id=a.company_id AND s.assignment_id=a.id AND s.revision=a.revision",
                ).bind(company).bind(id).bind(due_on).execute(&mut *tx).await?;
                if changed.rows_affected() != 1 {
                    return Err(Error::Conflict);
                }
                (
                    "reopen",
                    serde_json::json!({"submission_revision":revision,"due_on":due_on}),
                )
            }
            TaskChange::Waive => {
                sqlx::query("UPDATE review_assignments SET state='waived',finished_at=now(),revision=revision+1 WHERE company_id=$1 AND id=$2")
                    .bind(company).bind(id).execute(&mut *tx).await?;
                ("waive", serde_json::json!({}))
            }
            TaskChange::Extend(new_due) => {
                if new_due <= due || new_due < today {
                    return Err(invalid(
                        "due_on",
                        "Choose a date after the current due date and on or after today.",
                    ));
                }
                sqlx::query("UPDATE review_assignments SET due_on=$3,revision=revision+1 WHERE company_id=$1 AND id=$2")
                    .bind(company).bind(id).bind(new_due).execute(&mut *tx).await?;
                ("extend", serde_json::json!({"due_on":new_due}))
            }
            TaskChange::Reassign(replacement) => {
                let eligible = role != "self_review" && replacement != reviewer && replacement != employee
                    && sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM employees e JOIN company_memberships m ON m.company_id=e.company_id AND m.employee_id=e.id
                       JOIN users u ON u.id=m.user_id
                       JOIN access_grants g ON g.company_id=m.company_id AND g.membership_id=m.id AND g.role='employee'
                       WHERE e.company_id=$1 AND e.id=$2 AND e.active AND m.active AND u.active
                       AND NOT EXISTS (SELECT 1 FROM review_assignments WHERE company_id=$1 AND period_id=$3 AND employee_id=$4 AND role=$5 AND reviewer_id=$2 AND state<>'replaced'))")
                    .bind(company).bind(replacement).bind(period).bind(employee).bind(&role).fetch_one(&mut *tx).await?;
                if !eligible {
                    return Err(invalid(
                        "reviewer",
                        "Choose an eligible reviewer who has no task for this role.",
                    ));
                }
                let new_task = Uuid::new_v4();
                sqlx::query("UPDATE review_assignments SET state='replaced',revision=revision+1 WHERE company_id=$1 AND id=$2")
                    .bind(company).bind(id).execute(&mut *tx).await?;
                sqlx::query("INSERT INTO review_assignments(id,company_id,period_id,employee_id,reviewer_id,role,stage,template_id,template_version,required,opens_on,due_on)
                    SELECT $3,company_id,period_id,employee_id,$4,role,stage,template_id,template_version,required,opens_on,due_on
                    FROM review_assignments WHERE company_id=$1 AND id=$2")
                    .bind(company).bind(id).bind(new_task).bind(replacement).execute(&mut *tx).await?;
                (
                    "reassign",
                    serde_json::json!({"reviewer":replacement,"assignment":new_task}),
                )
            }
        };
        sqlx::query("INSERT INTO review_task_activity(company_id,assignment_id,actor_membership_id,action,reason,details) VALUES($1,$2,$3,$4,$5,$6)")
            .bind(company).bind(id).bind(actor.membership_id).bind(action).bind(reason).bind(details).execute(&mut *tx).await?;
        notify_period(&mut tx, company, period).await?;
        tx.commit().await?;
        Ok(())
    }
}
