# Review Cycle Design and Implementation Plan

**Goal.** Let a company run multiple employee review periods in one cycle, assign published questionnaires to several reviewers, collect submissions in parallel or in order, and release each employee's results. Each period can be created once or scheduled to repeat.

**Architecture.** Keep scheduling, stage readiness, submission, and release rules in the Rust domain and application layers. Use repository ports for PostgreSQL transactions, Axum request and response DTOs, and the generated client in Vue and Vuetify. Reuse published review template versions and existing work assignments for direct-manager resolution.

## Cycle and period setup

A **cycle** is a container such as Annual Reviews. A **period** is a review round such as Midyear 2027. The period stores both the dates being evaluated and submission dates for each stage. For example, a review can evaluate January through June while collecting responses in July.

The cycle stores its name and an optional default employee roster. Configure reviewer roles and template versions in the period editor, where they can be copied into another draft or pinned at launch. When admins create a period, they can seed its roster from the cycle, add or exclude employees, and override templates and scheduling. Admins can copy a period's setup as a new draft. A cycle may have a mix of standalone and recurring periods.

## Period editor and role settings

Replace the four bare template pickers with one expandable card each for **Self**, **Manager**, **Peer**, and **Assigned Evaluator**. A card has an **Enable** switch. Disabled roles produce no assignments or score contribution. Each enabled role configures:

- A published template version, with form preview. Multiple roles may use the same template.
- Reviewer assignment rules and exceptions, including direct manager overrides and named peer or evaluator lists.
- A submission window and, in ordered mode, a submission stage.
- A goal mode of **Off**, **Show as context**, or **Include in score**.
- A final-score contribution of **Feedback only** or a positive percentage when combined scoring is enabled.

Keep parallel and ordered modes. Parallel tasks open independently on their role's dates. A stage in ordered mode defines prerequisites, and each role still has a submission window. Migrate existing shared stage dates into defaults for each role and retain their role-to-template selections. Existing drafts and repeat series default to goals off and combined scoring off.

### Peer selection

**Direct assignment** lets an authorized admin or manager select peers per employee. **Employee nomination** adds a separate pre-launch phase. The employee nominates active colleagues within the company, subject to configured minimum and maximum counts. A manager or authorized admin approves or replaces nominations before a configured approval deadline. Preview shows missing, pending, declined, and approved nominations, with an exception workflow for employees without a manager. The roster of approved or directly assigned peers is frozen on launch. A peer cannot review themselves. Cross-branch peers can be selected within the company.

A nomination window has separate opening and closing dates and closes before the approval deadline, which is on or before the peer submission window opens. Only approved nominations count toward the required minimum. Launch preview highlights missing approvals and insufficient peers. Peer responses and identities stay private by default. Nomination requests and peer review invitations are distinct events. Approved peers receive a review task notification only when their role window and ordered stage permit them to respond.

### Goals within a review

Each goal-enabled role selects its source goal cycle. At launch, snapshot each employee's eligible closed individual goals from the goal cycles selected by their roles. Include the goal title, approved target, final progress, outcome, and linked goal ID. Show these snapshots only to roles configured to receive them. Preview shows eligible goals and goals still awaiting closeout. Start with goals off for all roles. Show goals as context where they inform judgment. For scoring, permit at most one role per period to use the shared goal results, so the same goal achievement contributes only once.

Use the mean of eligible goals' saved final progress as the goal score on the 0–100 scale. Keep the recorded closeout outcome visible as context. Exclude dropped goals and goals without numeric final progress from the scored goal set and explain those exclusions in preview. If a role scores goals, require a scored template and positive questionnaire and goal weights that sum to 100%. A missing eligible goal score leads to **Incomplete**, and absence is flagged at preview for an explicit admin decision. Keep goal evidence out of peer tasks unless the role is explicitly configured to see it.

### Overall period scoring

Combined scoring is optional. With it enabled, give each scored role a positive weight and require the sum to be 100%. Default Self and Peer to feedback only. Validate that a role with a positive weight has a scored template. When goals are scored, the remaining role configuration must give that role a positive overall weight so the intended goal share is visible. Use the existing scoring engine for each submitted questionnaire.

