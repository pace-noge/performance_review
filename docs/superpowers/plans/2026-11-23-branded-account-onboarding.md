# Branded Account Onboarding Implementation Plan

> **For agentic workers:** Use superpowers:executing-plans or superpowers:subagent-driven-development to implement in order. Verification steps are part of each task.

**Goal:** Let company admins invite people from the app and let invitees verify email, set credentials through branded Keycloak pages, and accept scoped access.

**Architecture:** Rust owns invitations, delivery status, acceptance, and company grants. Keycloak owns the authentication and account-action screens, and Vue presents admin and invitee workflows. PostgreSQL stores identity bindings, invitation state, and short-lived onboarding sessions.

**Tech stack:** Axum, SQLx, PostgreSQL, Keycloak, SMTP, Vue 3, and the existing OpenAPI client. Use a local mail capture service for development and verification.

**Spec:** [Branded account onboarding](../specs/2026-11-23-branded-account-onboarding-design.md).

## Global constraints

- Use the branded accounts hostname in deployment. Keep credentials on the Keycloak origin and secrets in the process environment.
- Require the configured issuer, subject, and verified normalized email to match before accepting a new invitation. Assign roles only after an explicit accept action.
- Preserve the existing single-use token flow. Existing accounts keep their credentials.
- Require active company-admin grants for invitation administration and enforce request-origin checks for mutations.
- Allow delivery retries without promising exactly-once email. Test with a local mail sink and disposable identities.
- Use a short-lived onboarding session with no company access. Reload active grants in the existing session middleware after acceptance.

## Task 1 — Invitation lifecycle and atomic claim

**Files:** `migrations/0009_email_onboarding.sql`, `src/application/invitations.rs`, `src/infrastructure/invitations.rs`, and `tests/onboarding.rs`.

- [ ] Add failing PostgreSQL cases for same-email wrong-subject attempts, wrong issuer, expired or revoked invitations, and two concurrent accepts. Verify a successful retry returns the same membership and two pending company invitations are independently selectable.
- [ ] Add email-mode invitation records alongside the legacy token rows. Store role, company ID, normalized email, provider identity binding, expiry, revocation and claim metadata, and delivery status. Keep claims associated with their accepting user and membership. Preserve legacy rows and token redemption.
- [ ] Define `list_matching_invitations(identity: &VerifiedIdentity)` and `accept_email_invitation(invitation_id: Uuid, identity: &VerifiedIdentity)` as application use cases through the invitation repository. Validate company and account state, lock the invitation, and write the claim, membership, and grant together. Preserve revoked memberships.
- [ ] Run the onboarding and legacy access tests against PostgreSQL. Confirm database permission checks and role grants survive retries.

## Task 2 — Provision identity and deliver invitations

**Files:** `src/application/onboarding.rs`, `src/infrastructure/keycloak_admin.rs`, `src/infrastructure/invitation_mail.rs`, `src/infrastructure/config.rs`, `compose.yaml`, `.env.example`, and `tests/onboarding_delivery.rs`.

- [ ] Add failing port-level tests for a new account, an existing verified account, an unverified or disabled existing user, a duplicate provider match, and failures after provider creation and after binding an identity.
- [ ] Define application ports for provider lookup and provisioning, setup delivery, and existing-account mail. Create the pending invitation first. Claim one delivery attempt at a time with an expiring database lease. Record attempt results without retaining provider credentials or full response bodies.
- [ ] Configure a backend-only Keycloak service account and enforce unique realm email addresses. Resolve exact normalized matches. Create new users without credentials. Reconcile concurrent creation with a fresh lookup, and record app-provisioned identity ownership using trusted provider metadata so retries distinguish unfinished onboarding from pre-existing accounts. Verify the OIDC subject mapping against the realm user ID.
- [ ] Send a branded Keycloak action email for newly provisioned accounts that still need verification and password setup. Send existing verified accounts an app invitation notice linking to the fixed acceptance entry point. Never trigger a password update for a pre-existing account. Store the provider binding before delivery. Revocation prevents application access even if an outstanding provider action link remains usable.
- [ ] Verify both mail paths with a local mail sink. Verify retry uses the same provider identity, and that expired or revoked invitations cannot grant access after setup.

## Task 3 — HTTP endpoints and onboarding sessions

**Files:** `src/presentation/http/users.rs`, `src/presentation/http/session.rs`, `src/infrastructure/sessions.rs`, `src/presentation/http/mod.rs`, `openapi.json`, and `tests/http.rs`.

- [ ] Add failing tests for unauthorized invitation administration, cross-company invitation edits, wrong-origin accept requests, and an onboarding cookie used against an ordinary authenticated API route.
- [ ] Expose company-scoped invitation list, create, resend, and revoke operations. Expose an invitee-scoped list and accept operation. DTOs expose status and dates, with provider IDs and credentials kept internal.
- [ ] Route verified first-time users with matching invitations to the acceptance flow with a short-lived browser-bound cookie. Existing sessions may list matching invitations through the same explicit acceptance entry. Rotate to the ordinary session after acceptance and preserve remaining invitations in the invitee flow. Keep user-supplied redirects out of provider requests.
- [ ] Verify legacy token sign-in and the isolation and origin checks. Regenerate OpenAPI and TypeScript contracts.

## Task 4 — Branded pages and Vue workflows

**Files:** `dev/keycloak/`, `compose.yaml`, `web/src/App.vue`, `web/src/organization/UsersPage.vue`, `web/src/api/schema.d.ts`, and `docs/HANDOFF.md`.

- [ ] Add the Keycloak login and email theme, branded hostname configuration, and fixed allowed redirect origins. Apply the theme to the existing development realm as part of documented setup while preserving its users.
- [ ] Replace new token issuance in Users and access with the email invitation form, status list, resend, and revoke controls. Keep the legacy invitee entry available for outstanding tokens.
- [ ] Add the invitee acceptance screen with company and role labels and an explicit action for each invitation. Handle expired or revoked invites and allow returning to regular sign-in.
- [ ] Run formatting, Clippy, the full PostgreSQL suite, and the Vue build. Complete a Chrome walkthrough from captured email to branded password setup and company access. Repeat for an existing account, an expired invite, and two invitations for different companies. Update the handoff with deployment settings and local testing steps.
