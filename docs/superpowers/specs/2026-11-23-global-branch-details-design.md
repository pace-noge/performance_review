# Global branch details

Extend the current Branches screen and API so company admins can identify branches, build a hierarchy, and record locations worldwide.

## Fields and behavior

- Name, company-wide unique code, and country or territory are required when creating or editing a branch. Keep the existing active status.
- Store the branch code as text to retain leading zeroes. Compare trimmed codes case-insensitively within each company.
- Store country or territory as an ISO 3166-1 alpha-2 code. Offer a searchable picker and validate the selected code on the server.
- Street address, city or locality, state or region, postal code, and phone number are optional. Store them as text and allow Unicode. Keep user language preferences separate from branch country.
- Leave the parent blank for a root branch. A company can have multiple roots and explicitly create a headquarters as a root. An existing branch in the same company can be a parent, including across countries.
- Prevent self-parenting, cross-company links, and cycles, including concurrent changes. The hierarchy represents reporting structure and leaves existing role grants and approval policy lookup at their current scopes.

## Approaches

Extend the existing branch record with optional address fields and a tenant-scoped parent reference. This supports the agreed multiple-root model and keeps the current branch identity. Requiring a generated HQ would make setup faster for companies with a single headquarters, but would create a record before an admin supplies its actual name, code, and country. A country-specific address catalog would assist postal validation and add complexity that this internal directory does not currently need.

## Existing records and verification

Keep existing branch IDs. Existing branches become roots and can still be listed and referenced. Leave their country unset until the next edit. Leave their codes unset until the next edit as a proposed migration default. The admin supplies both values when saving the branch, and new branches require both.

Verify company-level code uniqueness, required country on writes, retention of legacy records, cross-country parenting within a company, rejection of invalid parents and cycles, and round-trip storage of international addresses. Update the Vue form, API DTOs, and generated client together.
