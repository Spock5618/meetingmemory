---
name: handoff
description: Compact the current conversation into a handoff document for another agent to pick up. Use when the chat is full or the user asks for a handoff.
---

Write a handoff document summarising the current conversation so a fresh agent can continue the work. Save it where this repo keeps handoffs: a `## Handoff` section of the current task file in `tasks/` (`tasks/UX-*.md` in UX mode). If no task file fits, use the temporary directory of the user's OS (`$TMPDIR`, else `/tmp`; `%TEMP%` on Windows) instead of the workspace.

Start the document with the date and time you wrote it, and tell the next agent that every claim was true then but may have moved on: check any state (branches, PRs, issues, CI) before acting on it.

Include a "suggested skills" section in the document, naming which skills the next agent should call the skill tool for (`grilling`, `domain-modeling`, `writing-for-agents`).

Do not duplicate content already captured in other artifacts (specs, plans, ADRs, issues, commits, diffs). Reference them by path or URL instead.

Redact any sensitive information, such as API keys, passwords, or personally identifiable information.

If the user passed arguments, treat them as a description of what the next session will focus on and tailor the doc accordingly.