1. Average eligible completed reviewer submissions within each role on the 0–100 scale. Additional reviewers add evidence without changing the role's share. Drafts, waived tasks, and incomplete scores contribute no numeric value.
2. For the single role that scores goals, combine its questionnaire average and the goal score using its questionnaire and goal weights. For example, 80 questionnaire points and 100 goal points at 70% and 30% yield 86.
3. Combine role scores using the overall role weights. With Manager 86 at 60%, Peer 75 at 20%, and Evaluator 90 at 20%, the final score is **84.60**. The effective goal contribution in this example is **18%** of the overall score.
4. Apply the period's own final legend to the combined result. Keep each template's legend for its individual submissions. Use decimal arithmetic, round the published combined score to two decimals, and use that same rounded value for legend lookup.

A positively weighted role with no eligible score or a scored goal section without eligible goals makes the overall score **Incomplete**. Show which input is missing and retain configured weights. Release may share completed feedback with an explicit Incomplete result, subject to the period's release policy. Snapshot the role weights, questionnaire and goal contributions, scores, and final legend in the released result. Automatic redistribution and calibration are later policy decisions.

## Recurring periods

The period form has a **Repeat period** switch, off by default. With repetition on, the admin configures the first evaluation dates, repetition cadence, a name template, and how many days before the earliest configured activity the draft should be generated. If employee nominations are enabled, use the earlier of the nomination opening and the first submission opening. Start with monthly, quarterly, every six months, yearly, and an interval in days. Default generation is one day before that first activity in the company's time zone. A lead time can be increased to give an admin time to review assignments.

Use the existing goal-cycle calendar and name-token behavior after extracting the reusable date and name calculations into a shared domain module. Store nomination, approval, and submission windows as day offsets from the evaluation end date and apply those offsets to each occurrence. Use anchored calendar arithmetic so February and month-end schedules stay predictable. Show the next three period names, evaluation dates, stage windows, and draft generation dates. Examples include `Q{start_quarter} {start_year} Review` and `{start_month} {start_year} Check-in`.

Creating the schedule saves the first draft and the recurrence settings in one transaction. The scheduler creates later occurrences as **draft periods**, with a copy of the schedule's configuration and the cycle's current roster as the starting point. Admins confirm participation, goals, reviewer assignments, and templates before launch. A generated draft does not create reviewer tasks or send invitations. Automatic launch is a separate policy decision because a period can have missing reviewers or unavailable templates.

Each scheduled occurrence has a unique key of company, series, and evaluation start date. Serialize changes to the series row, claim due work with a row lock, and create the draft and advance the schedule in the same transaction. Process missed runs in bounded batches after a restart. A name conflict pauses the series and records a visible error. Pausing or editing a series affects future generation. Already generated periods remain editable as drafts. If a default template is archived or unavailable, surface that in the generated draft's launch checks.

## Reviewer assignment and submit order

| Role | Assignment rule |
|---|---|
| Self | One assignment to the employee being reviewed |
| Manager | One assignment to the direct manager effective on the period's launch date, with an explicit replacement option |
| Peer | One task for each selected colleague |
| Assigned Evaluator | One task for each named evaluator |

Each enabled role selects a published template version. Launch previews the enabled roles, approved reviewers, pinned templates, goal visibility, score weights, and missing score inputs together. The same template may be selected for multiple roles. Peer and evaluator assignments can cross branches within the company. Peer and evaluator tasks can be marked required or optional. An admin reviews missing or inactive participants and reviewers, template availability, and duplicate assignments before launch. Preview uses current records. Launch revalidates them and pins the exact version and reviewer ID for each task in a transaction. Later manager changes affect future periods.

Support **Parallel** and **In order** per period. In parallel mode, enabled roles have independent windows and no stage prerequisites. In order mode, each role belongs to an ordered stage. Reviewers in one stage work in parallel. A stage opens separately for each employee after its configured start date and after all required assignments in earlier stages have been submitted or explicitly waived. A waiver requires an audit reason. Optional assignments stay available through their own submission window even if a later stage opens. A due date that passed before prerequisites cleared appears as an admin exception. An admin can extend the window or waive the task. In this design, the window's close time blocks further submission.

Create a deduplicated notification event when each task first becomes available. Stage progression, reminders, and notifications use the company time zone and follow the opened assignment, so a blocked task does not notify the reviewer early. Reassigning an unfinished task preserves the audit record and never transfers another person's draft to the replacement reviewer.

## Submission and release

Each reviewer receives one task in **My Reviews**. The task shows the pinned questionnaire with its rating legend and evidence rules. Reviewers save private drafts, submit once under normal flow, and get prompt-level validation from the existing scoring engine. Store the submitted answers, category breakdown, and final legend together. Explicitly reopening an unreleased submission is an audited correction. Released results retain the submitted revision they refer to.

