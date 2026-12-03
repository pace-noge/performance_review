use std::{sync::Arc, time::Duration};

use chrono::Utc;
use riverqueue::{Job, JobArgs, WorkContext, WorkOutcome, Workers};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use uuid::Uuid;

use crate::application::access::AccessError;

use super::{invitation_mail::SmtpInvitationMail, jobs::JobQueue};

#[derive(Clone, Debug, Deserialize, JobArgs, Serialize)]
#[river(kind = "review_task_available")]
struct ReviewTaskAvailable {
    company: Uuid,
    assignment: Uuid,
}

/// Atomically claim notification events, insert their River jobs, and mark the events queued.
pub async fn dispatch_review_notifications(
    pool: &PgPool,
    queue: &JobQueue,
) -> Result<usize, AccessError> {
    let mut tx = pool.begin().await?;
    let events = sqlx::query_as::<_, (Uuid, Uuid)>(
        "SELECT company_id,assignment_id FROM review_task_notifications
         WHERE river_job_id IS NULL ORDER BY created_at,company_id,assignment_id
         LIMIT 25 FOR UPDATE SKIP LOCKED",
    )
    .fetch_all(&mut *tx)
    .await?;
    for &(company, assignment) in &events {
        let id = queue
            .schedule(
                &mut tx,
                ReviewTaskAvailable {
                    company,
                    assignment,
                },
                Utc::now(),
            )
            .await?;
        sqlx::query(
            "UPDATE review_task_notifications SET river_job_id=$3 WHERE company_id=$1 AND assignment_id=$2",
        )
        .bind(company).bind(assignment).bind(id).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(events.len())
}

pub fn register_review_notifications(
    workers: &mut Workers,
    pool: PgPool,
    mail: SmtpInvitationMail,
    ui_origin: String,
) -> Result<(), AccessError> {
    let mail = Arc::new(mail);
    workers.add_fn(move |_: WorkContext, job: Job<ReviewTaskAvailable>| {
        let pool = pool.clone();
        let mail = Arc::clone(&mail);
        let origin = ui_origin.clone();
        async move { deliver(&pool, &mail, &origin, job.args).await }
    })?;
    Ok(())
}

async fn deliver(
    pool: &PgPool,
    mail: &SmtpInvitationMail,
    origin: &str,
    event: ReviewTaskAvailable,
) -> Result<WorkOutcome, AccessError> {
    let mut tx = pool.begin().await?;
    // Serialize SMTP attempts for this event. This lock covers only the outbox row.
    let pending = sqlx::query_scalar::<_, bool>(
        "SELECT delivered_at IS NULL AND skipped_at IS NULL FROM review_task_notifications
         WHERE company_id=$1 AND assignment_id=$2 FOR UPDATE",
    )
    .bind(event.company)
    .bind(event.assignment)
    .fetch_optional(&mut *tx)
    .await?;
    if pending != Some(true) {
        return Ok(WorkOutcome::Complete);
    }

    let (availability, email) = sqlx::query_as::<_, (String, Option<String>)>(
        "SELECT a.availability,recipient.email
         FROM review_task_availability a JOIN companies c ON c.id=a.company_id
         LEFT JOIN LATERAL (
           SELECT nullif(btrim(u.email),'') AS email
           FROM employees e
           JOIN company_memberships m ON m.company_id=e.company_id AND m.employee_id=e.id AND m.active
           JOIN users u ON u.id=m.user_id AND u.active
           JOIN access_grants g ON g.company_id=m.company_id AND g.membership_id=m.id AND g.role='employee'
           WHERE e.company_id=a.company_id AND e.id=a.reviewer_id AND e.active AND c.active
         ) recipient ON true
         WHERE a.company_id=$1 AND a.id=$2",
    ).bind(event.company).bind(event.assignment).fetch_one(&mut *tx).await?;

    if matches!(availability.as_str(), "blocked" | "scheduled") {
        return Ok(WorkOutcome::Snooze(Duration::from_secs(60)));
    }
    if availability == "available"
        && let Some(email) = email
    {
        let link = format!("{origin}/companies/{}/reviews/my-reviews", event.company);
        // SMTP can accept a message before a connection fails. Reuse the message ID on retries.
        mail.send_review_task(&email, &link, event.assignment)
            .await
            .map_err(|_| -> AccessError {
                "SMTP could not deliver the review notification".into()
            })?;
        sqlx::query("UPDATE review_task_notifications SET delivered_at=now() WHERE company_id=$1 AND assignment_id=$2")
            .bind(event.company).bind(event.assignment).execute(&mut *tx).await?;
    } else {
        sqlx::query("UPDATE review_task_notifications SET skipped_at=now() WHERE company_id=$1 AND assignment_id=$2")
            .bind(event.company).bind(event.assignment).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(WorkOutcome::Complete)
}
