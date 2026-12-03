use employee_performance::{
    application::sessions::{PendingLogin, SessionRepository},
    infrastructure::sessions::SessionStore,
};
use sqlx::PgPool;
use uuid::Uuid;

#[sqlx::test(migrations = "./migrations")]
async fn login_flow_requires_browser_and_state_and_can_only_be_consumed_once(pool: PgPool) {
    let sessions = SessionStore::new(pool);
    let flow = sessions
        .begin(PendingLogin {
            state: "state".into(),
            nonce: "nonce".into(),
            verifier: "verifier".into(),
            invite_hash: None,
        })
        .await
        .unwrap();
    assert!(
        sessions
            .consume("wrong-browser", "state")
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        sessions
            .consume(&flow, "wrong-state")
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        sessions
            .consume(&flow, "state")
            .await
            .unwrap()
            .unwrap()
            .nonce,
        "nonce"
    );
    assert!(sessions.consume(&flow, "state").await.unwrap().is_none());
}

#[sqlx::test(migrations = "./migrations")]
async fn revoked_session_cannot_reauthenticate(pool: PgPool) {
    let user = Uuid::new_v4();
    sqlx::query("INSERT INTO users (id, issuer, subject) VALUES ($1, 'test', 'session')")
        .bind(user)
        .execute(&pool)
        .await
        .unwrap();
    let sessions = SessionStore::new(pool);
    let token = sessions.create(user).await.unwrap();
    assert_eq!(sessions.user(&token).await.unwrap(), Some(user));
    sessions.revoke(&token).await.unwrap();
    assert_eq!(sessions.user(&token).await.unwrap(), None);
}

#[sqlx::test(migrations = "./migrations")]
async fn app_session_identity_takes_precedence_over_stale_onboarding_cookie(pool: PgPool) {
    use employee_performance::application::invitations::VerifiedIdentity;

    let user = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO users (id, issuer, subject, email)
         VALUES ($1, 'https://issuer.example', 'returning', 'returning@example.org')",
    )
    .bind(user)
    .execute(&pool)
    .await
    .unwrap();
    let sessions = SessionStore::new(pool);
    let ordinary = sessions.create(user).await.unwrap();
    let onboarding = sessions
        .create_onboarding(&VerifiedIdentity {
            issuer: "https://issuer.example".into(),
            subject: "first-time".into(),
            email: "first-time@example.org".into(),
        })
        .await
        .unwrap();

    let identity = sessions
        .identity_for_invitations(Some(&ordinary), Some(&onboarding))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(identity.subject, "returning");
    assert_eq!(sessions.user(&onboarding).await.unwrap(), None);
    sessions.revoke(&ordinary).await.unwrap();
    let identity = sessions
        .identity_for_invitations(Some(&ordinary), Some(&onboarding))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(identity.subject, "first-time");
}
