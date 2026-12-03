# Review Templates Implementation Plan

**Goal.** Let company admins build, preview, and publish clear review questionnaires for self, peer, evaluation, and competency reviews.

**Architecture.** The Rust domain owns validation, answer conversion, scoring, and legend lookup. The application layer uses repository ports to coordinate versioning and authorization. PostgreSQL stores company-scoped templates and immutable published versions. Axum DTOs and generated TypeScript types connect the API to the Vue and Vuetify builder.

## First-release design

Use one builder for all review types. A template's purpose describes what it assesses. Reviewer roles determine who sees each question. For example, a competency template can ask the same questions of the employee and manager, and add a peer-only question about behavior peers can observe. Offer starter templates that admins can copy into their companies.

A template contains ordered categories. Each category contains ordered indicators. An indicator stores a short name, a reviewer-facing question, optional guidance or examples, answer type, assigned reviewer roles, required status, whether **Not observed** is available, and whether a supporting comment is required. Require meaningful question text and valid options before publish. Roles in the first release are self, peer, manager, and assigned evaluator.

Build the following answer types.

| Type | Configuration | When scored |
|---|---|---|
| Rating | Named scale with ordered values, optional labels and descriptions, and color tokens | Use the configured 0–100 value for the selected level |
| Points | Positive maximum and an allowed increment | Awarded points divided by maximum × 100 |
| Percentage | Range 0–100 and an allowed increment | Use the entered percentage |
| Yes/No | An expected answer when scoring applies | Expected answer earns 100. The other answer earns 0 |
| Long text | Guidance and optional comment requirement on other questions | Qualitative |
| Single select | Ordered options with distinct labels | Qualitative |
| Multi-select | Ordered options with distinct labels | Qualitative |

Review templates can be feedback-only. In scored templates, admins designate which reviewer roles receive a score. Scored categories must have positive weights totaling exactly 100%. Feedback-only categories have no weight. Within each scored category, indicators have equal weights by default. If custom weights are enabled, scored indicator weights must total 100%. At publish time, validate that each scored role can answer at least one scored indicator in every scored category. During scoring, use the weights of indicators assigned to that role.

Within each category, a **Not observed** answer or an unanswered optional item is excluded from the denominator. A missing required answer blocks submission. If a weighted category has no scored answers, return **Incomplete**. A legitimate zero is a scored answer. Calculate category scores using decimal arithmetic, apply the category weights, and round the final total to two decimals using midpoint rounding away from zero. Use that same result for the final legend lookup and display.

The question rating legend helps the reviewer choose an answer. The final legend maps a weighted score to a level. A final legend can consist of just levels 1–5 and their colors, with optional descriptions. For example, minimums of 0, 60, 75, 85, and 95 map 83.50 to level 3. Require an initial minimum of 0 and strictly increasing unique thresholds. Each band includes its own minimum and ends before the next. Keep 100 in the highest band. Show a text or numeric label even when the badge is colored. Support displaying the level alone or alongside the normalized score.

## Work plan

### 1. Implement validation and scoring

- [ ] Add `src/domain/review_templates.rs` for template definitions and `src/domain/review_scoring.rs` for scoring. Add typed answer and score results, including Incomplete. Keep purpose and reviewer role separate.
- [ ] Cover mixed answer types, explicit rating mappings, an expected **No**, a score of zero, equal and custom weights, role-specific indicators, missing answers, Not observed, and final band boundaries. Use the 83.50 category example as a regression test.
- [ ] Verify invalid weights, duplicate choices, invalid scale mappings, and gaps in role coverage fail validation. Verify feedback-only templates can publish and preview.

### 2. Add company-scoped persistence and versioning

- [ ] Add the next PostgreSQL migration for `review_templates`, `review_template_versions`, and company rating scale records. Keep lifecycle and revision metadata relational. Store each version's ordered form and resolved rating scales together so a scale edit cannot alter a published questionnaire.
- [ ] Add the repository port in `src/application/review_templates.rs` and its PostgreSQL implementation in `src/infrastructure/review_templates.rs`. Reuse company-admin authorization. Use tenant-scoped lookups and transactional writes.
- [ ] Allow creating a draft, updating it with an expected revision, publishing it, opening a new draft from a published version, and archiving the template. The last published version stays selectable while a new draft is edited. Archiving removes the template from new selections and preserves old versions by ID.
- [ ] Verify tenant isolation, company-admin access, concurrent draft saves and publishes, and historical versions after scale edits and archival.

### 3. Expose the typed API

- [ ] Add Axum DTOs and handlers in `src/presentation/http/review_templates.rs`. Provide list, detail, create, update draft, publish, archive, rating scale management, and preview operations under `/api/companies/{company_id}/review-templates` and `/review-rating-scales`.
- [ ] Return field-level publish errors. The role-specific preview uses the same form definition and scoring use case that published versions will provide to reviews. Preview answers are temporary.
- [ ] Regenerate OpenAPI and the Vue typed client. Verify authorization, conflict responses, and deterministic preview scoring.

### 4. Build the admin screens

- [ ] Add **Reviews → Templates** and **Reviews → Rating Scales** for company admins. Put the screens in `web/src/reviews/` and connect them through `web/src/CompanyWorkspace.vue`.
- [ ] Build a template list, category and indicator editor, rating scale editor, and preview. Include starter copies for self, peer, evaluation, and competency review. Provide keyboard-accessible ordering and show weight totals and validation errors before publish.
- [ ] Preview as each reviewer role. Render the exact question, guidance, required indicator, answer control, and rating legend. For scored roles, let admins try sample answers and see the category breakdown and final badge.
- [ ] Run Rust formatting and tests, PostgreSQL integration tests, the frontend build, and a Chrome smoke test for draft, preview, publish, and editing a new version.

## Review-cycle handoff

The next phase references an immutable published template version when launching a review. Reviewer assignment, response visibility, peer anonymity, release, goal snapshots, and aggregation across reviewer submissions belong to that workflow. The template preview establishes how one submission is scored. A review cycle will define how those submissions contribute to an official evaluation.
