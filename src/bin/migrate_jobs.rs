use employee_performance::{
    application::access::AccessError,
    infrastructure::{
        config::{database_url, load_local_env},
        jobs::migrate_jobs,
    },
};
use sqlx::PgPool;

#[tokio::main]
async fn main() -> Result<(), AccessError> {
    load_local_env()?;
    let pool = PgPool::connect(&database_url()?).await?;
    let versions = migrate_jobs(&pool).await?;
    if versions.is_empty() {
        println!("River schema is up to date.");
    } else {
        println!("Applied River schema versions: {versions:?}");
    }
    Ok(())
}
