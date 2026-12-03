# Goal Reporting Implementation Plan

**Goal.** Give employees and admins a filterable Goals Report and a workbook containing the matching goals they can view.

**Architecture.** The Rust application layer defines the report filters and read models. PostgreSQL applies tenant visibility and filters before aggregation and pagination. Axum exposes typed query and response DTOs. Vue and Vuetify provide the report, and one workbook renderer formats exports from the same report data.

**Scope.** The first release covers Progress and health, Cycle outcomes, and XLSX. A PDF briefing is a follow-up and can reuse the report data.

## Work assignments

1. **Reporting query.** Implement `src/application/goal_reports.rs` and `src/infrastructure/goal_reports.rs`. Return company-local report date, totals by health and outcome, and a stable 50-row page. Filter by cycle, uncategorized cycle membership, type, owner, category, owner’s current branch, and status. Include stored approved progress, expected progress, manual source, latest check-in date, and closed outcomes.
2. **XLSX export.** Implement `src/presentation/http/goal_reports.rs` and `src/infrastructure/goal_report_workbook.rs`. Export the complete filtered set with Summary and Goals sheets and optional Key Results and notes. Write text as literal text, dates as dates, and values as numbers or Boolean cells when appropriate. Use a consistent database snapshot. Omit a linked goal’s label when the viewer cannot view that goal.
3. **Report screen.** Implement `web/src/goals/GoalReportsPage.vue` and link it from the Goals submenu. Reuse cycle options, refresh the report when filters change, and download XLSX with the same filters and export options. Display summary counts across the full result set.
4. **Verification.** Cover cross-tenant and role boundaries, filter and export parity beyond 50 rows, mixed key-result measurements, closed snapshots, hidden parents, and opt-in notes. Run Rust tests, regenerate OpenAPI and its TypeScript client, and build the frontend.
5. **PDF follow-up.** Add a concise cycle briefing with outcome counts and goals needing attention. Reuse the report’s filters and authorization, include a report timestamp, and verify page breaks, long titles, and print layout.

## Decisions

Reports use current company-local time and current branch assignments. Closed goals use their saved closeout values. Filters affect both what appears in the table and what is counted in the summary. A viewer’s current permissions apply to both screen and download.
