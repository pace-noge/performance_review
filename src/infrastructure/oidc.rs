use openidconnect::TokenResponse;
use std::time::Duration;

use openidconnect::{
    AuthorizationCode, ClientId, ClientSecret, CsrfToken, EndpointMaybeSet, EndpointNotSet,
    EndpointSet, IssuerUrl, Nonce, PkceCodeChallenge, PkceCodeVerifier, RedirectUrl, Scope,
    core::{CoreAuthenticationFlow, CoreClient, CoreProviderMetadata},
    reqwest,
};

use crate::application::{access::AccessError, invitations::VerifiedIdentity};

use crate::application::sessions::PendingLogin;

type Client = CoreClient<
    EndpointSet,
    EndpointNotSet,
    EndpointNotSet,
    EndpointNotSet,
    EndpointMaybeSet,
    EndpointMaybeSet,
>;

pub struct Oidc {
    client: Client,
    http: reqwest::Client,
}

impl Oidc {
    pub async fn discover(
        issuer: String,
        client_id: String,
        secret: Option<String>,
        callback: String,
    ) -> Result<Self, AccessError> {
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(15))
            .build()?;
        let metadata = CoreProviderMetadata::discover_async(IssuerUrl::new(issuer)?, &http).await?;
        let client = CoreClient::from_provider_metadata(
            metadata,
            ClientId::new(client_id),
            secret.map(ClientSecret::new),
        )
        .set_redirect_uri(RedirectUrl::new(callback)?);
        Ok(Self { client, http })
    }

    pub fn begin(&self, invite_hash: Option<Vec<u8>>) -> (String, PendingLogin) {
        let (challenge, verifier) = PkceCodeChallenge::new_random_sha256();
        let (url, state, nonce) = self
            .client
            .authorize_url(
                CoreAuthenticationFlow::AuthorizationCode,
                CsrfToken::new_random,
                Nonce::new_random,
            )
            .add_scope(Scope::new("email".into()))
            .set_pkce_challenge(challenge)
            .url();
        (
            url.to_string(),
            PendingLogin {
                state: state.secret().to_owned(),
                nonce: nonce.secret().to_owned(),
                verifier: verifier.secret().to_owned(),
                invite_hash,
            },
        )
    }

    pub async fn verify(
        &self,
        code: String,
        pending: &PendingLogin,
    ) -> Result<VerifiedIdentity, AccessError> {
        let response = self
            .client
            .exchange_code(AuthorizationCode::new(code))?
            .set_pkce_verifier(PkceCodeVerifier::new(pending.verifier.clone()))
            .request_async(&self.http)
            .await?;
        let token = response.id_token().ok_or("missing ID token")?;
        let verifier = self.client.id_token_verifier();
        let claims = token.claims(&verifier, &Nonce::new(pending.nonce.clone()))?;
        let email = claims
            .email()
            .filter(|_| claims.email_verified() == Some(true))
            .ok_or("a verified email is required")?;
        Ok(VerifiedIdentity {
            issuer: claims.issuer().as_str().to_owned(),
            subject: claims.subject().as_str().to_owned(),
            email: email.as_str().to_owned(),
        })
    }
}
