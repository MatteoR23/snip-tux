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

## Template

```markdown
# Fase N — Titolo

- Data:
- Stato: pronto | in corso | bloccato | completato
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

The current plan is [2026-11-30_0048_fase-0-bootstrap.md](2026-11-30_0048_fase-0-bootstrap.md).
