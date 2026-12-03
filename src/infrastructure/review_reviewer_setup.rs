use super::{access::actor_scope, goals::review_read};
use crate::{
    application::{
        access::CompanyContext,
        review_reviewer_setup::{
            LaunchPreview, NominationTask, PendingNomination, PreviewEmployee, PreviewRole,
            ReviewChoice, ReviewReviewerSetupRepository, ReviewerPick, invalid, role_key,
        },
        reviews::{ReviewError as Error, authorize},
    },
    domain::{
        review_cycles::{GoalMode, PeriodConfig},
        review_templates::ReviewerRole,
    },
};
use chrono::NaiveDate;
use sqlx::{PgPool, Postgres, Transaction, types::Json};
use uuid::Uuid;

pub struct PostgresReviewReviewerSetup {
    pool: PgPool,
}

impl PostgresReviewReviewerSetup {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

const ACCOUNT: &str = "EXISTS(SELECT 1 FROM company_memberships m JOIN users u ON u.id=m.user_id
                        JOIN access_grants employee_grant ON employee_grant.company_id=m.company_id AND employee_grant.membership_id=m.id AND employee_grant.role='employee'
                        WHERE m.company_id=e.company_id AND m.employee_id=e.id AND m.active AND u.active)";

#[derive(sqlx::FromRow)]
struct Person {
    id: Uuid,
    name: String,
    active: bool,
    available: bool,
    manager_id: Option<Uuid>,
}

async fn people(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    ids: &[Uuid],
    today: NaiveDate,
) -> Result<Vec<Person>, Error> {
    let sql=format!("SELECT e.id,e.name,e.active,e.active AND {ACCOUNT} AS available,w.manager_id
        FROM employees e LEFT JOIN work_assignments w ON w.company_id=e.company_id AND w.employee_id=e.id
         AND w.starts_on<=$3 AND (w.ends_on IS NULL OR w.ends_on>$3)
        WHERE e.company_id=$1 AND e.id=ANY($2) ORDER BY lower(e.name),e.id");
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(company)
        .bind(ids)
        .bind(today)
        .fetch_all(&mut **tx)
        .await?)
}

async fn choices(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    period: Uuid,
    employees: &[Uuid],
) -> Result<Vec<(Uuid, String, ReviewChoice)>, Error> {
    let sql=format!("SELECT r.employee_id,r.role,e.id,e.name,r.required,r.status,e.active AND {ACCOUNT}
        FROM review_reviewer_choices r JOIN employees e ON e.company_id=r.company_id AND e.id=r.reviewer_id
        WHERE r.company_id=$1 AND r.period_id=$2 AND r.employee_id=ANY($3) ORDER BY lower(e.name),e.id");
    let rows = sqlx::query_as::<_, (Uuid, String, Uuid, String, bool, String, bool)>(
        sqlx::AssertSqlSafe(sql),
    )
    .bind(company)
    .bind(period)
    .bind(employees)
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows
        .into_iter()
        .map(
            |(employee, role, reviewer_id, name, required, status, available)| {
                (
                    employee,
                    role,
                    ReviewChoice {
                        reviewer_id,
                        name,
                        required,
                        status,
                        available,
                    },
                )
            },
        )
        .collect())
}

async fn draft(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    period: Uuid,
    lock: bool,
) -> Result<PeriodConfig, Error> {
    let statement = if lock {
        "SELECT state,config FROM review_periods WHERE company_id=$1 AND id=$2 FOR UPDATE"
    } else {
        "SELECT state,config FROM review_periods WHERE company_id=$1 AND id=$2"
    };
    let (state, Json(config)) = sqlx::query_as::<_, (String, Json<PeriodConfig>)>(statement)
        .bind(company)
        .bind(period)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(Error::NotFound)?;
    if state != "draft" {
        return Err(Error::Conflict);
    }
    Ok(config)
}

pub(super) async fn current_employee(
    tx: &mut Transaction<'_, Postgres>,
    actor: &CompanyContext,
) -> Result<(Uuid, NaiveDate), Error> {
    if !actor.policy.has_employee_access() {
        return Err(Error::Forbidden);
    }
    let scope = actor_scope(&mut **tx, actor).await?;
    Ok((scope.employee_id.ok_or(Error::Forbidden)?, scope.today))
}

