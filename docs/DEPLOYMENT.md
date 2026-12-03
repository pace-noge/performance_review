# Deployment guide

This guide uses a single public application origin and a separate Keycloak hostname. Replace `performance.example.com` and `accounts.example.com` with your own domains. The checklist assumes an existing HTTPS reverse proxy, a PostgreSQL service, and a process supervisor for the Rust API.

## 1. Prepare PostgreSQL and Keycloak

- Use a private PostgreSQL instance for application data. The development Compose stack uses PostgreSQL 17. The API applies SQL migrations at startup, so its database role needs the privileges to run those migrations. Check that the `btree_gist` extension is available and can be installed.
- Configure Keycloak in production mode with a persistent database and a fixed public HTTPS hostname. Where the proxy terminates TLS, configure Keycloak for that topology and have the proxy overwrite the forwarded headers it trusts. [Keycloak hostname configuration](https://www.keycloak.org/server/hostname)
- Configure an OpenID Connect browser client in the realm with Authorization Code and PKCE S256. Allow the exact redirect URI `https://performance.example.com/auth/callback`. Add `https://performance.example.com/invitations` as an allowed redirect if using branded account setup. Both the API and a user’s browser must reach the issuer.
- Use the [local Compose stack](../compose.yaml) for development. Provision production PostgreSQL, Keycloak, and TLS through the deployment platform.

## 2. Build the release

Run from the repository root on a build machine that targets the deployment environment.

```sh
cargo build --release --locked --bin employee-performance --bin provision_company --bin migrate_jobs --bin review_worker
npm --prefix web ci
npm --prefix web run build
```

Deploy `target/release/employee-performance` and serve the contents of `web/dist/`. Keep `target/release/provision_company` available for administrator provisioning and ship the `migrate_jobs` and `review_worker` binaries with the same release. Record the source revision used for both the frontend and API artifacts.

## 3. Supply runtime settings

Set the following through the service manager or deployment platform. Inject the database URL and any client or mail secrets from the platform’s secret store. The process environment takes precedence over a local `.env`.

| Setting | Production value |
| --- | --- |
| `DATABASE_URL` | Private PostgreSQL connection URL with credentials and the database provider’s TLS settings |
| `APP_BIND` | `127.0.0.1:3000` when the proxy shares the API host. For containers, bind to the private interface reachable by the proxy. |
| `APP_UI_ORIGIN` | `https://performance.example.com` |
| `OIDC_ISSUER` | `https://accounts.example.com/realms/employee-performance`, or the exact issuer for your deployment |
| `OIDC_CLIENT_ID` | The configured browser client ID |
| `OIDC_CLIENT_SECRET` | Set only for a confidential browser client |
| `OIDC_CALLBACK` | `https://performance.example.com/auth/callback` |

The production callback must use the same HTTPS origin as the frontend. The app uses that origin for write-request checks and HTTPS for secure session cookies.

### Optional email onboarding

Install the [Keycloak login and email themes](../dev/keycloak/themes/employee-performance), then configure Keycloak’s SMTP settings for account setup mail. For API-delivered invitations, add the dedicated Keycloak service client and set `ONBOARDING_KEYCLOAK_CLIENT_ID`, `ONBOARDING_KEYCLOAK_CLIENT_SECRET`, `ONBOARDING_SMTP_HOST`, and `ONBOARDING_EMAIL_FROM`. SMTP port defaults to `587`. If authentication is needed, set both `ONBOARDING_SMTP_USERNAME` and `ONBOARDING_SMTP_PASSWORD`. Leave `ONBOARDING_LOCAL_PLAINTEXT_SMTP` unset in production. Follow the [onboarding notes](HANDOFF.md#email-onboarding) for the service client’s permissions and the managed Keycloak user attribute.

## 4. Configure routing and start the API

On `performance.example.com`, proxy `/api/` and `/auth/` to the Rust service with their original paths. Serve other requests from `web/dist` and fall back to `index.html` for Vue routes such as `/companies/…/goals` and `/invitations`. For example, these locations can go in an existing HTTPS NGINX server block on the same host as the API. [NGINX reverse proxy documentation](https://docs.nginx.com/nginx/admin-guide/web-server/reverse-proxy/)

```nginx
root /srv/employee-performance/web;

location /api/ {
    proxy_pass http://127.0.0.1:3000;
}

location /auth/ {
    proxy_pass http://127.0.0.1:3000;
}

location /assets/ {
    try_files $uri =404;
}

location / {
    try_files $uri $uri/ /index.html;
}
```

Start the release binary under the process supervisor. Check logs for database migration and OIDC discovery errors. `GET /api/health` confirms the API is responding. Verify database access and sign-in separately with a browser smoke test.

## 5. First use and upgrades

- Follow the [fresh-install checklist](SETUP.md) to provision the first company administrator and verify sign-in, goals, and approvals.
- Back up both the application database and Keycloak data before upgrading. Run the release in staging with a realistic schema first. Deploy matching frontend and API builds, monitor migration logs, and repeat the browser smoke test. Plan any rollback around schema compatibility and the tested database restore procedure.
- After the API applies application migrations, initialize River with the release `migrate_jobs` binary and start the release `review_worker` binary under the process supervisor. Both processes use the same PostgreSQL database through separate pools. The worker owns recurring cycles and review availability email. Set the public `APP_UI_ORIGIN` and SMTP environment variables on the worker. See the [developer guide](DEVELOPMENT.md#background-jobs).
- Monitor worker logs, the age of unqueued review notification events, and discarded `review_task_available` jobs in `app_jobs.river_job`. Size the database connection budget for both services. Individual goal repeat generation, goal date-boundary recalculation, and goal approval email remain pending.


## 6. Verify the hosted configuration

1. From the API host, fetch the realm discovery document and confirm its issuer matches `OIDC_ISSUER`. From a clean browser session, sign in through the public URL and confirm the callback returns to the application over HTTPS.
2. Inspect the app session cookie in the browser. Confirm it has `Secure`, `HttpOnly`, and `SameSite=Lax`. Save a test Goal to confirm the proxy preserves the public origin for write requests.
3. Send a Keycloak password-setup email and a review availability email to a staging test account. Verify receipt, the expected sender, and links on the configured HTTPS origins. Verify that the approved SMTP relay accepts STARTTLS and that the worker records the review notification as delivered.
