# Goals and Scheduling Implementation Plan

> **For agentic workers:** Use superpowers:executing-plans or superpowers:subagent-driven-development to implement the milestones in order. Run each verification before moving on.

**Goal:** Deliver company-scoped goals with measurable results, alignment, durable progress summaries, approvals, and recurring occurrences.

**Architecture:** Rust application use cases own writes and permissions. PostgreSQL stores approved goal versions, proposed changes, progress summaries, and durable job records. A separate Rust worker processes scheduled work using the same use cases as the API. Vue uses generated OpenAPI types for the goal and approval screens.

**Tech stack:** Axum, SQLx 0.9, PostgreSQL, River Core, Rust, Vue 3, TypeScript, and the existing OpenAPI client. Use fixed-precision decimal arithmetic for measurements and progress.

**Spec:** [Goals and progress design](../specs/2026-11-23-goals-and-progress-design.md).

## Global constraints

- One accountable employee owner per goal. Employees can create any goal type if they own it. Scoped admins can assign other eligible owners. Measured results can have a separate progress updater.
- One alignment per child, directed to a higher goal in the same company, either directly or through one rollup key result. The child period must fit within the parent period. Team is a classification.
- Use inclusive goal dates in the company time zone. A timely progress update may finish approval after the goal ends.
- Rollups use equal weighting and approved values only. Lists and details read stored summaries. Details expose one level at a time and paginate contributors.
- New occurrences use the current Create goal policy. Create them one calendar day before the period starts. Catch up open and upcoming periods after downtime and record ended periods as skipped.
- Keep KPI creation and performance reviews outside this implementation.
- Git metadata is unavailable in this workspace. Commit steps apply when working in a writable Git checkout.

## Review focus

- A delegate from another branch gets only the measured result they can update. Approval follows the owner's branch, and private Individual goal details stay scoped.
- Concurrent contributions and moves update both affected ancestor paths without lost writes or double counting.
- Two approvals for overlapping edits respect the approved version and do not overwrite a newer version.
- Duplicate worker runs, month-end dates, leap years, and downtime do not create duplicate occurrence records or silently drift the date anchor.
- A pending or missing recurring parent cannot leave a child linked to an expired or rejected goal.

## Milestone 1 — Goals, key results, and stored progress

**Files:** `migrations/0010_goals.sql`, `src/domain/goals.rs`, `src/application/goals.rs`, `src/infrastructure/goals.rs`, `tests/goal_progress.rs`, and `tests/goals.rs`.

- [ ] Write failing domain cases for 10 → 4 with current 6 yielding 66.67%, 75 → 90 with current 85 yielding 66.67%, negative and above-target contributions, mismatched direction, equal baseline and target, invalid rating scale and currency, boolean completion, and on-or-before/on-or-after dates. Write the 80/50/20 rollup example and an aligned-child key result whose own contributors average 50%. Assert the parent counts that key result once.
- [ ] Run `cargo test --offline --test goal_progress` and verify the new cases fail before implementation.
- [ ] Implement `measure_progress(definition: &Measurement, current: &MeasureValue) -> Result<Progress, GoalError>` and `equal_progress(contributors: &[Progress]) -> Option<Progress>`. Keep currency and rating information in the measurement definition. Use one recognized ISO 4217 currency per measured result and keep the accepted actual value.
- [ ] Add tenant-owned goals, versions, results, progress updates, delegation, and summaries. Enforce tenant-safe references and one alignment target in the schema. Validate type order, period containment, target kind, and edit and update rights in the use cases. Store the approved version separately from pending changes.
- [ ] Write PostgreSQL tests for same-company cross-owner alignment, foreign-target rejection, private read and delegate scope, future children, and concurrent moves or updates with hundreds of children. Assert date transitions and late-approved progress separately.
- [ ] Add a transactional approved-change interface accepting a tenant, expected approved version, and typed create/edit/progress payload. Take a stable per-company transaction lock for goal mutations and recompute affected summaries bottom-up after applying the change. Refresh both ancestor paths for moves. Persist progress and contributor counts with the approved change.
- [ ] Run the domain and PostgreSQL tests. Verify the Company goal detail query is paginated and reads only immediate summaries, even when hundreds of descendants exist.

## Milestone 2 — Shared approval execution and workflow settings

**Files:** `migrations/0011_goal_approvals.sql`, `src/application/settings.rs`, `src/infrastructure/settings.rs`, `src/application/approvals.rs`, `src/infrastructure/approvals.rs`, `src/presentation/http/settings.rs`, and `tests/goal_approvals.rs`.

