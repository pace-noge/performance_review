use std::{env, io};

use crate::application::access::AccessError;

pub fn load_local_env() -> Result<(), AccessError> {
    match dotenvy::from_path(".env") {
        Ok(()) => Ok(()),
        Err(dotenvy::Error::Io(error)) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(dotenvy::Error::Io(error)) => Err(format!("cannot read .env: {error}").into()),
        Err(_) => Err("cannot parse .env; check that each setting uses KEY=value syntax".into()),
    }
}

pub fn database_url() -> Result<String, AccessError> {
    match env::var("DATABASE_URL") {
        Ok(url) if !url.trim().is_empty() => Ok(url),
        _ => Err("set DATABASE_URL in the environment or in the project .env file".into()),
    }
}

use reqwest::Url;

use super::{invitation_mail::SmtpInvitationMail, keycloak_admin::KeycloakAdmin};

pub fn onboarding_adapters(
    issuer: Url,
    browser_client: String,
    ui_origin: &str,
) -> Result<Option<(KeycloakAdmin, SmtpInvitationMail)>, AccessError> {
    let Ok(client_id) = env::var("ONBOARDING_KEYCLOAK_CLIENT_ID") else {
        return Ok(None);
    };
    let client_secret = required("ONBOARDING_KEYCLOAK_CLIENT_SECRET")?;
    let url = format!("{ui_origin}/invitations");
    Ok(Some((
        KeycloakAdmin::new(issuer, client_id, client_secret, browser_client, url)?,
        smtp_mail(ui_origin)?,
    )))
}

pub fn smtp_mail(ui_origin: &str) -> Result<SmtpInvitationMail, AccessError> {
    let smtp_host = required("ONBOARDING_SMTP_HOST")?;
    let smtp_port = env::var("ONBOARDING_SMTP_PORT")
        .unwrap_or_else(|_| "587".into())
        .parse()?;
    let smtp_sender = required("ONBOARDING_EMAIL_FROM")?;
    let credentials = match (
        env::var("ONBOARDING_SMTP_USERNAME").ok(),
        env::var("ONBOARDING_SMTP_PASSWORD").ok(),
    ) {
        (Some(user), Some(password)) => Some((user, password)),
        (None, None) => None,
        _ => return Err("configure both SMTP username and password".into()),
    };
    let plaintext = env::var("ONBOARDING_LOCAL_PLAINTEXT_SMTP").as_deref() == Ok("true");
    if plaintext
        && !ui_origin.starts_with("http://127.0.0.1:")
        && !ui_origin.starts_with("http://localhost:")
    {
        return Err("plaintext SMTP requires a loopback development UI".into());
    }
    SmtpInvitationMail::new(
        &smtp_host,
        smtp_port,
        credentials,
        plaintext,
        &smtp_sender,
        format!("{ui_origin}/invitations"),
    )
}

fn required(name: &str) -> Result<String, AccessError> {
    env::var(name)
        .ok()
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| format!("set {name} to enable email onboarding").into())
}
