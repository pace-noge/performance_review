use chrono::{Duration as DateDuration, Utc};
use employee_performance::infrastructure::jobs::{JobQueue, migrate_jobs};
use riverqueue::{EventKind, Job, JobArgs, QueueConfig, WorkContext, WorkOutcome, Workers};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

#[derive(Clone, Debug, Deserialize, JobArgs, Serialize)]
#[river(kind = "test_generate_occurrence")]
struct GenerateOccurrence {
    series_id: i64,
}

async fn generate(
    context: WorkContext,
    job: Job<GenerateOccurrence>,
) -> Result<WorkOutcome, riverqueue::Error> {
    let client = context.client().unwrap();
    let pool = client.database().as_postgres().unwrap().pool();
    let mut transaction = riverqueue::database::begin_postgres(pool).await?;
    sqlx::query(
        "INSERT INTO test_occurrences(series_id) SELECT id FROM test_series WHERE id=$1
         ON CONFLICT DO NOTHING",
    )
    .bind(job.args.series_id)
    .execute(&mut *transaction)
    .await?;
    context.job_complete_tx(&mut transaction).await?;
    transaction.commit().await?;
    Ok(WorkOutcome::Complete)
}

#[sqlx::test]
async fn committed_job_survives_restart_and_rollbacks_leave_no_jobs(pool: PgPool) {
    migrate_jobs(&pool).await.unwrap();
    migrate_jobs(&pool).await.unwrap();
    sqlx::raw_sql(
        "CREATE TABLE test_series(id bigint PRIMARY KEY);
         CREATE TABLE test_occurrences(series_id bigint PRIMARY KEY REFERENCES test_series(id));",
    )
    .execute(&pool)
    .await
    .unwrap();

    let queue = JobQueue::new(pool.clone()).unwrap();
    let mut workers = Workers::new();
    workers.add_fn(generate).unwrap();
    let first_worker = JobQueue::worker(pool.clone(), workers, QueueConfig::new(2)).unwrap();
    let mut first_run = first_worker.start().unwrap();
    let mut transaction = pool.begin().await.unwrap();
    sqlx::query("INSERT INTO test_series VALUES (1)")
        .execute(&mut *transaction)
        .await
        .unwrap();
    queue
        .schedule(
            &mut transaction,
            GenerateOccurrence { series_id: 1 },
            Utc::now(),
        )
        .await
        .unwrap();
    transaction.rollback().await.unwrap();
    let rolled_back = sqlx::query_as::<_, (i64, i64)>(
        "SELECT (SELECT count(*) FROM test_series), (SELECT count(*) FROM app_jobs.river_job)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(rolled_back, (0, 0));

    let mut transaction = pool.begin().await.unwrap();
    sqlx::query("INSERT INTO test_series VALUES (2)")
        .execute(&mut *transaction)
        .await
        .unwrap();
    queue
        .schedule(
            &mut transaction,
            GenerateOccurrence { series_id: 2 },
            Utc::now() + DateDuration::seconds(5),
        )
        .await
        .unwrap();
    transaction.commit().await.unwrap();
    let state: String = sqlx::query_scalar("SELECT state::text FROM app_jobs.river_job")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(state, "scheduled");
    first_run.stop().await.unwrap();
    drop(first_worker);
    drop(queue);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM test_occurrences")
            .fetch_one(&pool)
            .await
            .unwrap(),
        0
    );

    let mut workers = Workers::new();
    workers.add_fn(generate).unwrap();
    let worker = JobQueue::worker(pool.clone(), workers, QueueConfig::new(2)).unwrap();
    let mut completed = worker.subscribe(&[EventKind::JobCompleted]).unwrap();
    let mut run = worker.start().unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(20), completed.recv())
        .await
        .unwrap()
        .unwrap();
    let count =
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM test_occurrences WHERE series_id=2")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(count, 1);
    run.stop().await.unwrap();
}

