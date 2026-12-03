use std::{env, time::Duration};

use employee_performance::{
    application::access::AccessError,
    infrastructure::{
        config::{database_url, load_local_env, smtp_mail},
        goal_cycles::PostgresGoalCycles,
        jobs::JobQueue,
        review_notifications::{dispatch_review_notifications, register_review_notifications},
        review_period_series::PostgresReviewPeriodSeries,
        review_tasks::enqueue_due_review_notifications,
    },
};
use riverqueue::{QueueConfig, Workers};
use sqlx::{PgPool, postgres::PgPoolOptions};

#[tokio::main]
async fn main() -> Result<(), AccessError> {
    load_local_env()?;
    let pool = PgPoolOptions::new()
        .max_connections(8)
        .connect(&database_url()?)
        .await?;
    let mut shutdown = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    if env::var_os("ONBOARDING_SMTP_HOST").is_none() {
        eprintln!(
            "Review worker running scheduled jobs. Email delivery is disabled without ONBOARDING_SMTP_HOST."
        );
        tokio::select! {
            _ = run_cycle_scheduler(&pool) => {},
            _ = shutdown.recv() => {},
            result = tokio::signal::ctrl_c() => result?,
        }
        return Ok(());
    }

    let raw_origin = env::var("APP_UI_ORIGIN").unwrap_or_else(|_| "http://127.0.0.1:5173".into());
    let url = url::Url::parse(&raw_origin)?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err("APP_UI_ORIGIN must be an HTTP or HTTPS origin".into());
    }
    let origin = url.origin().ascii_serialization();
    let queue = JobQueue::new(pool.clone())?;
    let mut workers = Workers::new();
    register_review_notifications(&mut workers, pool.clone(), smtp_mail(&origin)?, origin)?;
    let client = JobQueue::worker(pool.clone(), workers, QueueConfig::new(2))?;
    let mut run = client.start()?;
    run.wait_ready().await?;
    eprintln!("Review worker running scheduled jobs and review email delivery.");

    let result = tokio::select! {
        result = run.wait() => result.map_err(Into::into),
        _ = run_cycle_scheduler(&pool) => Ok(()),
        _ = dispatch_loop(&pool, &queue) => Ok(()),
        _ = shutdown.recv() => Ok(()),
        result = tokio::signal::ctrl_c() => result.map_err(Into::into),
    };
    run.stop().await?;
    result
}

async fn run_cycle_scheduler(pool: &PgPool) {
    let review_series = PostgresReviewPeriodSeries::new(pool.clone());
    let goal_cycles = PostgresGoalCycles::new(pool.clone());
    let mut interval = tokio::time::interval(Duration::from_secs(60));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        interval.tick().await;
        if let Err(error) = enqueue_due_review_notifications(pool).await {
            eprintln!("Could not queue available review tasks: {error:?}");
        }
        for _ in 0..32 {
            match review_series.generate_due_review_period().await {
                Ok(true) => {}
                Ok(false) => break,
                Err(_) => {
                    eprintln!("Could not generate a scheduled review period.");
                    break;
                }
            }
        }
        for _ in 0..32 {
            match goal_cycles.generate_due_cycle().await {
                Ok(true) => {}
                Ok(false) => break,
                Err(error) => {
                    eprintln!("Could not generate a scheduled goal cycle: {error:?}");
                    break;
                }
            }
        }
    }
}

async fn dispatch_loop(pool: &PgPool, queue: &JobQueue) {
    let mut ticker = tokio::time::interval(Duration::from_secs(10));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        ticker.tick().await;
        if let Err(error) = dispatch_review_notifications(pool, queue).await {
            eprintln!("Could not queue review emails: {error}");
        }
    }
}