Order and access are separate. A later reviewer sees earlier submissions only when the period's sharing policy grants it. Default to private peer responses and identities, and explicit release per employee by an authorized company admin. A reviewer reads their own task. The employee sees the released result. Cycle operations and delivery records carry company scope checks. Separate managing a cycle from access to its sensitive results, including views where the admin is also the reviewee.

Use authorized goal snapshots and the pinned scoring configuration when building participant results. Release records the same combined score breakdown and legend shown in the preview, with an explicit state when scores are incomplete.

## Data and state

| Record | Responsibility |
|---|---|
| review_cycles | Company, name, roster and configuration defaults, administrative state |
| review_period_series | Anchored recurrence rule, name template, lead time, draft configuration, next occurrence, pause/error state |
| review_periods | Evaluation dates, cycle and optional series, launch and close metadata |
| review_period_stages and review_period_roles | Ordering, role windows, template versions, goal mode and source cycle, and weight settings pinned at launch |
| review_peer_nominations | Nominee, nominator, approval state, approver, timestamps, and audit reason |
| review_period_participants | Employee roster pinned on launch |
| review_assignments | Reviewee, reviewer, role, template version, required flag, state, and revision |
| review_submissions | Immutable submitted revision with answers and score |
| review_goal_snapshots and review_releases | Review context and the released result, including the role and goal breakdown and final legend |
| review_activity and notification outbox | Actor, transition, time, reason, and delivery deduplication |

Period states are Draft, Open, and Closed. A saved draft can enter a nomination window while review submission remains closed. Task state tracks assignment, draft, submission, waiver, or replacement. Availability is derived from dates and prerequisites. Release is tracked separately per participant. Use company-scoped foreign keys, unique task identities, optimistic revisions for drafts, and transactional launch and submission.

## Implementation order

**Next implementation step.** Continue from the verified Goals and Approvals checkpoints below. The audit below identified the remaining work. The final backend architecture acceptance audit is recorded below. Review Cycle verification passed with 56 Rust tests, an unchanged OpenAPI export, a regenerated typed client, and a successful Vue production build. An isolated browser run against the actual API and PostgreSQL verified ordered launch, private drafts, scoring, and per-employee release. The same run verified approved peer nomination, parallel launch, recurring draft generation, and ordered River delivery into local Mailpit. Browser sessions used test fixtures. The existing Q1 data was outside the test database.

1. **Configured roles and scoring policy.** Extend draft and recurrence configuration with enabled role cards, independent windows, goal modes, role weights, combined-score settings, and the period legend. Keep existing drafts and series readable. Verify weight totals, feedback-only roles, mixed template types, and the single goal-scoring role rule.
2. **Peer nominations and launch preview.** Add separate nomination and approval windows, admin overrides, direct assignment, and pre-launch validation. Update recurrence preview and lead-time calculation to include nominations. Verify nomination limits, company scope, approval timing, reviewer availability, published template versions, goal snapshot eligibility, and score warnings.
3. **Launch, reviewer tasks, and ordering.** Launch transactionally after revalidation, then add My Reviews, private draft saves, and audit-aware reassignment or waiver. Verify idempotent launch, stage advancement per employee, and notification deduplication.
4. **Scoring and release.** Add per-role averaging, weighted goal scoring, and the period legend. Verify a different peer count does not change the configured peer weight, the 84.60 example, missing and waived inputs, and historical result stability after configuration changes. Add explicit release and employee result access.
5. **End-to-end verification.** Run Rust and PostgreSQL tests, regenerate the typed client, build the frontend, and verify one-time and recurring periods with direct assignments, approved nominations, parallel and ordered tasks, and explicit release in the browser.

## Backend-wide modular monolith refactor

Review Cycle verification is complete. When the backend refactor resumes, apply modular monolith boundaries, SOLID, Clean Architecture, and DTOs together, one workflow at a time.

