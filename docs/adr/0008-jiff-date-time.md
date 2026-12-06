# ADR 0008: Jiff date/time contracts and cron schedules

- **Status:** Accepted
- **Date:** 2026-12-05

## Context

RustSec marked Chrono and chrono-tz as unmaintained. AXVORA used these types
across public event, workflow, calendar, integration, and localization contracts.
The jobs capability also needed a cron parser that did not retain Chrono as an
optional lockfile dependency.

## Decision

Use Jiff `Timestamp`, civil date, timezone, and zoned date/time types for new and
existing AXVORA date/time contracts. Use cronexpr 2.x for cron evaluation. Jobs
accept standard five-field schedules in UTC and the legacy six-field form only
when its seconds field is fixed at zero. Sub-minute schedules are rejected.
Calendar recurrences remain fixed UTC day/week durations; timezone rendering
uses Jiff's bundled timezone database.

## Consequences

- Public fields that previously used Chrono types now use Jiff types; this is a
  source-level API migration for consumers.
- Serialized timestamps use Jiff's RFC 3339 representation. Consumers must
  verify their own wire and database adapters during migration.
- Cron expressions do not select local timezones; schedules run in UTC.
- Calendar recurrence models fixed elapsed 24/168-hour periods and do not claim
  local-wall-clock recurrence across daylight-saving transitions.
- Chrono and chrono-tz are absent from the resolved lockfile; no RustSec
  exceptions remain registered.

## Verification

The jobs tests cover five-field schedules, the zero-seconds six-field form,
advancing to a scheduled run, and rejection of sub-minute schedules. Calendar
tests cover timezone rendering and daylight-saving transition behavior. Full
current workspace gate results are recorded in [implementation status](../implementation-status.md).