#[sqlx::test(migrations = "./migrations")]
async fn review_notification_is_dispatched_once_and_delivered_by_river(pool: PgPool) {
    use employee_performance::infrastructure::{
        invitation_mail::SmtpInvitationMail,
        review_notifications::{dispatch_review_notifications, register_review_notifications},
    };
    use tokio::{
        io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
        net::TcpListener,
    };
    use uuid::Uuid;

    migrate_jobs(&pool).await.unwrap();
    let company = Uuid::new_v4();
    let employee = Uuid::new_v4();
    let user = Uuid::new_v4();
    let membership = Uuid::new_v4();
    let cycle = Uuid::new_v4();
    let period = Uuid::new_v4();
    let template = Uuid::new_v4();
    let assignment = Uuid::new_v4();
    sqlx::query("INSERT INTO companies(id,display_name,legal_name,code,time_zone) VALUES($1,'Test','Test','test','UTC')")
        .bind(company).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO employees(id,company_id,company_employee_id,name) VALUES($1,$2,'1','Test reviewer')")
        .bind(employee).bind(company).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO users(id,issuer,subject,email) VALUES($1,'test','reviewer','reviewer@example.test')")
        .bind(user).execute(&pool).await.unwrap();
    sqlx::query(
        "INSERT INTO company_memberships(id,company_id,user_id,employee_id) VALUES($1,$2,$3,$4)",
    )
    .bind(membership)
    .bind(company)
    .bind(user)
    .bind(employee)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO access_grants(id,company_id,membership_id,role) VALUES($1,$2,$3,'employee')",
    )
    .bind(Uuid::new_v4())
    .bind(company)
    .bind(membership)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO review_cycles(id,company_id,name,defaults) VALUES($1,$2,'Test','{}')")
        .bind(cycle)
        .bind(company)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO review_periods(id,company_id,cycle_id,name,evaluation_start,evaluation_end,config,state) VALUES($1,$2,$3,'Test',current_date,current_date,'{}','open')")
        .bind(period).bind(company).bind(cycle).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO review_templates(id,company_id) VALUES($1,$2)")
        .bind(template)
        .bind(company)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO review_template_versions(company_id,template_id,version,definition,published_at) VALUES($1,$2,1,'{}',now())")
        .bind(company).bind(template).execute(&pool).await.unwrap();
    sqlx::query(
        "INSERT INTO review_period_participants(company_id,period_id,employee_id) VALUES($1,$2,$3)",
    )
    .bind(company)
    .bind(period)
    .bind(employee)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO review_assignments(id,company_id,period_id,employee_id,reviewer_id,role,stage,template_id,template_version,required,opens_on,due_on)
                 VALUES($1,$2,$3,$4,$4,'self_review',0,$5,1,true,current_date-1,current_date+1)")
        .bind(assignment).bind(company).bind(period).bind(employee).bind(template).execute(&pool).await.unwrap();
    employee_performance::infrastructure::review_tasks::enqueue_due_review_notifications(&pool)
        .await
        .unwrap();
    let queue = JobQueue::new(pool.clone()).unwrap();
    let (first, second) = tokio::join!(
        dispatch_review_notifications(&pool, &queue),
        dispatch_review_notifications(&pool, &queue)
    );
    assert_eq!(first.unwrap() + second.unwrap(), 1);

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        let mut socket = BufReader::new(socket);
        socket
            .get_mut()
            .write_all(b"220 test SMTP\r\n")
            .await
            .unwrap();
        let mut message = String::new();
        let mut line = String::new();
        loop {
            line.clear();
            if socket.read_line(&mut line).await.unwrap() == 0 {
                break;
            }
            let reply = if line.starts_with("EHLO") {
                "250 test SMTP\r\n"
            } else if line.starts_with("DATA") {
                socket
                    .get_mut()
                    .write_all(b"354 send message\r\n")
                    .await
                    .unwrap();
                loop {
                    line.clear();
                    assert_ne!(socket.read_line(&mut line).await.unwrap(), 0);
                    if line == ".\r\n" {
                        break;
                    }
                    message.push_str(&line);
                }
                socket.get_mut().write_all(b"250 queued\r\n").await.unwrap();
                return message;
            } else {
                "250 OK\r\n"
            };
            socket.get_mut().write_all(reply.as_bytes()).await.unwrap();
        }
        message
    });

    let origin = "http://127.0.0.1:5173";
    let mail = SmtpInvitationMail::new(
        "127.0.0.1",
        port,
        None,
        true,
        "sender@example.test",
        origin.into(),
    )
    .unwrap();
    let mut workers = Workers::new();
    register_review_notifications(&mut workers, pool.clone(), mail, origin.into()).unwrap();
    let worker = JobQueue::worker(pool.clone(), workers, QueueConfig::new(2)).unwrap();
    let mut completed = worker.subscribe(&[EventKind::JobCompleted]).unwrap();
    let mut run = worker.start().unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(20), completed.recv())
        .await
        .unwrap()
        .unwrap();
    let delivered: bool = sqlx::query_scalar(
        "SELECT delivered_at IS NOT NULL FROM review_task_notifications WHERE assignment_id=$1",
    )
    .bind(assignment)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(delivered);
    assert_eq!(
        dispatch_review_notifications(&pool, &queue).await.unwrap(),
        0
    );
    let message = server.await.unwrap().replace("=\r\n", "");
    assert!(message.contains("reviewer@example.test"));
    assert!(message.contains("A review is ready for you"));
    assert!(message.contains(&format!("{origin}/companies/{company}/reviews/my-reviews")));
    run.stop().await.unwrap();
}