- **Baseline.** Record the Rust and PostgreSQL test results and the OpenAPI snapshot. Map the existing business capabilities, dependencies, and boundary exceptions. Identify which module owns each rule and database operation before moving code.
- **Modular monolith.** Organize the Rust backend around business capabilities with explicit public interfaces and private internals. The API and separate Rust worker share these modules and use the existing PostgreSQL database. Modules call each other through application interfaces in the same process. Each module owns writes to its data, and workflows that need atomic updates keep their transaction guarantees.
- **Clean Architecture and SOLID.** Keep business rules in domain and application code. Give each module focused use cases and ports. Put PostgreSQL, Axum, River, and SMTP integration behind those boundaries, with concrete dependencies assembled at the API or worker entry point.
- **DTOs.** Define explicit HTTP request and response types and map them to application inputs and outputs at the HTTP boundary. Keep persistence records inside their adapters and use explicit application types for data exchanged between modules. Verify the generated Vue client against the OpenAPI snapshot.
- **First workflow.** Start with goal progress approval. Goals owns progress validation and the application of approved changes. Approvals owns policy resolution, approver order, and decisions. Verify progress submission, branch policy overrides, and completion before moving to the remaining Goals and Approvals workflows.
- **Remaining rollout.** Apply the same approach to Review Cycles, workforce, settings, access, onboarding, jobs, and reporting. Preserve public API contracts, database schema, and behavior by default. Document intentional changes. Run regression tests and compare OpenAPI after each slice before proceeding.

## Backend architecture audit

This is a source audit of the Rust backend across its entry points, domain and application modules, HTTP handlers, PostgreSQL and external adapters, migrations, and regression tests. The Vue goal measurement consumers were checked where they depend on backend contracts. The most recent verified baseline is 56 Rust tests, a matching OpenAPI export, and a passing Vue build from Review Cycle verification.

| Area | What exists today | Refactor boundary |
| --- | --- | --- |
| Composition and API | `main.rs` assembles API dependencies, and `bin/review_worker.rs` starts the worker separately. `presentation/http/session.rs` combines session endpoints, company access, route registration, and the shared `AuthState`. Several handlers call `state.access` directly. | Compose focused module dependencies at the entry points. Keep shared request authentication in HTTP and expose module use cases to handlers. |
| Access, users, and company provisioning | `application/access.rs` uses a domain access policy and focused ports. `PostgresAccess` implements ports across most business areas. The employee and company-local date lookup has moved from Goals to Access and is used by Goals, Approvals, Reporting, and Reviews. | Place company, employee, and date context behind Access. Let each module own its persistence adapter, sharing the connection pool and transaction facilities as needed. |
| Workforce and Settings | Branches, employees, and organizational structure have repository ports. Branches, Settings, Users, Goals, and Approvals share the company write lock through `infrastructure/postgres_transactions.rs`. Settings also defines approval workflow configuration used by Approvals. | Keep workforce records and effective assignments with Workforce. Locate the tenant write lock with shared PostgreSQL transaction support. Clarify who writes workflow policy and how Approvals reads it. Preserve lock order and coordination. |
| Goals and Approvals | Goals already owns measurement rules in Rust. Goals has separate application interfaces for reads and writes, backed by the existing PostgreSQL adapter. `infrastructure/approvals.rs` resolves policy and reviewers, stores requests, and directly invokes Goals persistence helpers. Pending progress is validated by applying it in a savepoint and rolling back. Final approval invokes the same write path in the approval transaction. | Give the shared transaction an explicit application boundary. Goals owns measurement validation and progress writes. Approvals owns policy selection, approver snapshots, stage transitions, and decisions. Keep application of approved changes and the final decision atomic. |
| Review templates and cycles | Templates, recurrence, reviewer setup, tasks, and release already use focused ports. Reviewer preview and launch now read Goals and closeout data through a Goals-owned PostgreSQL projection. Task and release adapters coordinate with a shared period lock. | Define an eligible-goals read contract owned by Goals and consume it from Reviews while keeping launch snapshots consistent. Keep template versioning, stage availability, and release snapshots inside Reviews. |
| Identity and onboarding | `application/onboarding.rs` already separates account provider, mail, and repository ports. Keycloak, OIDC, SMTP, invitation storage, and sessions live in adapters. Composition currently shares the onboarding SMTP configuration with review email. | Retain the onboarding ports and keep identity, membership, and outbound mail responsibilities explicit. Keep SMTP configuration and transport reusable across features. |
| Jobs and notification delivery | The worker runs recurrence and connects the review outbox to River. `bin/review_worker.rs` orchestrates goal and review recurrence plus review availability scanning. `review_notifications.rs` owns PostgreSQL dispatch and SMTP delivery. | Move orchestration to the worker composition layer. Each feature provides its scheduled use cases. Keep retry policy, outbox delivery markers, deduplication, and graceful shutdown behavior. |
| Goal reporting and contracts | Reports and workbook generation use Goals measurement types. Reporting SQL reads goal data and shares access helpers. Review and goal HTTP modules define DTOs, though some derive schema from separate mirror types or serialize application/domain values behind explicit schema overrides. | Keep a read-oriented reporting boundary with authorized projections. Keep workbook formatting in its adapter. Compare actual wire payloads and generated OpenAPI at each DTO change, including tagged variants and legacy records. |

