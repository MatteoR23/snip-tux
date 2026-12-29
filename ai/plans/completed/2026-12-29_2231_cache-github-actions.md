# Cache GitHub Actions per la compilazione Rust

## Stato avanzamento

- Stato: completato
- Avanzamento: 3/3 passi (100%)
- Ultimo aggiornamento: 2026-12-29 2248
- In corso: —
- Bloccato da: —
- Prossima azione: —

| Passo | Stato |
|---|---|
| G1 — Cache del target release salvata da `main` | fatto |
| G2 — Restore read-only nel workflow Release | fatto |
| G3 — Verifica, misura e chiusura | fatto |

- Data: 2026-12-29
- Timebox: 1 sessione
- Fase precedente: release 0.4.3 (pubblicata; pin packaging in corso)
- Fase successiva: —

## 1. Obiettivo

Evitare che ogni release e ogni build CI ricompili da zero l'intera catena
Rust (`gtk4`, `image`, `leptess`, `tesseract-sys`, ecc.).

Oggi i workflow cachano solo la registry Cargo (~52 MB); il target di build
resta sul workspace del runner e viene perso a ogni run. Numeri reali della
release 0.4.3: `packages / amd64` 3m37s, `packages / arm64` 4m06s, `publish`
14s. Sul runner locale `.docker-target/release` pesa ~895 MB (deps 832 MB):
cachare i prodotti release è sostenibile; `.docker-target/debug` pesa ~5,9 GB
e resta fuori scope in questa fase.

## 2. Vincoli e scelta

- La documentazione GitHub stabilisce che un run può leggere cache del proprio
  ref e del branch di default (`main`). Un tag non può leggere cache di un
  altro tag: quindi una cache salvata dal workflow Release sul tag `v0.4.3` non
  verrebbe riusata da `v0.4.4`.
- Scelta: salvare il target release **solo da `main`** (dove CI esegue già
  `./docker/run.sh build` nei job `build-amd64`/`build-arm64`) e fare **solo
  restore** nel workflow Release. Così ogni tag legge la cache di `main`.
- Budget: 10 GB per repository di default, eviction dopo 7 giorni. La cache
  attuale è ~0,7 GB; il target release compresso va misurato e tenuto sotto
  controllo.
- Nessuna modifica a Dockerfile, `docker/run.sh`, dipendenze dell'app o codice
  Rust; si usano le azioni `actions/cache/restore`/`actions/cache/save` già
  presenti nella famiglia `actions/cache@v6`.

Chiave proposta, condivisa tra CI e Release:

```text
release-target-${{ runner.arch }}-${{ hashFiles('docker/image.lock', 'rust-toolchain.toml') }}-${{ hashFiles('Cargo.lock') }}
```

`restore-keys` senza l'hash di `Cargo.lock`:

```text
release-target-${{ runner.arch }}-${{ hashFiles('docker/image.lock', 'rust-toolchain.toml') }}-
```

Così un cambio di sole dipendenze o della versione del crate nel lockfile
ripristina il target precedente e Cargo ricompila solo il delta; un cambio di
immagine o toolchain non riusa artefatti incompatibili.

## 3. Passi operativi

### G1 — Cache del target release salvata da `main`

In `.github/workflows/ci.yml`, job `build-amd64` e `build-arm64`:

- aggiungere `actions/cache/restore@v6` per `.docker-target/release` prima di
  `./docker/run.sh build`, con chiave e `restore-keys` sopra;
- aggiungere `actions/cache/save@v6` dopo il build, solo con
  `if: success() && github.ref == 'refs/heads/main'` (le PR e i branch
  leggono la cache di `main` ma non ne creano di proprie);
- verificare che il path esista dopo `./docker/run.sh build`.

**Esito atteso.** `main` salva una cache per architettura con i prodotti
release; i log mostrano `Cache saved with key: release-target-…`.

### G2 — Restore read-only nel workflow Release

In `.github/workflows/release.yml`, job `packages-amd64` e `packages-arm64`:

- aggiungere `actions/cache/restore@v6` per `.docker-target/release` con la
  stessa chiave e `restore-keys` di G1, prima di `./docker/run.sh deb`;
- non aggiungere `save`: i tag non condividono cache tra loro e salvare dai tag
  consumerebbe quota inutilmente.

**Esito atteso.** Il run Release ripristina la cache di `main` e ricompila solo
ciò che è cambiato (in pratica il crate `snip-tux`).

### G3 — Verifica, misura e chiusura

- Pubblicare su `main` (dopo merge) e verificare che CI `build-amd64` e
  `build-arm64` salvino la cache; controllare con `gh cache list` che la
  dimensione totale resti ampiamente sotto 10 GB.
