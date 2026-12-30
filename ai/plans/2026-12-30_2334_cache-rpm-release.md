# Cache del target Fedora nelle release

## Stato avanzamento

- Stato: pronto
- Avanzamento: 0/2 passi (0%)
- Ultimo aggiornamento: 2026-12-30 2334
- In corso: —
- Bloccato da: —
- Prossima azione: attendere l'ok dell'autore al piano

| Passo | Stato |
|---|---|
| C1 — Cache target Fedora in Release e prune CI | da fare |
| C2 — Verifica e chiusura | da fare |

- Data: 2026-12-30
- Timebox: 1 sessione
- Fase precedente: GNOME Shell extension (completata) e release 0.6.0
- Fase successiva: —

## Obiettivo

Evitare che il job Release ricompili da zero tutta la catena Rust per l’RPM
Fedora quando la cache delle dipendenze è già disponibile per il `.deb`.

## Causa

- `docker/run.sh` separa i target: Debian usa `.docker-target/release`, Fedora
  usa `.docker-target/fedora/release` (`CARGO_TARGET_DIR`).
- `.github/workflows/release.yml` ripristina solo `.docker-target/release` con
  chiave basata su `docker/image.lock`, `rust-toolchain.toml` e `Cargo.lock`;
  non ripristina né salva `.docker-target/fedora/release`.
- La cache del target Fedora non viene salvata da nessun workflow; anche
  `prune-caches` in `ci.yml` considera obsolete le chiavi `release-target-*`
  che non finiscono con l’hash della coppia `docker/image.lock` +
  `rust-toolchain.toml`, quindi cancellerebbe una cache Fedora.
- La cache del registry Cargo (`~/.cache/snip-tux-docker/cargo`) è già
  condivisa e funziona; il problema è il target compilato, non il download dei
  crate.

## Decisioni

- Aggiungere in `release.yml` (amd64 e arm64) restore e save di
  `.docker-target/fedora/release` con chiave separata:
  `release-target-fedora-${arch}-${hash(docker/fedora/image.lock,
  rust-toolchain.toml)}-${hash(Cargo.lock)}`.
- Salvare la cache solo su `main` e solo su cache miss, come per il target
  Debian; la prima release dopo il fix scalda la cache, le successive la
  riusano finché cambiano dipendenze/toolchain/immagine Fedora.
- Aggiornare `prune-caches` in `ci.yml` perché conservi la generazione corrente
  del target Fedora usando il proprio suffix (hash di
  `docker/fedora/image.lock` + `rust-toolchain.toml`).
- Nessuna modifica a codice Rust, dipendenze, immagini o formati di packaging.

## Passi operativi

### C1 — Cache target Fedora in Release e prune CI

- In `.github/workflows/release.yml`, nei job `packages-amd64` e
  `packages-arm64`:
  - aggiungere `Restore Fedora release target cache` con `id: fedora-target`,
    path `.docker-target/fedora/release` e chiave/restore-keys dedicate;
  - dopo `Build packages`, aggiungere `Save Fedora release target cache` con
    `if: success() && github.ref == 'refs/heads/main' && steps.fedora-target.outputs.cache-hit != 'true'`.
- In `.github/workflows/ci.yml` `prune-caches`:
  - calcolare separatamente il suffix Fedora con `hashFiles('docker/fedora/image.lock', 'rust-toolchain.toml')` e `hashFiles('Cargo.lock')`;
  - nel `case` riconoscere `release-target-fedora-*` prima di
    `release-target-*` e confrontarlo con il suffix Fedora.

### C2 — Verifica e chiusura

- Validare i file YAML con `yaml.safe_load` (o parser disponibile) e
  verificare che le action restino pinnate allo stesso SHA delle altre.
- Controllare che path e nomi delle cache coincidano con quelli creati da
  `docker/run.sh rpm` (`.docker-target/fedora/release`).
- Aggiornare stato/esito del piano; spostare il piano in
  `ai/plans/completed/` con `git mv` nel commit di chiusura.

## Criteri di accettazione

- [ ] Release ripristina il target `.docker-target/fedora/release` per RPM su
      amd64 e arm64.
- [ ] La cache Fedora viene salvata su `main` quando manca, senza salvataggi
      duplicati sul cache hit.
- [ ] `prune-caches` conserva la generazione Fedora corrente e continua a
      rimuovere quelle obsolete.
- [ ] Workflow YAML validi, action pinnate invariate, nessuna modifica a codice
      Rust o dipendenze.
- [ ] Piano aggiornato e spostato in `ai/plans/completed/`.