### Measurement extensibility

- `src/domain/goals.rs` holds the model and calculations in `NumericKind`, `Measurement`, and `MeasureValue`. It covers value compatibility, accumulation rules, currency, direction, and normalized progress. Exhaustive Rust enums make type-specific changes visible at compile time.
- A new measurement reaches explicit HTTP mappings in `src/presentation/http/goals.rs`, stored version and progress JSON, goal workbook rendering, and the Vue goal measurement editor, progress form, detail, and request descriptions. `0019_aligned_goal_progress.sql` aggregates persisted progress and handles standalone or aligned goals. Preserve this rollup behavior and historical JSON compatibility.
- Make a future measurement addition the acceptance example for this Goals work. Its rules should be implementable in Goals, with deliberate updates to serialization, presentation, and reporting. Approval policy selection, approver resolution, and stage transitions should remain independent of the measurement type. Avoid adding a measurement solely to prove the architecture.
- Add focused coverage when the first new type arrives for validation, progress calculation, draft and approved updates, historical decoding, OpenAPI, and exports as applicable.

### First implementation slice

Trace `submit_goal_progress_batch` from HTTP through the application port, PostgreSQL policy resolution, savepoint validation, and final decision. Extract the progress validation and write interface from the broad Goals boundary while preserving existing transactions and company scoping. Compare behavior for direct updates, branch-policy bypass, delegated progress, ordered and parallel approval, effective dates, retry or duplicate decisions, and rollups. Use the existing `tests/goals.rs`, `tests/goal_progress.rs`, and HTTP contract tests as the first regression gates. Introduce module interfaces before broad directory moves so each change stays independently testable.

### Refactor checkpoint

Goals now exposes a focused internal PostgreSQL interface for preparing effective dates, validating a proposed batch in a savepoint, and applying direct or approved progress. Approvals still selects the policy and commits the request or final decision together with any progress changes. All 25 Goals, measurement, and HTTP contract tests passed. The generated OpenAPI document matches the baseline.

Goal progress submission now uses focused application ports. The use case validates incoming batches and chooses direct application or an approval request based on the effective policy. The PostgreSQL adapter owns the tenant lock, the transaction, savepoint validation, and the commit. All 25 targeted tests passed again and OpenAPI matched. Approval stage selection, vote evaluation, and advancement now live in the domain. The PostgreSQL adapter persists each decision, updates stage state, enqueues notifications, and applies approved goal changes in the same transaction. The 25 targeted regression tests and 6 library tests passed, including 3 new domain tests. OpenAPI matched. Approval decision coordination now lives in the application layer through a focused transaction interface. The PostgreSQL adapter records votes, advances and notifies stages, and finalizes the approved goal write in the same transaction. A regression check confirms a stale goal write rolls back the vote and stage change. All 31 targeted and library tests passed, and OpenAPI matched. Access now owns the company employee and business-date lookup used by Goals, Approvals, Reporting, and Reviews. The query still checks the active company, user, and membership and resolves today in the company time zone. All 59 Rust tests passed and OpenAPI matched. The company write lock now lives in shared PostgreSQL transaction support. All callers still acquire the same lock at the same point in their transactions. The 25 targeted tests passed and OpenAPI matched. Goals now exposes separate read and write repository interfaces to the HTTP and application layers. Both use the same PostgreSQL adapter, and queries, authorization, filters, pagination, and OpenAPI are unchanged. All 31 library and targeted tests passed. Goals now provides eligibility counts and snapshot source rows to Reviews through a focused PostgreSQL interface. Reviews still writes the snapshot inside its launch transaction. The 28 relevant tests passed, including a focused rerun that covers closed, dropped, and open goal snapshots. OpenAPI matched. Settings now provides the effective policy used by Goals approval workflows. A disabled branch override still masks an enabled company default. Approvals continues to resolve approvers and create the request in the same transaction. All 31 targeted and library tests passed and OpenAPI matched. Goal approval HTTP handlers now use separate application interfaces for request listing, goal proposals, progress submissions, and decisions. DTOs and OpenAPI matched, and all 31 targeted and library tests passed. The worker entry point now coordinates goal recurrence, review recurrence, and availability scanning. Timing, batch sizes, and shutdown handling stayed in place. All 24 targeted tests passed and OpenAPI matched. Goal reporting now exposes one application read interface with explicit page and export options. Both use the same PostgreSQL authorization, filters, and aggregates. All 25 targeted and library tests passed and OpenAPI matched. The application now coordinates workbook exports through report-read and workbook-rendering interfaces. The XLSX adapter owns blocking rendering, and HTTP still sets download headers. All 25 targeted and library tests passed and OpenAPI matched. Branch, employee, and organization HTTP handlers now use their focused Workforce application interfaces. All 13 targeted tests passed and OpenAPI matched. Branch reads and writes now use separate application interfaces. Employee and organization directories use the branch reader. All 13 targeted tests passed and OpenAPI matched. Employee directory reads now use a separate application interface from employee and assignment writes. All 13 targeted tests passed and OpenAPI matched. Organization directory reads now use a separate application interface from organizational record writes. All 13 targeted tests passed and OpenAPI matched. Settings HTTP handlers now use separate read and write application interfaces. All 24 targeted tests passed with one build job and OpenAPI matched. Membership listing and access updates now use separate application interfaces. All 13 targeted tests passed and OpenAPI matched. Onboarding HTTP handlers now use application interfaces for invitations, account provisioning, and mail delivery. All 12 targeted tests passed and OpenAPI matched. Session and company access handlers now use focused application interfaces for session persistence, verified identity lookup, invitation redemption, and company reads. All 16 targeted tests passed and OpenAPI matched. Recurring goal-cycle and review-template handlers now use application interfaces. Goal-cycle series expose an application summary while persistence fields stay in the adapter. The concrete PostgreSQL adapter is private to HTTP state. All 36 targeted and library tests passed and OpenAPI matched. HTTP dependency assembly now lives in its own state module. All 59 Rust tests passed, the authenticated router startup check passed, and OpenAPI matched. A follow-up fixed template scoring defaults and clarified indicator validation, verified by nine template tests and the Vue build. Authenticated route registration now lives in its own router module. All 61 Rust tests passed, the live router smoke check verified login, callback, logout and protected routes, and OpenAPI matched. Next, audit the remaining module dependencies against the refactor acceptance criteria.

