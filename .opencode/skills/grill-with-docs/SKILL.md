---
name: grill-with-docs
description: A relentless interview to sharpen a plan or design, which also creates docs (ADRs and glossary) as we go. Use when the user wants questions plus glossary and ADR updates.
---

Load two skills and follow them together for the current topic:

1. `grilling` (skill tool, id: `grilling`) — run the interview in rounds.
2. `domain-modeling` (skill tool, id: `domain-modeling`) — sharpen terms and
   record decisions as they crystallise.

The domain language for this repo lives in `GLOSSARY.md`; architectural
decisions live in `docs/adr/` and follow the conventions in
`docs/adr/README.md`. Update both only when a term or a decision actually
crystallises, and use the formats shipped with `domain-modeling`.
