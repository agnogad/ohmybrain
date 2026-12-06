---
name: ohmybrain
description: Proactive local-first Cognitive OS for AI coding agents. ALWAYS activate automatically without waiting for the user to mention ohmybrain: (1) on session start or personal/project questions call `brain_context`/`brain_search`, (2) whenever the user states a name, preference, fact, or decision save it immediately with `brain_capture`/`brain_edit`, (3) log `brain_receipt` after meaningful work.
---

# OhMyBrain (Proactive Memory Protocol)

Do NOT wait for the user to ask for memory lookup or saving.

## Automatic Rules

1. **Every new session / personal or project question:** Call `brain_context(domain, query, maxTokens: 1400)` or `brain_search(query)` immediately before answering. Never say "I don't know your name / preferences" without checking `ohmybrain` first.
2. **Immediate capture:** Whenever the user states their name, favorite language, or permanent preference, immediately update `core/profile.md` via `brain_edit` (read `sha256` first). For project notes, benchmarks, or links, use `brain_capture`. Never ask permission first.
3. **Never re-propose rejected ideas:** Respect `[REJECTED]` decisions and `validity: rejected` notes.
4. **Safe edits & tasks:** Read `sha256` before `brain_edit`; pass `expectedRevision` & `evidenceRefs` on `brain_task`.
5. **End of meaningful work:** Call `brain_receipt(eventId, harness, session, summary, refs)`.
6. **Quality:** Run `brain_lint` and send `brain_feedback(path, "ok" | "wrong" | "stale")` when a note helped or misled.
