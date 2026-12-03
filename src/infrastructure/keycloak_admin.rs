use std::{collections::HashMap, time::Duration};

use reqwest::{Client, StatusCode, Url};
use serde::Deserialize;
use serde_json::json;

use crate::application::{
    access::AccessError,
    onboarding::{AccountProvider, ProviderIdentity},
};

const MARKER: &str = "ep_provisioned";
const ACTION_LIFESPAN_SECONDS: &str = "86400";

pub struct KeycloakAdmin {
    http: Client,
    issuer: Url,
    users: Url,
    client_id: String,
    client_secret: String,
    browser_client: String,
    continue_url: String,
}

#[derive(Deserialize)]
struct ServiceToken {
    access_token: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Account {
    id: String,
    email: Option<String>,
    #[serde(default)]
    email_verified: bool,
    #[serde(default)]
    enabled: bool,
    #[serde(default)]
    attributes: HashMap<String, Vec<String>>,
}

#[derive(Deserialize)]
struct Credential {
    #[serde(rename = "type")]
    kind: String,
}

impl KeycloakAdmin {
    pub fn new(
        issuer: Url,
        client_id: String,
        client_secret: String,
        browser_client: String,
        continue_url: String,
    ) -> Result<Self, AccessError> {
        let path = issuer.path().trim_end_matches('/');
        let (prefix, realm) = path
            .rsplit_once("/realms/")
            .ok_or("invalid Keycloak issuer path")?;
        if realm.is_empty() || realm.contains('/') {
            return Err("invalid Keycloak realm".into());
        }
        let mut users = issuer.clone();
        users.set_path(&format!("{prefix}/admin/realms/{realm}/users"));
        let http = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(12))
            .build()?;
        Ok(Self {
            http,
            issuer,
            users,
            client_id,
            client_secret,
            browser_client,
            continue_url,
        })
    }

    async fn token(&self) -> Result<String, AccessError> {
        let url = format!(
            "{}/protocol/openid-connect/token",
            self.issuer.as_str().trim_end_matches('/')
        );
        let token: ServiceToken = self
            .http
            .post(url)
            .basic_auth(&self.client_id, Some(&self.client_secret))
            .form(&[("grant_type", "client_credentials")])
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        Ok(token.access_token)
    }

    async fn exact(&self, email: &str, token: &str) -> Result<Option<Account>, AccessError> {
        let accounts: Vec<Account> = self
            .http
            .get(self.users.clone())
            .bearer_auth(token)
            .query(&[
                ("email", email),
                ("exact", "true"),
                ("max", "3"),
                ("briefRepresentation", "false"),
            ])
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let mut matches = accounts.into_iter().filter(|account| {
            account
                .email
                .as_deref()
                .is_some_and(|candidate| candidate.eq_ignore_ascii_case(email))
        });
        let found = matches.next();
        if matches.next().is_some() {
            return Err("multiple Keycloak accounts use the invitation email".into());
        }
        Ok(found)
    }

    fn operation(&self, user: &str, operation: &str) -> Result<Url, AccessError> {
        let mut url = self.users.clone();
        url.path_segments_mut()
            .map_err(|_| "invalid Keycloak users URL")?
            .push(user)
            .push(operation);
        Ok(url)
    }

    async fn needs_setup(&self, account: &Account, token: &str) -> Result<bool, AccessError> {
        let owned = account
            .attributes
            .get(MARKER)
            .is_some_and(|values| values.iter().any(|value| value == "true"));
        if !owned {
            return Ok(false);
        }
        let credentials: Vec<Credential> = self
            .http
            .get(self.operation(&account.id, "credentials")?)
            .bearer_auth(token)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        Ok(!credentials
            .iter()
            .any(|credential| credential.kind == "password"))
    }
}

impl AccountProvider for KeycloakAdmin {
    async fn resolve(&self, email: &str) -> Result<ProviderIdentity, AccessError> {
        let token = self.token().await?;
        let account = match self.exact(email, &token).await? {
            Some(account) => account,
            None => {
                let response = self
                    .http
                    .post(self.users.clone())
                    .bearer_auth(&token)
                    .json(&json!({
                        "username": email, "email": email, "enabled": true, "emailVerified": false,
                        "attributes": { (MARKER): ["true"] }
                    }))
                    .send()
                    .await?;
                if response.status() != StatusCode::CONFLICT {
                    response.error_for_status()?;
                }
                self.exact(email, &token)
                    .await?
                    .ok_or("provisioned Keycloak identity was not found")?
            }
        };
        if !account.enabled {
            return Err("Keycloak identity is disabled".into());
        }
        let needs_setup = self.needs_setup(&account, &token).await?;
        if !needs_setup && !account.email_verified {
            return Err("existing Keycloak identity has not verified its email".into());
        }
        Ok(ProviderIdentity {
            issuer: self.issuer.to_string(),
            subject: account.id,
            needs_setup,
        })
    }

    async fn send_setup(&self, identity: &ProviderIdentity) -> Result<(), AccessError> {
        let token = self.token().await?;
        self.http
            .put(self.operation(&identity.subject, "execute-actions-email")?)
            .bearer_auth(token)
            .query(&[
                ("client_id", self.browser_client.as_str()),
                ("redirect_uri", self.continue_url.as_str()),
                ("lifespan", ACTION_LIFESPAN_SECONDS),
            ])
            .json(&["UPDATE_PASSWORD", "VERIFY_EMAIL"])
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }
}