- Rilanciare `Release` via `workflow_dispatch` sul tag `v0.4.3`: il workflow è
  idempotente (`gh release upload --clobber`). Verificare nei log
  `Cache restored from key: release-target-…` e confrontare le durate con
  3m37s/4m06s della release 0.4.3; verificare che gli asset pubblicati siano
  invariati/migliori e che i checksum siano validi.
- Verificare il fallback con `restore-keys` (il tag 0.4.3 ha `Cargo.lock` con
  versione diversa dalla cache di main: deve comunque ripristinare la cache
  delle dipendenze).
- Controllare che un cambio di `docker/image.lock` o toolchain non riusi una
  cache incompatibile (chiave diversa).
- Aggiornare questo piano con i numeri misurati e spostarlo in
  `ai/plans/completed/` con `git mv` nel commit di chiusura.

**Esito atteso.** Release e build main misurabilmente più veloci, cache sotto
budget e asset invariati.

## Esito parziale (2026-12-29 2240)

- **G1 — fatto.** In `.github/workflows/ci.yml`, `build-amd64` e `build-arm64`
  ripristinano `.docker-target/release` con `actions/cache/restore@v6` e lo
  salvano con `actions/cache/save@v6` solo se il job riesce su
  `refs/heads/main`; la chiave usa `runner.arch`,
  `docker/image.lock` + `rust-toolchain.toml` e `Cargo.lock`, con
  `restore-keys` senza l'hash del lockfile.
- **G2 — fatto.** In `.github/workflows/release.yml`, `packages-amd64` e
  `packages-arm64` eseguono solo `actions/cache/restore@v6` con la stessa
  chiave/restore-keys; nessun salvataggio dai tag.
- **Validazione locale.** YAML valido con `yaml.safe_load`, `git diff --check`
  pulito.
- **G3 — fatto.** PR #10 mergiata in `f8c2fef`.
  - CI su `main` (run `52619836234`): cache release salvata per entrambe le
    architetture — amd64 283,227,083 B (~283 MB), arm64 274,553,280 B
    (~275 MB); `gh cache list` mostra le due entry `release-target-*` solo su
    `refs/heads/main`; uso totale cache ~1,75 GB su 10 GB.
  - Rilancio `workflow_dispatch` di `v0.4.3` (run `52620435517`): cache
    ripristinata con hit esatto in ~4 s; `packages / amd64` **2m14s** (da
    3m37s, −1m23 / −38%), `packages / arm64` **2m00s** (da 4m06s, −2m06 /
    −51%), `publish` 12s. Il tempo residuo è soprattutto pull immagine Docker
    (~54 s) e build del solo crate `snip-tux` con LTO (~50 s).
  - Asset ripubblicati e verificati: `sha256sum -c SHA256SUMS` OK su tutti e
    quattro gli asset, `.deb` `0.4.3-1`.
- **Chiusura.** Piano spostato in `ai/plans/completed/` con `git mv`.

## 4. Criteri di accettazione

- [x] CI su `main` salva `.docker-target/release` per amd64 e arm64; PR/branch
      non salvano cache proprie.
- [x] Il workflow Release ripristina la cache di `main` e non salva cache tag.
- [x] Rilancio `workflow_dispatch` di `v0.4.3` più veloce dei 3m37s/4m06s
      attuali, con asset e checksum validi.
- [x] Uso totale della cache sotto 10 GB e nessuna dipendenza nuova nel crate.

## 5. Rischi e fallback

| Rischio | Fallback |
|---|---|
| Cache `.docker-target/release` compressa troppo grande o restore lento | Escludere il target arm64 o ridurre i file cachati (solo `deps`/`build`/`.fingerprint`); misurare prima di allargare ad altri profili |
| Restore di artefatti vecchi dopo cambio dipendenze | La chiave include `Cargo.lock`; `restore-keys` ripristina solo lo stesso image/toolchain e Cargo ricompila il delta |
| Cache tag inaccessibile tra release | Salvataggio solo su `main`, restore-only sui tag; verificato nei log del rilancio |
| Runner arm64 advisory fallisce | La cache arm64 è opzionale; la release amd64 non blocca |
| Quota cache superata da vecchie entry | Eviction LRU/7 giorni; controllare `gh cache list` e rimuovere entry obsolete se necessario |

## 6. Riferimenti

- GitHub dependency caching (scope, limiti 10 GB, 7 giorni):
  <https://docs.github.com/en/actions/reference/workflows-and-actions/dependency-caching>
- `actions/cache` v6 e `cache/restore`/`cache/save`:
  <https://github.com/actions/cache>
- Workflow attuali: `.github/workflows/ci.yml`,
  `.github/workflows/release.yml`
- Misure release 0.4.3: run `52616953333`; release 0.4.2: run `52518130200`.