### Acceptance audit after the boundary refactor

The full Rust and PostgreSQL test run passed with 61 tests. The local binary's OpenAPI export matches `openapi.json`, regenerating the Vue client types matches the workspace schema, and the Vue production build succeeds.

| Criterion | Verified | Remaining gap |
| --- | --- | --- |
| Modular monolith | API and worker run as separate processes, share the same business code and PostgreSQL database, and coordinate recurring work from the worker entry point. | At that checkpoint, infrastructure still implemented 31 repository interfaces on `PostgresAccess`. Module boundaries are clearer at call sites, with some shared persistence helpers and error types. Goals and Approvals now have dedicated adapters. Apply the same separation to other capabilities where it removes a concrete dependency. |
| Clean Architecture | A source check found no Axum, SQLx, River, presentation, or infrastructure references in the application or domain layers. HTTP dependencies and route assembly sit outside session handlers. | Some rule ownership still crosses business areas. Goal-edit normalization and validation now live in Goals. Approvals invokes the Goals validator before policy selection. Goal persistence shared across workflows still needs a focused adapter boundary. |
| SOLID | Read and write interfaces are separated where callers have different needs. Goal submission and approval decisions use focused transaction interfaces. | Keep measurement-specific changes in Goals. Move validation ownership first, then use a concrete measurement feature to check the boundaries. |
| DTOs | The OpenAPI export and generated TypeScript agree. Goal measurement input and output use explicit conversions. | Review payloads still use some schema mirrors over domain types. Add wire-format regression coverage before replacing those mirrors so future domain changes preserve existing serialized payloads. |

#### Duration walkthrough

This audit treats Duration as a proposed numeric measurement with a unit and a numeric baseline, target, and actual. Its unit semantics and accumulation rules still need a feature decision.

- Goals would add the unit and value rules alongside `NumericKind`, then test validation, direction, and normalized progress. Goal creation and edit should call the same Goals-owned rules. Approval routing and stage decisions need no new Duration branch.
- HTTP would add the tagged DTO variant and mappings in both directions. PostgreSQL stores measurement definitions and progress values as JSON. The numeric rollup consumes normalized progress, so this proposed representation should require no schema change if it retains existing record shapes and semantics. A compatibility test must prove historical records still decode.
- Vue would add unit selection and display in goal creation, detail, request summaries, and progress entry. XLSX would format and label the unit.
- Goal detail, list, and reporting currently identify Boolean and Date as binary in separate Rust and SQL paths. A numeric Duration variant would use the existing numeric pace behavior. A future binary measurement would require changes in all three places unless measurement behavior is carried through a shared Goals projection.

