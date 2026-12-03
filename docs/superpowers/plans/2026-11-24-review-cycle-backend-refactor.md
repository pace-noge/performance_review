# Review Cycle Backend Refactor Plan

**Goal.** Separate the responsibilities that reviewer assignment and period launch will build on, while preserving the current cycle and period behavior.

**Architecture.** The Rust domain owns validation, recurrence calculations, and scoring. Application use cases coordinate those rules through focused repository interfaces. PostgreSQL adapters own persistence and transaction details. Axum handlers translate authenticated requests and responses through the existing DTOs.

**Design.** [Review Cycle Design and Implementation Plan](2026-11-24-review-cycle.md)

## Scope

Keep HTTP routes, OpenAPI shapes, PostgreSQL tables, and stored JSON formats stable during this refactor. Preserve existing cycle drafts, legacy goal-cycle selection, repeat schedules, role-specific dates, and scoring. Reviewer nomination, launch, and submissions follow as feature work. Apply the same approach to Goals and Approvals when those modules next change.

## Work assignments

1. **Record the baseline.** Run the PostgreSQL-backed `review_cycles` and `review_templates` tests and record the existing OpenAPI paths and schemas. Check coverage for old and new period configurations, per-role goal cycles, series locking, score totals, and incomplete score handling. Add a targeted regression case only where existing tests leave an important behavior unverified.
2. **Separate domain responsibilities.** Move recurrence calculations and combined scoring out of `src/domain/review_cycles.rs` into focused modules. Keep cycle and period types and draft validation together. Preserve date anchors, nomination-related design boundaries, rounding, legend lookups, and missing-input behavior. Run both test suites after the extraction.
3. **Separate application capabilities.** Split the current repository surface in `src/application/review_cycles.rs` into cycle and draft operations and repeat-series operations. Give each caller the capabilities it uses. Put draft and scheduling orchestration in application functions where it can be tested independently of Axum and SQLx. Keep the PostgreSQL occurrence claim, insert, and schedule advancement in one transaction.
4. **Separate adapters and wire the application boundary.** Move recurrence SQL from `src/infrastructure/review_cycles.rs` into a focused adapter and keep the current scheduler entry point working. Route review-cycle handlers through the application functions and narrow their dependency to the review capabilities. Keep the existing HTTP DTOs and response mapping. Regenerate OpenAPI into a temporary file and compare it to the baseline.
5. **Verify and hand off to launch.** Run formatting, the review integration tests, and the broader Rust test suite with local PostgreSQL. Then implement reviewer resolution and launch validation as a new use case with its own focused repository capability. Launch persists the confirmed reviewers, template versions, and goal snapshots atomically.

## Status

The preparatory refactor was verified on 2026-11-25. Cycle draft operations, repeat-series persistence, recurrence arithmetic, and combined scoring now have separate boundaries. The full Rust suite passed against local PostgreSQL and the OpenAPI export matched the baseline byte for byte.

The next implementation step is peer nomination and reviewer assignment, followed by pre-launch validation and **Launch period**.
