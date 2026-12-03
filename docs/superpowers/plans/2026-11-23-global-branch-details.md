# Global Branch Details Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan in order. Steps use checkbox syntax for tracking.

**Goal:** Extend branch management with identifiers, a parent hierarchy, and location fields that work worldwide.

**Architecture:** Keep existing branch IDs and expand the current PostgreSQL record, Rust use cases and HTTP DTOs, and Vue Branches screen. Use the same bundled country-code list for server validation and the frontend picker, and keep locale selection independent of branch location.

**Tech stack:** Rust, Axum, SQLx, PostgreSQL, Utoipa, Vue 3, TypeScript, and the generated OpenAPI client.

**Spec:** [Global branch details design](../specs/2026-11-23-global-branch-details-design.md).

## Rules and review focus

- Name, code, and country are required for writes. Read DTOs accept null codes and countries for legacy rows. All legacy branch IDs and links remain usable.
- Trim names and codes, preserve code casing and leading zeroes, and enforce case-insensitive uniqueness per company. Treat blank optional address fields as absent and preserve international characters and phone formatting.
- Parent is optional. Multiple roots are allowed. Same-company parents may be in other countries. Branch role grants and approval policy scope remain unchanged.
- Test a legacy row with missing details, concurrent duplicate codes, and concurrent opposite parent updates. Test rejection of a foreign parent, and round-trip international address fields.
- The repository metadata is unavailable in this workspace. Record validation results without a commit unless a writable checkout becomes available.

## Task 1 — Persist branch details and enforce hierarchy

**Files:** `migrations/0008_global_branch_details.sql`, `src/application/branches.rs`, `src/infrastructure/branches.rs`, `tests/branches.rs`, and `web/src/data/country-codes.json`.

- [ ] Extend the PostgreSQL tests first. Expect `001` to round-trip, `HQ` and `hq` to conflict in a single tenant, and `HQ` to be usable in two tenants. Preserve and list legacy rows with null code and country. Verify Unicode address text, leading-zero postal codes, and international phone text.
- [ ] Add tests for valid same-company parent moves across countries and rejection of self-parenting, descendant parenting, and cross-company parenting. Attempt two opposite parent moves concurrently and expect exactly one to succeed.
- [ ] Run the new tests before creating the implementation. Confirm that the missing fields or rules cause failure.
- [ ] Add nullable columns and a composite foreign key from `(company_id, parent_id)` to the existing `(company_id, id)` key. Add a self-parent check and a unique index on `(company_id, lower(code))` for non-null codes. Keep existing IDs and rows.
- [ ] Expand `Branch` and `BranchChanges`. Validate required data in the application layer and use the same ISO alpha-2 list in both clients. Bundle only the code values. Serialize hierarchy writes with the existing company row lock inside a transaction, then inspect ancestors before saving. Map uniqueness collisions to a branch conflict, including races.
- [ ] Run the branch and workforce tests against PostgreSQL and verify that organization and employee records still resolve legacy branch IDs.

## Task 2 — Update HTTP DTOs and regenerate the client

**Files:** `src/presentation/http/branches.rs`, `openapi.json`, `web/src/api/schema.d.ts`, and `tests/http.rs`.

- [ ] Add a contract test for the required write fields, nullable legacy read fields, and conflict status. Run it before updating the HTTP DTOs and confirm it fails.
- [ ] Keep the current routes. Return 409 for a duplicate code, 422 for invalid fields or hierarchy, and 404 for an unavailable branch update. Keep existing role, tenant, and origin checks.
- [ ] Generate `openapi.json` with `cargo run --quiet --bin employee-performance -- --openapi`. Regenerate TypeScript with `npm --prefix web run generate:api`. Pass the contract test and confirm organization and workforce DTOs still type-check.

## Task 3 — Update the Vue Branches screen

**Files:** `web/src/organization/BranchesPage.vue`.

- [ ] Add the required Code field and searchable country or territory selector. Display country names through `Intl.DisplayNames` with code fallback. Add a parent selector with a root option, and exclude the current branch and its descendants from choices.
- [ ] Add optional street address, city or locality, state or region, postal code, and phone fields. Keep the active toggle and existing cancel and save behavior.
- [ ] Display code, parent, country, and status in the list. Indicate missing code and country for legacy rows, and require both when saving an edit. Show distinct feedback for duplicate codes and invalid details.
- [ ] Run `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, the PostgreSQL test suite, and `npm --prefix web run build`. Smoke-test creating a root and child, editing a legacy branch, selecting a country by search, and seeing the duplicate-code error in Chrome.