async fn insert_choice(
    tx: &mut Transaction<'_, Postgres>,
    actor: &CompanyContext,
    period: Uuid,
    employee: Uuid,
    reviewer: Uuid,
    role: &str,
    required: bool,
    status: &str,
) -> Result<(), Error> {
    sqlx::query("INSERT INTO review_reviewer_choices(company_id,period_id,employee_id,reviewer_id,role,required,status,actor_membership_id)
                VALUES($1,$2,$3,$4,$5,$6,$7,$8)")
        .bind(actor.company_id).bind(period).bind(employee).bind(reviewer).bind(role).bind(required).bind(status).bind(actor.membership_id)
        .execute(&mut **tx).await?;
    Ok(())
}

async fn record_event(
    tx: &mut Transaction<'_, Postgres>,
    actor: &CompanyContext,
    period: Uuid,
    employee: Uuid,
    role: &str,
    action: &str,
    details: serde_json::Value,
) -> Result<(), Error> {
    sqlx::query("INSERT INTO review_reviewer_events(company_id,period_id,employee_id,role,actor_membership_id,action,details)
                VALUES($1,$2,$3,$4,$5,$6,$7)")
        .bind(actor.company_id).bind(period).bind(employee).bind(role)
        .bind(actor.membership_id).bind(action).bind(details)
        .execute(&mut **tx).await?;
    Ok(())
}

pub(super) async fn preview_config(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    period: Uuid,
    today: NaiveDate,
    mut config: PeriodConfig,
    offset: u32,
    limit: usize,
) -> Result<LaunchPreview, Error> {
    config.apply_legacy_goal_cycle();
    let mut blockers = Vec::new();
    if config.employees.is_empty() {
        blockers.push("Add employees to the period.")
    }
    if config.roles.is_empty() {
        blockers.push("Enable at least one reviewer role.")
    }
    let page = &config.employees[(offset as usize).min(config.employees.len())..];
    let has_more = page.len() > limit;
    let ids = &page[..page.len().min(limit)];
    let people_in_period = people(tx, company, ids, today).await?;
    let selected = choices(tx, company, period, ids).await?;
    let managers = people(
        tx,
        company,
        &people_in_period
            .iter()
            .filter_map(|person| person.manager_id)
            .collect::<Vec<_>>(),
        today,
    )
    .await?;
    let mut templates = std::collections::HashMap::new();
    for role in &config.roles {
        let title=sqlx::query_scalar::<_,String>("SELECT v.definition->>'name' FROM review_template_versions v JOIN review_templates t
                ON t.company_id=v.company_id AND t.id=v.template_id WHERE v.company_id=$1 AND v.template_id=$2 AND v.version=$3
                AND v.published_at IS NOT NULL AND NOT t.archived")
                .bind(company).bind(role.template_id).bind(role.version).fetch_optional(&mut **tx).await?;
        if title.is_none() && !blockers.contains(&"Replace unavailable template versions.") {
            blockers.push("Replace unavailable template versions.");
        }
        templates.insert(role.role, title);
    }
    let goal_cycles = config
        .role_settings
        .iter()
        .flatten()
        .filter_map(|role| role.goal_cycle_id)
        .collect::<Vec<_>>();
    let goals = review_read::eligibility(&mut **tx, company, ids, &goal_cycles).await?;
    let employees = people_in_period
        .into_iter()
        .map(|person| {
            let roles = config
                .roles
                .iter()
                .map(|role| {
                    let key = role_key(role.role);
                    let mut reviewers = selected
                        .iter()
                        .filter(|(id, kind, _)| *id == person.id && kind == key)
                        .map(|(_, _, row)| ReviewChoice {
                            reviewer_id: row.reviewer_id,
                            name: row.name.clone(),
                            required: row.required,
                            status: row.status.clone(),
                            available: row.available,
                        })
                        .collect::<Vec<_>>();
                    let default = match role.role {
                        ReviewerRole::SelfReview => Some(&person),
                        ReviewerRole::Manager if reviewers.is_empty() => managers
                            .iter()
                            .find(|manager| Some(manager.id) == person.manager_id),
                        _ => None,
                    };
                    if let Some(default) = default {
                        reviewers.push(ReviewChoice {
                            reviewer_id: default.id,
                            name: default.name.clone(),
                            required: true,
                            status: "automatic".into(),
                            available: default.available,
                        });
                    }
                    let accepted = reviewers
                        .iter()
                        .filter(|row| {
                            row.available
                                && matches!(
                                    row.status.as_str(),
                                    "direct" | "approved" | "automatic"
                                )
                        })
                        .count();
                    let min = if role.role == ReviewerRole::Peer {
                        config
                            .peer_nomination
                            .as_ref()
                            .map_or(1, |window| usize::from(window.min_peers))
                    } else {
                        1
                    };
                    let needs_reviewers = accepted < min
                        || reviewers.iter().any(|row| {
                            row.status == "pending"
                                || (row.status != "declined" && row.required && !row.available)
                        });
                    let settings = config
                        .role_settings
                        .iter()
                        .flatten()
                        .find(|row| row.role == role.role);
                    let goal_counts = settings
                        .filter(|row| row.goal_mode != GoalMode::Off)
                        .and_then(|row| row.goal_cycle_id)
                        .map(|cycle| {
                            goals
                                .iter()
                                .find(|goal| goal.owner_id == person.id && goal.cycle_id == cycle)
                                .map_or((0, 0, 0), |goal| (goal.eligible, goal.open, goal.excluded))
                        });
                    let (opens_on, due_on) = config
                        .role_window(role.role)
                        .map_or((None, None), |(opens, due)| (Some(opens), Some(due)));
                    PreviewRole {
                        role: key,
                        template: templates.get(&role.role).cloned().flatten(),
                        version: role.version,
                        opens_on,
                        due_on,
                        reviewers,
                        needs_reviewers,
                        goals_eligible: goal_counts.map(|(eligible, _, _)| eligible),
                        goals_needing_closeout: goal_counts.map(|(_, open, _)| open),
                        goals_excluded: goal_counts.map(|(_, _, excluded)| excluded),
                        score_input_missing: settings
                            .is_some_and(|row| row.goal_mode == GoalMode::Score)
                            && goal_counts.is_none_or(|(eligible, _, _)| eligible == 0),
                    }
                })
                .collect();
            PreviewEmployee {
                id: person.id,
                name: person.name,
                active: person.active,
                available: person.available,
                roles,
            }
        })
        .collect();
    Ok(LaunchPreview {
        employees,
        blockers,
        has_more,
    })
}

impl ReviewReviewerSetupRepository for PostgresReviewReviewerSetup {
    async fn launch_preview(
        &self,
        actor: &CompanyContext,
        period: Uuid,
        offset: u32,
    ) -> Result<LaunchPreview, Error> {
        authorize(actor)?;
        let company = actor.company_id;
        let mut tx = self.pool.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await?;
        let today = actor_scope(&mut *tx, actor).await?.today;
        let Json(config) = sqlx::query_scalar::<_, Json<PeriodConfig>>(
            "SELECT config FROM review_periods WHERE company_id=$1 AND id=$2",
        )
        .bind(company)
        .bind(period)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Error::NotFound)?;
        let preview = preview_config(&mut tx, company, period, today, config, offset, 50).await?;
        tx.commit().await?;
        Ok(preview)
    }

    async fn replace_choices(
        &self,
        actor: &CompanyContext,
        period: Uuid,
        employee: Uuid,
        role: ReviewerRole,
        picks: Vec<ReviewerPick>,
    ) -> Result<(), Error> {
        authorize(actor)?;
        let company = actor.company_id;
        let mut tx = self.pool.begin().await?;
        let config = draft(&mut tx, company, period, true).await?;
        if !config.employees.contains(&employee)
            || !config.roles.iter().any(|item| item.role == role)
        {
            return Err(Error::NotFound);
        }
        if role == ReviewerRole::Peer
            && config
                .peer_nomination
                .as_ref()
                .is_some_and(|window| picks.len() > usize::from(window.max_peers))
        {
            return Err(invalid(
                "reviewers",
                "Choose no more than the configured maximum number of peers.",
            ));
        }
        let ids = picks.iter().map(|pick| pick.id).collect::<Vec<_>>();
        let valid = sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM employees WHERE company_id=$1 AND active AND id=ANY($2)",
        )
        .bind(company)
        .bind(&ids)
        .fetch_one(&mut *tx)
        .await?;
        if valid != ids.len() as i64 {
            return Err(invalid(
                "reviewers",
                "Select active reviewers from this company.",
            ));
        }
        sqlx::query("DELETE FROM review_reviewer_choices WHERE company_id=$1 AND period_id=$2 AND employee_id=$3 AND role=$4")
            .bind(company).bind(period).bind(employee).bind(role_key(role)).execute(&mut *tx).await?;
        record_event(
            &mut tx,
            actor,
            period,
            employee,
            role_key(role),
            "assigned",
            serde_json::json!({ "reviewers": picks }),
        )
        .await?;
        for pick in picks {
            insert_choice(
                &mut tx,
                actor,
                period,
                employee,
                pick.id,
                role_key(role),
                pick.required || role == ReviewerRole::Manager,
                "direct",
            )
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    async fn nomination_tasks(&self, actor: &CompanyContext) -> Result<Vec<NominationTask>, Error> {
        let mut tx = self.pool.begin().await?;
        let (employee, today) = current_employee(&mut tx, actor).await?;
        let rows = sqlx::query_as::<_, (Uuid, String, Json<PeriodConfig>)>(
            "SELECT id,name,config FROM review_periods
            WHERE company_id=$1 AND state='draft' AND config->'employees' ? $2
              AND (config#>>'{peer_nomination,opens_on}')::date <= $3
            ORDER BY evaluation_end DESC,id LIMIT 50",
        )
        .bind(actor.company_id)
        .bind(employee.to_string())
        .bind(today)
        .fetch_all(&mut *tx)
        .await?;
        let mut tasks = Vec::new();
        for (period_id, period, Json(config)) in rows {
            let Some(window) = config.peer_nomination else {
                continue;
            };
            let picks = choices(&mut tx, actor.company_id, period_id, &[employee])
                .await?
                .into_iter()
                .filter(|(_, role, _)| role == "peer")
                .map(|(_, _, choice)| choice)
                .collect::<Vec<_>>();
            let can_edit =
                today <= window.closes_on && picks.iter().all(|row| row.status == "pending");
            tasks.push(NominationTask {
                period_id,
                period,
                opens_on: window.opens_on,
                closes_on: window.closes_on,
                min_peers: window.min_peers,
                max_peers: window.max_peers,
                can_edit,
                choices: picks,
            });
        }
        Ok(tasks)
    }

    async fn pending_nominations(
        &self,
        actor: &CompanyContext,
        offset: u32,
    ) -> Result<Vec<PendingNomination>, Error> {
        let mut tx = self.pool.begin().await?;
        let (manager, today) = current_employee(&mut tx, actor).await?;
        let rows = sqlx::query_as::<_, (Uuid, String, Uuid, String, Uuid, String, NaiveDate)>(
            "SELECT p.id,p.name,e.id,e.name,peer.id,peer.name,(p.config#>>'{peer_nomination,approve_by}')::date
            FROM review_reviewer_choices r
            JOIN review_periods p ON p.company_id=r.company_id AND p.id=r.period_id
            JOIN employees e ON e.company_id=r.company_id AND e.id=r.employee_id
            JOIN employees peer ON peer.company_id=r.company_id AND peer.id=r.reviewer_id
            JOIN work_assignments w ON w.company_id=r.company_id AND w.employee_id=r.employee_id
            WHERE r.company_id=$1 AND w.manager_id=$2 AND r.employee_id<>$2
              AND w.starts_on<=$3 AND (w.ends_on IS NULL OR w.ends_on>$3)
              AND r.role='peer' AND r.status='pending' AND p.state='draft'
              AND p.config->'employees' ? e.id::text
              AND $3 BETWEEN (p.config#>>'{peer_nomination,opens_on}')::date AND (p.config#>>'{peer_nomination,approve_by}')::date
            ORDER BY p.evaluation_end DESC,p.id,e.name,e.id,peer.name,peer.id LIMIT 50 OFFSET $4",
        ).bind(actor.company_id).bind(manager).bind(today).bind(i64::from(offset)).fetch_all(&mut *tx).await?;
        Ok(rows
            .into_iter()
            .map(
                |(period_id, period, employee_id, employee, peer_id, peer, approve_by)| {
                    PendingNomination {
                        period_id,
                        period,
                        employee_id,
                        employee,
                        peer_id,
                        peer,
                        approve_by,
                    }
                },
            )
            .collect())
    }

    async fn nomination_candidates(
        &self,
        actor: &CompanyContext,
        period: Uuid,
        search: String,
    ) -> Result<Vec<(Uuid, String)>, Error> {
        let mut tx = self.pool.begin().await?;
        let (employee, today) = current_employee(&mut tx, actor).await?;
        let config = draft(&mut tx, actor.company_id, period, false).await?;
        let window = config.peer_nomination.ok_or(Error::NotFound)?;
        if !config.employees.contains(&employee)
            || today < window.opens_on
            || today > window.closes_on
        {
            return Err(Error::Forbidden);
        }
        let rows=sqlx::query_as("SELECT id,name FROM employees WHERE company_id=$1 AND id<>$2 AND active AND strpos(lower(name),lower($3))>0 ORDER BY lower(name),id LIMIT 30")
            .bind(actor.company_id).bind(employee).bind(search.trim()).fetch_all(&mut *tx).await?;
        Ok(rows)
    }

    async fn submit_nominations(
        &self,
        actor: &CompanyContext,
        period: Uuid,
        peers: Vec<Uuid>,
    ) -> Result<(), Error> {
        let company = actor.company_id;
        let mut tx = self.pool.begin().await?;
        let (employee, today) = current_employee(&mut tx, actor).await?;
        let config = draft(&mut tx, company, period, true).await?;
        let window = config.peer_nomination.ok_or(Error::NotFound)?;
        if !config.employees.contains(&employee)
            || today < window.opens_on
            || today > window.closes_on
        {
            return Err(Error::Forbidden);
        }
        let valid=sqlx::query_scalar::<_,i64>("SELECT count(*) FROM employees WHERE company_id=$1 AND id<>$2 AND active AND id=ANY($3)")
            .bind(company).bind(employee).bind(&peers).fetch_one(&mut *tx).await?;
        if !(usize::from(window.min_peers)..=usize::from(window.max_peers)).contains(&peers.len())
            || valid != peers.len() as i64
        {
            return Err(invalid(
                "peers",
                "Select distinct active colleagues within the required nomination limits.",
            ));
        }
        let previous = choices(&mut tx, company, period, &[employee]).await?;
        if previous
            .iter()
            .any(|(_, role, row)| role == "peer" && row.status != "pending")
        {
            return Err(Error::Conflict);
        }
        sqlx::query("DELETE FROM review_reviewer_choices WHERE company_id=$1 AND period_id=$2 AND employee_id=$3 AND role='peer' AND status='pending'")
            .bind(company).bind(period).bind(employee).execute(&mut *tx).await?;
        record_event(
            &mut tx,
            actor,
            period,
            employee,
            "peer",
            "nominated",
            serde_json::json!({ "peers": peers }),
        )
        .await?;
        for peer in peers {
            insert_choice(
                &mut tx, actor, period, employee, peer, "peer", true, "pending",
            )
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    async fn decide_nomination(
        &self,
        actor: &CompanyContext,
        period: Uuid,
        employee: Uuid,
        peer: Uuid,
        approve: bool,
    ) -> Result<(), Error> {
        let company = actor.company_id;
        let mut tx = self.pool.begin().await?;
        let scope = actor_scope(&mut *tx, actor).await?;
        let config = draft(&mut tx, company, period, true).await?;
        let window = config.peer_nomination.ok_or(Error::NotFound)?;
        if !config.employees.contains(&employee) {
            return Err(Error::NotFound);
        }
        if !actor.policy.can_manage_company() {
            let manager = people(&mut tx, company, &[employee], scope.today)
                .await?
                .first()
                .and_then(|row| row.manager_id);
            if !actor.policy.has_employee_access()
                || manager.is_none()
                || manager != scope.employee_id
                || scope.today < window.opens_on
                || scope.today > window.approve_by
            {
                return Err(Error::Forbidden);
            }
        }
        let changed=sqlx::query("UPDATE review_reviewer_choices SET status=$5,actor_membership_id=$6,updated_at=now()
               WHERE company_id=$1 AND period_id=$2 AND employee_id=$3 AND reviewer_id=$4 AND role='peer' AND status='pending'")
            .bind(company).bind(period).bind(employee).bind(peer).bind(if approve {"approved"}else{"declined"}).bind(actor.membership_id)
            .execute(&mut *tx).await?;
        if changed.rows_affected() != 1 {
            return Err(Error::Conflict);
        }
        record_event(
            &mut tx,
            actor,
            period,
            employee,
            "peer",
            if approve { "approved" } else { "declined" },
            serde_json::json!({ "peer": peer }),
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }
}
