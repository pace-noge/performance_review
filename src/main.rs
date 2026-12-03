use employee_performance::{
    application::access::AccessError,
    infrastructure::{
        config::{database_url, load_local_env, onboarding_adapters},
        oidc::Oidc,
    },
    presentation::http::{AuthState, authenticated_api, openapi},
};
use openidconnect::reqwest::Url;
use sqlx::PgPool;
use tokio::net::TcpListener;

#[tokio::main]
async fn main() -> Result<(), AccessError> {
    let mut args = std::env::args().skip(1);
    match (args.next().as_deref(), args.next()) {
        (Some("--openapi"), None) => {
            println!("{}", serde_json::to_string_pretty(&openapi())?);
            Ok(())
        }
        (None, None) => {
            load_local_env()?;
            let database_url = database_url()?;
            let address = std::env::var("APP_BIND").unwrap_or_else(|_| "127.0.0.1:3000".to_owned());
            let ui = configured_url("APP_UI_ORIGIN", "http://127.0.0.1:5173")?;
            if ui.path() != "/" {
                return Err("APP_UI_ORIGIN must be an origin without a path".into());
            }
            let issuer = configured_url(
                "OIDC_ISSUER",
                "http://127.0.0.1:8180/realms/employee-performance",
            )?;
            let callback = configured_url("OIDC_CALLBACK", "http://127.0.0.1:3000/auth/callback")?;
            if callback.origin() != ui.origin()
                && (callback.scheme() != "http"
                    || ui.scheme() != "http"
                    || callback.host_str() != ui.host_str())
            {
                return Err(
                    "OIDC_CALLBACK must share the UI origin outside local development".into(),
                );
            }
            let browser_client =
                std::env::var("OIDC_CLIENT_ID").unwrap_or_else(|_| "employee-performance".into());
            let ui_origin = ui.origin().ascii_serialization();
            let delivery = onboarding_adapters(issuer.clone(), browser_client.clone(), &ui_origin)?;
            let oidc = Oidc::discover(
                issuer.to_string(),
                browser_client,
                std::env::var("OIDC_CLIENT_SECRET").ok(),
                callback.to_string(),
            )
            .await?;
            let pool = PgPool::connect(&database_url).await?;
            sqlx::migrate!().run(&pool).await?;
            let mut state = AuthState::new(pool, oidc, ui_origin, ui.scheme() == "https");
            if let Some((provider, mail)) = delivery {
                state = state.with_delivery(provider, mail);
            }
            let listener = TcpListener::bind(address).await?;
            eprintln!("API listening on {}", listener.local_addr()?);
            axum::serve(listener, authenticated_api(state)).await?;
            Ok(())
        }
        _ => Err("usage: employee-performance [--openapi]".into()),
    }
}

fn configured_url(variable: &str, default: &str) -> Result<Url, AccessError> {
    let url = Url::parse(&std::env::var(variable).unwrap_or_else(|_| default.into()))?;
    let loopback = matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
    if url.host_str().is_none()
        || !(url.scheme() == "https" || (url.scheme() == "http" && loopback))
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(format!("invalid URL for {variable}").into());
    }
    Ok(url)
}
