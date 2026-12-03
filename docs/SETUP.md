# Fresh-install checklist

Use the [README](../README.md#run-locally) for local services or the [deployment guide](DEPLOYMENT.md) for a hosted environment.

## First company administrator

1. Wait for Keycloak to finish importing the realm before starting the API. In local development, verify discovery with:

   ```sh
   curl --fail --silent --show-error http://127.0.0.1:8180/realms/employee-performance/.well-known/openid-configuration
   ```

   Then verify API health and open the app at `http://127.0.0.1:5173`.
2. In the configured Keycloak realm, create the first administrator’s sign-in account. Set its email to verified and configure a password. The app uses the realm account for identity and the invitation to grant company access.
3. Run the provisioner with the same `DATABASE_URL` the API uses. The hosted command assumes the release binary is available in the current directory. Replace the example names and email.

   ```sh
   ./provision_company "Example Company" "Example Company Ltd" example admin@example.com
   ```

   In local development, use `cargo run --bin provision_company --` followed by the same four arguments. Keep the printed invitation token private.

4. On the sign-in page, choose **Use an invitation**. Enter the token and sign in with the matching Keycloak account. After redemption, use normal sign-in for future sessions.

## Configure the company

1. In **Settings**, verify the company name and time zone. Goal dates and effective work assignments use the company time zone.
2. Create branches, organizational units, jobs, and positions as needed. Add employees with their company-issued IDs and effective work assignments. Set managers where manager-based approvals are required.
3. In **Users and access**, link memberships to the corresponding employee records and grant the appropriate company or branch roles. If email onboarding is configured, invite users from this screen.
4. In **Settings → Approval policies**, configure single-owner or multi-employee Goal creation, assigned Goal target changes, edits, and progress updates at company or branch scope. Verify that each enabled stage has an eligible approver.
5. In a test company, create a goal and update progress. With approval enabled, confirm the submitter can see the request in **My requests** and a different eligible employee can act on it from **Approvals**. Confirm the approved value appears in Goals.

## Verify Goals and Reviews

1. Create a Goal Cycle that covers the test Goal period. In **Goals → Create goal**, select more than one employee in **Owner** for an Individual Goal. Set the cycle and a shared numeric measurement. Add overrides or delegate progress updates where needed.
2. Submit the Goal and open **Goals → Bulk assignments** to check branch outcomes. If a branch requires approval, sign in as its eligible approver and act from **Approvals → Goal assignment approvals**.
3. Sign in as an owner or assigned updater and use **Goals → My responsibilities** to find the Goal. Submit a progress update, approve it if required, and close the Goal before using its score in a review.
4. Set up a scored review template and Review Cycle. Configure the period to use that Goal Cycle and set its weight for the scoring reviewer role. Launch the period, complete the review, and release the result. Sign in as the reviewee and open **Reviews → My Review Results** to confirm the weighted score and rating.


## Background worker

1. Start PostgreSQL and the API. Wait for `GET /api/health` to succeed so the application schema is ready.
2. In a separate terminal, use the same `DATABASE_URL` as the API to initialize River and start the worker.

   ```sh
   cargo run --locked --bin migrate_jobs
   cargo run --locked --bin review_worker
   ```

   In a hosted environment, run the corresponding release binaries and supervise `review_worker` separately from the API. River uses the `app_jobs` schema in the existing PostgreSQL database. The worker can run recurring cycles with SMTP disabled.

## Review email delivery

For local development, start Mailpit with `docker compose --profile identity up -d mailpit`. Add or uncomment these settings in `.env` before starting the worker.

```dotenv
APP_UI_ORIGIN=http://127.0.0.1:5173
ONBOARDING_SMTP_HOST=127.0.0.1
ONBOARDING_SMTP_PORT=1025
ONBOARDING_LOCAL_PLAINTEXT_SMTP=true
ONBOARDING_EMAIL_FROM="Employee Performance <accounts@example.test>"
```

The worker uses these SMTP settings independently of Keycloak’s invitation configuration. For deployment, set `APP_UI_ORIGIN` to the public app origin, configure a STARTTLS SMTP server, and set both `ONBOARDING_SMTP_USERNAME` and `ONBOARDING_SMTP_PASSWORD` if the server requires authentication. Plaintext SMTP is reserved for an unauthenticated loopback development mail sink.

To verify delivery in a test company:

1. Link an active employee record to an active user with **Employee access** and a verified sign-in email.
2. Launch a review period with that user assigned as a reviewer. Set the task’s opening date to today in the company’s time zone. For an ordered period, complete or waive the earlier required tasks to open the next stage.
3. Look for **A review is ready for you** in [Mailpit](http://127.0.0.1:8025). The link opens **Reviews → My Reviews**. Allow about a minute for the worker to pick up a newly available task.

## Common setup problems

| Symptom | Check |
| --- | --- |
| API startup reports a connection refusal for OIDC discovery | Confirm Keycloak is running and reachable from the API, and compare `OIDC_ISSUER` to the realm’s discovery issuer. |
| Keycloak rejects the redirect URI | Register the exact `OIDC_CALLBACK` on the browser client. |
| Sign-in or a write fails with a 403 | Confirm the address in the browser matches `APP_UI_ORIGIN`, including scheme and port. Check that the proxy routes `/auth/` and `/api/` to the API. |
| Invitation fails | Check the email on the invitation against the verified email on the realm account. Check whether the token has expired or was already redeemed. |
| A goal is missing from Goals after submission | Check **My requests** for a single-owner request or **Bulk assignments** for branch outcomes. The Goal appears after its approval clears. |
| Invitation email is missing | Locally, check [Mailpit](http://127.0.0.1:8025). In deployment, check the SMTP configuration for both Keycloak and the API. |
| Review notification email is missing | Confirm the worker is running with SMTP configured, the reviewer has a verified email and **Employee access**, and the task is **Available** in **My Reviews**. Check Mailpit or the worker logs for delivery failures. |