Goal-edit normalization and validation moved into Goals with the same validation order, error mapping, request payloads, and transaction. All 31 library and targeted tests passed and OpenAPI matched.

Goals reads and writes now use a dedicated `PostgresGoals` adapter backed by the existing pool. Approval transactions still use the same transaction-scoped Goals operations. All 34 targeted and library tests passed and OpenAPI matched.

Approvals now has a dedicated `PostgresApprovals` adapter backed by the existing pool. The tenant lock, notifications, and atomic decision and goal writes stayed in place. All 31 targeted and library tests passed and OpenAPI matched.

Four new wire-format tests cover tagged task answers and corrections, decimal strings and nullable fields, and legacy review-template and period payloads. All 26 targeted and library tests passed and OpenAPI matched.

Review answers now convert explicitly at the HTTP boundary for task submissions, template previews, and released feedback. The wire tests cover tags, defaults, decimal strings, and nullable evidence through the conversion. All 26 targeted and library tests passed and OpenAPI matched byte for byte.

**Score-band checkpoint.** Task scores, template preview scores, and release scores and legends use explicit HTTP score-band DTOs.

**Rating-level checkpoint.** Rating-scale list, create, and update now use explicit DTOs. Round-trip coverage verifies decimal strings, absent scores, and both legacy and hex colors. All 27 targeted and library tests passed, and OpenAPI matched byte for byte.

**Template checkpoint.** Nested review-template definitions and all seven question types now map through explicit HTTP DTOs for template management, previews, review tasks, and releases. All 28 targeted and library tests passed, and OpenAPI matched byte for byte.

**Period checkpoint.** Review-period configuration and recurrence now use explicit HTTP DTOs. Round-trip tests cover nullable legacy defaults, decimal weights and thresholds, peer nomination, and repeat settings. All 29 targeted and library tests passed, and OpenAPI matched byte for byte.

Review-cycle draft creation, updates, and list responses now map default employee assignments through explicit HTTP DTOs. Round-trip coverage verifies empty and ordered employee lists and revision values. All 30 targeted and library tests passed, and OpenAPI matched byte for byte.

Reviewer roles and review purposes now use explicit HTTP enums wherever the API declares these enum schemas. Round-trip tests verify all eight wire values. All 31 targeted and library tests passed, and OpenAPI matched byte for byte.

Review templates and rating scales now use a dedicated PostgreSQL adapter backed by the existing pool. Integration coverage verified tenant and role restrictions, concurrent publishing, and version history. All 31 targeted and library tests passed, and OpenAPI matched byte for byte.

Review-cycle and period drafts now use a dedicated PostgreSQL adapter backed by the existing pool. Integration tests covered tenant isolation, revision conflicts, period reference validation, recurrence, and launch. All 31 targeted and library tests passed, and OpenAPI matched byte for byte.

Recurring review periods now use a dedicated PostgreSQL adapter in both the API and the worker. Concurrent generation coverage verified that one due occurrence creates one draft. The worker target compiled, all 31 targeted and library tests passed, and OpenAPI matched byte for byte.

Reviewer setup and review task persistence now use dedicated PostgreSQL adapters, including the launch transaction in the review task repository. Integration coverage verified authorization, nominations, concurrent launch retries, and task workflows. All 31 targeted and library tests passed, the worker compiled, and OpenAPI matched byte for byte.

Review-result previews and releases now use a dedicated PostgreSQL adapter. Integration coverage verified tenant and reviewee authorization, concurrent release retries, and released snapshot stability. All 31 targeted and library tests passed, the worker compiled, and OpenAPI matched byte for byte.

Recurring goal cycles now use a dedicated PostgreSQL adapter in the API and worker. Integration coverage verified tenant-scoped listing and updates, employee access restrictions, single generation under concurrent workers, and pausing on name conflicts. All 34 targeted and library tests passed, the worker compiled, and OpenAPI matched byte for byte.

Goal report pages and XLSX exports now read through a dedicated PostgreSQL adapter. Integration coverage verified filters, pagination, tenant visibility, and notes. Workbook tests covered filtered and empty exports. All 34 targeted and library tests passed, and OpenAPI matched byte for byte.

Branch reads and writes now use a dedicated PostgreSQL adapter. Employee and organization directories reuse the branch lookup. All 20 targeted and library tests passed, including tenant scope, hierarchy updates, and workforce history. OpenAPI matched byte for byte.

Employee directory reads, employee writes, and assignment changes now use a dedicated PostgreSQL adapter. All 20 targeted and library tests passed, including branch-scoped visibility after transfers and assignment history. OpenAPI matched byte for byte.

