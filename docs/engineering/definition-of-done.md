# Definition of done

A change is complete when all applicable items are satisfied and evidence reflects the final working tree.

1. **Understand:** state the behavior, scope, trust boundary, affected crates, and applicable ADRs.
2. **Design:** choose the smallest compatible approach; record significant boundary changes in an ADR.
3. **Implement:** preserve unrelated work, existing conventions, and optional-provider boundaries.
4. **Test:** add or update behavior-focused tests, including relevant failure paths. A bug fix includes a regression test.
5. **Review:** check architecture, Rust idioms, security, test quality, performance, and specification compliance; cite concrete evidence.
6. **Fix:** resolve findings in scope; do not hide failing checks.
7. **Verify:** run required focused and workspace gates on the final state. Register an exception with owner, expiry, evidence, and remediation when a known blocker cannot be fixed in scope.
8. **Document:** update public docs, ADRs when needed, and `docs/implementation-status.md` with verified status only.

Do not claim production readiness, compliance, integration support, security assurance, or performance improvement without the corresponding evidence. Tool execution, source presence, and compilation alone are not runtime verification.
