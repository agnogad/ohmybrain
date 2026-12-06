---
name: ohmybrain
description: Local-first Cognitive OS skill for AI coding agents. Use at session start or before domain work to pull token-budgeted context (`brain_context`), search (`brain_search`), edit safely (`brain_edit`), track tasks (`brain_task`), capture findings (`brain_capture`), and log session receipts (`brain_receipt`).
---

# OhMyBrain

Keep memory fast, isolated, and source-cited without prompt bloat.

## Workflow

1. **Before starting domain work:** Call `brain_context(domain, query, maxTokens: 1400)` to get active rules (`PLAYBOOK`), decisions (`[ACTIVE]` / `[REJECTED]`), and current `STATE`. Never re-propose a `[REJECTED]` decision.
2. **Lookup & cross-domain queries:** Call `brain_search(query)` (uses BM25 + 1-hop graph + `aliases` + `feedback`). Never leak `visibility: private` or `validity: rejected` notes.
3. **Safe edits:** Read current `sha256` first, then call `brain_edit(path, expectedSha256, old, new)` so concurrent edits never overwrite each other.
4. **Tasks:** Use `brain_task(action: "create" | "update", id, expectedRevision, evidenceRefs)` — include vault file paths in `evidenceRefs` when marking `done`.
5. **Raw captures:** Save uncompiled thoughts, benchmarks, or links via `brain_capture(text, domain, title)`.
6. **End of meaningful work:** Call `brain_receipt(eventId, harness, session, summary, refs)` once with the modified/verified vault file paths.
7. **Quality & tuning:** Run `brain_lint` to catch broken links or stale `STATE.md`; call `brain_feedback(path, "ok" | "wrong" | "stale")` when a retrieved note helped or misled.
