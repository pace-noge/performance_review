use chrono::{DateTime, Utc};
use riverqueue::{
    Client, InsertOpts, JobArgs, QueueConfig, Workers,
    database::{PostgresDatabase, SchemaName},
    jiff::Timestamp,
    migrate::PostgresMigrator,
};
use sqlx::{Connection, PgConnection, PgPool, Postgres, Transaction};

use crate::application::access::AccessError;

const SCHEMA: &str = "app_jobs";
const QUEUE: &str = "default";

pub async fn migrate_jobs(pool: &PgPool) -> Result<Vec<i64>, AccessError> {
    // Use a dedicated lock connection because River applies migrations through the pool.
    let mut connection = PgConnection::connect_with(&pool.connect_options()).await?;
    let mut lock = connection.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(1346916434, 1)")
        .execute(&mut *lock)
        .await?;
    sqlx::query("CREATE SCHEMA IF NOT EXISTS app_jobs")
        .execute(pool)
        .await?;
    let versions = PostgresMigrator::new(pool.clone())
        .with_schema(SchemaName::new(SCHEMA)?)
        .migrate_up()
        .await?;
    lock.commit().await?;
    Ok(versions)
}

pub struct JobQueue {
    client: Client,
}

impl JobQueue {
    pub fn new(pool: PgPool) -> Result<Self, AccessError> {
        let database = PostgresDatabase::new(pool).with_schema(SchemaName::new(SCHEMA)?);
        Ok(Self {
            client: Client::builder(database).build()?,
        })
    }

    pub async fn schedule<A: JobArgs>(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        args: A,
        scheduled_at: DateTime<Utc>,
    ) -> Result<i64, AccessError> {
        let at = Timestamp::new(
            scheduled_at.timestamp(),
            scheduled_at.timestamp_subsec_nanos() as i32,
        )?;
        let inserted = self
            .client
            .insert(args)
            .opts(InsertOpts::default().with_scheduled_at(at))
            .tx(transaction)
            .await?;
        Ok(inserted.id())
    }

    pub fn worker(
        pool: PgPool,
        workers: Workers,
        queue: QueueConfig,
    ) -> Result<Client, AccessError> {
        let database = PostgresDatabase::new(pool).with_schema(SchemaName::new(SCHEMA)?);
        Ok(Client::builder(database)
            .workers(workers)
            .queue(QUEUE, queue)
            .build()?)
    }
}
