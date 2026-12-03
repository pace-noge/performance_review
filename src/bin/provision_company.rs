use employee_performance::{
    application::{
        access::AccessError,
        provisioning::{ProvisionCompany, provision_company},
    },
    infrastructure::{
        PostgresProvisioning,
        config::{database_url, load_local_env},
    },
};
use sqlx::PgPool;

#[tokio::main]
async fn main() -> Result<(), AccessError> {
    let [display_name, legal_name, code, admin_email] =
        <[String; 4]>::try_from(std::env::args().skip(1).collect::<Vec<_>>())
            .map_err(|_| "usage: provision_company DISPLAY_NAME LEGAL_NAME CODE ADMIN_EMAIL")?;
    load_local_env()?;
    let pool = PgPool::connect(&database_url()?).await?;
    sqlx::migrate!().run(&pool).await?;
    let company = provision_company(
        &PostgresProvisioning::new(pool),
        &ProvisionCompany {
            display_name,
            legal_name,
            code,
            admin_email,
        },
    )
    .await?;
    println!("Company ID: {}", company.company_id);
    println!("Admin invitation token: {}", company.invitation_token);
    Ok(())
}