- [ ] Add failing PostgreSQL cases for disabled policy with saved stages, inheritance and overrides, owner-branch routing for a delegate, owner-to-manager fallback, empty stages after self-exclusion, validation of sequential and parallel stages, and two approval decisions that race.
- [ ] Generalize the existing policy records using a typed workflow discriminator. Preserve KPI settings and add independent Create goal, Edit goal, and Update goal progress switches. A disabled policy retains its configuration. Resolve the owner and branch at submission and persist the resolved stage and approver snapshot.
- [ ] Add a per-policy approval order setting and snapshot it on submission. Keep existing policies and pending requests sequential. For sequential requests, enable and notify only the active stage. For parallel requests, enable all stages and notify all eligible approvers together. Test out-of-order decisions, stage completion rules, and notification deduplication. Enqueue notifications atomically with stage activation when delivery is implemented.
- [ ] Implement `submit_goal_change(actor, change) -> SubmissionOutcome` and `decide_request(actor, request_id, decision) -> DecisionOutcome`. Apply immediately when disabled. When enabled, stage decisions and proposed data belong to an approval request. Final approval checks the expected approved version and invokes Milestone 1's transactional approved-change operation. Make the write and final decision atomic. Reject leaves approved values intact and outdated approved versions require resubmission.
- [ ] Test authorization for viewing and deciding assigned requests, one decision per approver, stage advancement, action retries, and a progress update approved after its goal ends. Assert pending creation, edits, and updates leave existing summaries unchanged.
- [ ] Run the goal approval and existing workforce policy tests and verify the three switches act independently.

## Milestone 3 — Durable worker, period transitions, and recurrence

**Files:** `migrations/0012_goal_scheduling.sql`, `src/domain/goal_schedule.rs`, `src/application/goal_jobs.rs`, `src/infrastructure/goal_jobs.rs`, `src/bin/goal_worker.rs`, `tests/goal_schedule.rs`, and `tests/goal_worker.rs`.

- [ ] Write failing calendar tests for Custom, Daily, Monthly, Every 6 months, and Yearly. Include a January 31 anchor, leap-day anchor, inclusive custom duration, and H−1 across company time zones. Run `cargo test --offline --test goal_schedule` and confirm failure.
- [ ] Define `period_at(anchor, rule, index) -> GoalPeriod` and `generation_day(period) -> NaiveDate`. Compute month-based boundaries from the original anchor with clamping, not from the previous clamped start. Use company-local scheduling.
- [ ] Add tables for series templates and occurrence status. Enforce a unique series and occurrence start date. Use the River adapter in `src/infrastructure/jobs.rs` to enqueue in the same SQLx transaction as saving series state. Configure bounded workers and retries. Use a synthetic actor authorized only to generate the registered occurrence.
- [ ] Implement a worker tick that creates upcoming occurrences on H−1, catches up open periods, and records ended periods as skipped. Use the current Create goal policy at generation. Resolve aligned parent occurrences and their corresponding rollup result through stable template identifiers. Retry dependencies and expose blocked reasons without advancing an unresolved occurrence as successful.
- [ ] Add River date-boundary jobs that refresh affected summaries. Reconcile overdue occurrences and missing boundary work from domain tables on startup and periodically, including worker restarts and several missed transitions. Add a tenant-scoped rebuild operation and compare its output against incremental summaries.
- [ ] Verify two workers claiming the same series, retries after rollback, changed owner branch or policy, stopped series, and an H−1 child whose matching parent generates later. Confirm series edits only affect future occurrences.

## Milestone 4 — API and Vue workflows

**Files:** `src/presentation/http/goals.rs`, `src/presentation/http/approvals.rs`, `src/presentation/http/settings.rs`, `src/presentation/http/mod.rs`, `openapi.json`, `web/src/goals/`, `web/src/CompanyWorkspace.vue`, `web/src/organization/SettingsPage.vue`, and `docs/HANDOFF.md`.

- [ ] Register tenant-scoped list, detail, create, edit, progress, series, and approval endpoints. Separate HTTP DTOs from commands and domain types. Test foreign IDs, wrong-origin writes, private contributor redaction, and one-level pagination.
- [ ] Add Goals navigation, goal list and detail, period and recurrence form with date preview, measured and rollup result editors, owner and updater pickers, and approval inbox and detail. Extend Settings for the three independent switches, owner routing, and approval order.
- [ ] Export the OpenAPI contract and run `npm --prefix web run generate:api`. Verify authorized roles see their actions and that expired, blocked, scheduled, pending, active, and ended states have distinct UI feedback.
- [ ] Run `cargo fmt --check`, `cargo clippy --offline --all-targets -- -D warnings`, all Rust tests against PostgreSQL, and `npm --prefix web run build`. Test the browser flow with disposable tenants and a controlled clock. Cover delegated progress approval that changes a Company rollup, an H−1 generated repeat, and a Company detail that does not fetch all descendants.
- [ ] Document starting the worker beside the API, job inspection and retries, and the verification commands. Update the project handoff.
