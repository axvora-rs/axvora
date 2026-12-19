# ADR 0005: Optional AI capability boundary

- Status: Accepted
- Date: 2026-12-05

## Context

AXVORA needs model, tool, retrieval, and protocol infrastructure that can be
enabled independently and removed without changing application business logic.
The existing facade already composes optional capability crates behind Cargo
features. The workspace MSRV is Rust 1.94.

## Decision

1. Put AI-owned contracts and adapters in the independent `axvora-ai` crate;
   expose it from `axvora` only through the disabled-by-default `ai` feature.
2. Keep the provider-neutral core free of model SDKs, network clients, and
   runtime-specific dependencies. The composition root supplies providers.
3. Represent model capability support explicitly. Reject unsupported operations
   with typed errors instead of emulating them.
4. Evaluate provider libraries and MCP SDKs per adapter against the current
   MSRV, license, maintenance, protocol, supply-chain, and feature-isolation
   evidence before adoption. No one AI library is a framework-wide dependency.
5. Use deterministic fixtures for contract tests; keep live provider, MCP, and
   vector-store evidence separate from unit or mock evidence.

## Alternatives considered

- **Put AI contracts in `axvora-core`:** rejected because model/protocol types
  are an optional capability and would make every service depend on AI concepts.
- **Make Rig or GenAI the framework contract:** rejected because provider
  semantics and release/MSRV policy should not define AXVORA's public API.
- **Implement MCP directly:** rejected; AXVORA should adapt the official Rust
  SDK rather than fork JSON-RPC and protocol behavior.

## Initial research notes

- The official `rmcp` SDK describes support for stdio and Streamable HTTP and
  current MCP capabilities. Its exact published version, features, licensing,
  and protocol conformance must be pinned when the MCP slice is implemented.
- GenAI documents broad multi-provider chat and streaming support, but its
  current repository manifest identifies the latest source as unpublished
  work-in-progress. The repository release must be evaluated separately before
  choosing it as an adapter dependency.
- Rig documents a broad agent/provider/vector surface, but current upstream
  release policy is pre-1.0 and its documented Rust requirement exceeds this
  workspace's MSRV. It is not a suitable mandatory core dependency.
- Prompt injection remains a security risk; permissions and data boundaries
  must be enforced by application code outside model prompts.

## Consequences

- Applications that do not enable `ai` do not compile `axvora-ai`.
- The initial slice provides provider-neutral chat contracts and a deterministic
  fixture provider; additional model modality interfaces, integrations, MCP,
  tools, agents, memory, and retrieval remain separately tracked work.
- No production readiness or protocol compatibility is implied by this ADR.

## References

- [Official MCP Rust SDK](https://github.com/modelcontextprotocol/rust-sdk)
- [MCP specification](https://modelcontextprotocol.io/specification/2025-11-25)
- [GenAI](https://github.com/jeremychone/rust-genai)
- [Rig](https://github.com/0xPlaygrounds/rig)
- [OWASP GenAI Prompt Injection](https://genai.owasp.org/llm2026/llm012026-prompt-injection/)