Organization units, jobs, and positions now use a dedicated PostgreSQL adapter. All 20 targeted and library tests passed, including branch visibility and hierarchy cycle validation. OpenAPI matched byte for byte.

Company settings now use a dedicated PostgreSQL adapter. All 35 targeted and library tests passed, covering approval policies, branch overrides, goal categories, and progress-date permissions. OpenAPI matched byte for byte.

Membership reads and writes now use a dedicated PostgreSQL adapter. All 23 targeted and library tests passed, covering employee links, role grants, and last-admin protection. OpenAPI matched byte for byte.

Legacy token redemption and email invitation matching and acceptance now use a dedicated PostgreSQL adapter. All 27 targeted and library tests passed, and OpenAPI matched byte for byte.

Onboarding now uses a dedicated PostgreSQL adapter for invitation creation, identity binding, and delivery attempts. All 27 targeted and library tests passed, including retry coverage with test doubles for identity and email. OpenAPI matched byte for byte.

The provisioning CLI now uses a dedicated PostgreSQL adapter. Integration tests verified atomic company and administrator invitation creation, rollback on invalid invitations, and single-use redemption. All 26 targeted and library tests passed, the CLI compiled, and OpenAPI matched byte for byte.

The access audit found three remaining ports on `PostgresAccess` for membership lookup, company listing, and verified sign-in identity. Session storage uses its own adapter, as do invitations, onboarding, and provisioning. A source scan found no infrastructure or web framework dependencies in the application and domain layers. The full Rust suite passed with 70 tests. OpenAPI and the regenerated TypeScript client matched byte for byte, and the Vue production build passed.

Employees, memberships, settings, and organization use the shared application CompanyDataError. OrganizationError remains available as a compatibility alias. PostgreSQL constraint handling and HTTP status mappings were preserved. All 70 Rust tests passed and OpenAPI matched byte for byte.

Shared review errors, authorization, and HTTP response mapping now live outside the template module. TemplateError and the existing authorization export remain available for compatibility. All 32 targeted and library tests passed, including status and field-message coverage, and OpenAPI matched byte for byte.

### Final backend architecture acceptance audit

| Area | Verified | Remaining gap |
| --- | --- | --- |
| Modular monolith | The API and worker have separate entry points and share one PostgreSQL database. Workforce, Goals, Approvals, Reviews, Settings, Onboarding, and Provisioning have focused adapters. `PostgresAccess` implements membership lookup, company listing, and verified identity lookup. | Approvals and Reviews use Goals-owned PostgreSQL helpers inside shared transactions. Revisit these interfaces if the workflows need independent adapters, while preserving atomicity and consistent snapshots. |
| Clean Architecture and SOLID | A source scan found no Axum, SQLx, River, infrastructure, or presentation dependencies in Application or Domain. HTTP routes depend on focused application ports. The worker composes the scheduled adapters. | The measurement extension walkthrough remains a design check. Validate it when the next measurement type is requested. |
| DTOs | Goal measurements and review payloads use explicit HTTP mappings. Wire tests cover legacy fields, nullable values, and decimal strings. Generated OpenAPI and TypeScript files match byte for byte. | Some DTO fields reuse validated value types, such as review legend colors. Keep wire coverage when those types evolve. |

All 71 Rust tests passed against PostgreSQL where required. The Vue type check and production build passed. The final audit used automated checks and did not repeat the earlier browser verification.

## Research references

- [15Five manual review cycle setup](https://success.15five.com/hc/en-us/articles/50988386905883-Create-and-launch-a-manual-review-cycle)
- [SAP SuccessFactors reviewer-group weighting](https://help.sap.com/docs/successfactors-performance-and-goals/implementing-and-managing-360-reviews/overall-rating-calculation)
- [Lattice weighted goal scoring](https://lattice.com/blog/september-2026-product-updates)
- [15Five peer nominations](https://success.15five.com/hc/en-us/articles/50988764951451-Nominate-peers-for-your-performance-review)
- [Culture Amp cycle management and release](https://support.cultureamp.com/en/articles/10422848-admin-guide-tracking-and-managing-a-performance-review-cycle)
- [Lattice review progress states](https://lattice.zendesk.com/hc/en-us/articles/20651155030167-Status-Definitions-for-Review-Progress)
- [Dynamics 365 performance reviews and measurement snapshots](https://learn.microsoft.com/en-us/dynamics365/human-resources/hr-develop-performance-management-overview)
