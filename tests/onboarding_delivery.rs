use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use employee_performance::{
    application::{
        access::AccessError,
        onboarding::{
            AccountProvider, Delivery, InvitationMail, OnboardingRepository, ProviderIdentity,
            deliver,
        },
    },
    infrastructure::PostgresOnboarding,
};
use sqlx::PgPool;
use uuid::Uuid;

struct Provider {
    fail_resolution: AtomicBool,
    fail_setup: AtomicBool,
    setup_calls: AtomicUsize,
}
impl AccountProvider for Provider {
    async fn resolve(&self, email: &str) -> Result<ProviderIdentity, AccessError> {
        if self.fail_resolution.swap(false, Ordering::SeqCst) {
            return Err("provider unavailable".into());
        }
        Ok(ProviderIdentity {
            issuer: "https://issuer.example".into(),
            subject: email.into(),
            needs_setup: email.starts_with("new@"),
        })
    }

    async fn send_setup(&self, _: &ProviderIdentity) -> Result<(), AccessError> {
        self.setup_calls.fetch_add(1, Ordering::SeqCst);
        if self.fail_setup.swap(false, Ordering::SeqCst) {
            return Err("provider SMTP unavailable".into());
        }
        Ok(())
    }
}

#[derive(Default)]
struct Mail(AtomicUsize);
impl InvitationMail for Mail {
    async fn send_existing(&self, _: &str) -> Result<(), AccessError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

#[sqlx::test(migrations = "./migrations")]
async fn failed_delivery_is_retryable_without_rebinding_or_changing_role(pool: PgPool) {
    let company = Uuid::new_v4();
    sqlx::query("INSERT INTO companies(id,display_name,legal_name,code) VALUES($1,'A','A','a')")
        .bind(company)
        .execute(&pool)
        .await
        .unwrap();
    let repo = PostgresOnboarding::new(pool.clone());
    let provider = Provider {
        fail_resolution: AtomicBool::new(true),
        fail_setup: AtomicBool::new(true),
        setup_calls: AtomicUsize::new(0),
    };
    let mail = Mail::default();
    let id = repo
        .create_email_invite(company, "new@example.org", "company_admin")
        .await
        .unwrap()
        .unwrap();
    assert!(
        repo.create_email_invite(company, "new@example.org", "employee")
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        deliver(&repo, &provider, &mail, company, id).await.unwrap(),
        Delivery::Failed
    );
    assert_eq!(
        deliver(&repo, &provider, &mail, company, id).await.unwrap(),
        Delivery::Failed
    );
    let bound = sqlx::query_as::<_, (String, String)>(
        "SELECT subject,role FROM company_email_invitations WHERE id=$1",
    )
    .bind(id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(bound, ("new@example.org".into(), "company_admin".into()));
    assert_eq!(
        deliver(&repo, &provider, &mail, company, id).await.unwrap(),
        Delivery::Sent
    );
    assert_eq!(provider.setup_calls.load(Ordering::SeqCst), 2);

    let existing = repo
        .create_email_invite(company, "existing@example.org", "employee")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        deliver(&repo, &provider, &mail, Uuid::new_v4(), existing)
            .await
            .unwrap(),
        Delivery::Unavailable
    );
    assert_eq!(
        deliver(&repo, &provider, &mail, company, existing)
            .await
            .unwrap(),
        Delivery::Sent
    );
    assert_eq!(mail.0.load(Ordering::SeqCst), 1);
    assert_eq!(provider.setup_calls.load(Ordering::SeqCst), 2);
    assert!(repo.revoke_email_invite(company, existing).await.unwrap());
    assert_eq!(
        deliver(&repo, &provider, &mail, company, existing)
            .await
            .unwrap(),
        Delivery::Unavailable
    );
}
