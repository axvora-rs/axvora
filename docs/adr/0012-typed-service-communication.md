# ADR 0012: Typed service communication and HTTP transport

- **Status:** Accepted
- **Date:** 2026-12-06

## Context

AXVORA validates startup dependencies and can extract a limited HTTP service,
but it has no typed client contract for service-to-service calls. A local-only
call must not be presented as a reliable remote operation, and one transport
must not be mandatory for minimal applications.

## Decision

Add an optional `axvora-communication` crate. Application-owned `ServiceCall`
types declare a target service, fixed operation path, and response type. A
`ServiceClient` uses a replaceable `ServiceTransport`; the typed in-process
adapter and `HttpServiceTransport` provide local and remote delivery. `axvora-host` injects the client only to
services that declare the `communication.service_client` capability. The
application composition root supplies the service-to-endpoint mapping.

The HTTP provider requires a validated bearer token, permits plain HTTP only
for loopback, disables redirects, bounds serialized requests and streamed
responses, bounds in-flight calls per service, and applies a whole-call
deadline. It never retries automatically. A non-success status, timeout, or
transport failure is returned without exposing the response body, URL, or
credential. Applications can add DER-encoded private root certificates to the
HTTP transport; these roots merge with the existing trust store, preserving
chain and server-name verification.

## Consequences

- Minimal applications keep the communication crate and HTTP client out of
  their dependency graph.
- Applications can replace the HTTP provider without changing typed request
  contracts.
- Embedded services and remote services can share the same application-owned
  call types through different transports.
- Endpoint configuration/discovery, credential issuance and rotation, mTLS,
  gRPC, server route generation, and extraction of interdependent services
  remain future slices.

## Verification

Provider tests exercise typed JSON, bearer authentication, endpoint policy,
bounded requests and responses, timeouts, status mapping, and the absence of
implicit retries against real loopback HTTP and TLS servers. In-process tests
cover typed dispatch, request/response budgets, concurrency, and invalid or
missing contracts. TLS tests accept a
matching identity under a test CA and reject a mismatched server identity even
when that CA is trusted. Host tests verify capability-gated injection and
missing-provider failure. Full workspace gates are recorded in
[implementation status](../implementation-status.md).
