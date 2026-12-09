# Phase plans

This directory contains one operational plan per development phase.

## Naming

```
YYYY-MM-DD_HHMM_<slug>.md
```

The timestamp uses local time and is sortable. Examples:

```
2026-11-30_0048_fase-0-bootstrap.md
2026-12-02_1030_fase-1-mvp-x11.md
2026-12-10_0900_fase-2-wayland.md
```

## Rules

- Create the plan **before** writing implementation code for the phase.
- Commit the plan in its own commit (`docs: ...`) before the implementation.
- Keep the plan updated: status, measurements, decisions, deviations.
- Link the next phase's plan when the current one is closed.
- A phase is complete only when every acceptance criterion is checked.
- A plan that reaches `Stato: completato` moves to [`completed/`](completed/)
  with `git mv`, in the commit that closes it. Nothing here is ever deleted.

## Completed phases

[`completed/`](completed/) holds the closed plans. They are kept as a record of
what was decided and measured — the bootstrap of the build image, the phase
that first shipped capture and editing — and they are not updated afterwards.

## CI

A push that only changes `.md` files does not run the test workflow: the plan
and the release notes cannot break the build. A push that mixes documentation
with code still runs the whole suite.

## Template

```markdown
# Fase N — Titolo

## Stato avanzamento

- Stato: pronto
- Avanzamento: 0/M passi (0%)
- Ultimo aggiornamento: YYYY-MM-DD HHMM
- In corso: —
- Bloccato da: —
- Prossima azione: ...

| Passo | Stato |
|---|---|
| N1 — Titolo | da fare |

- Data:
- Timebox:
- Fase successiva:

## Obiettivo

## Decisioni

## Precondizioni

## Passi operativi

## Criteri di accettazione

## Rischi e fallback

## Prossime mosse
```

The `## Stato avanzamento` block is mandatory and comes first, before the
metadata bullets. Its shape and rules are in `AGENTS.md`.

Active plans: [2026-12-07_0054_wayland-gnome-kde.md](2026-12-07_0054_wayland-gnome-kde.md)
(blocked at W6) and
[2026-12-09_2330_editor-evidenziatore-uniforme.md](2026-12-09_2330_editor-evidenziatore-uniforme.md).
Closed plans live in [`completed/`](completed/).
