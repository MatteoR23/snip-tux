# Repository APT per Snip Tux

## Stato avanzamento

- Stato: completato
- Avanzamento: 6/6 passi (100%)
- Ultimo aggiornamento: 2026-12-29 1506
- In corso: —
- Bloccato da: —
- Prossima azione: —

| Passo | Stato |
|---|---|
| A0 — Scelta hosting e prerequisiti | fatto |
| A1 — Repository APT e pubblicazione | fatto |
| A2 — Integrazione nel workflow di release | fatto |
| A3 — Documentazione e landing | fatto |
| A4 — Verifica end-to-end Debian 13 | fatto |
| A5 — Chiusura della fase | fatto |

- Data: 2026-12-29
- Timebox: 1 sessione dopo la scelta
- Fase precedente: lancio pubblico 0.4 (in corso) e release 0.4.2 (completata)
- Fase successiva: —

## 1. Obiettivo

Pubblicare un repository APT firmato per Debian 13, così che un utente possa
installare e aggiornare Snip Tux con `apt`:

```bash
sudo apt update
sudo apt install snip-tux
sudo apt upgrade
```

Il repository:

- contiene i pacchetti `.deb` già prodotti dalla pipeline di release, senza
  ricostruirli e senza toccare il container pinned di Debian 13;
- copre `Debian 13 (trixie)`, componente `main`, architetture `amd64` e
  `arm64` quando l'artefatto esiste;
- mantiene le ultime 2 release stabili con asset `.deb` (per esempio `0.4.2` e
  `0.4.1`), scelte tra le release non draft e non prerelease;
- è firmato e verificabile con una chiave pubblica dedicata, senza
  `[trusted=yes]` e senza `apt-key`;
- viene aggiornato automaticamente dal workflow di release;
- resta un canale aggiuntivo: `.deb` diretto e tarball su GitHub Releases non
  cambiano.

L'ok dell'autore deve includere la scelta di **una sola** alternativa tra A,
B, C e D descritte nella sezione 3. Senza quella scelta il piano resta pronto
e non parte l'implementazione.

## 2. Baseline misurata il 2026-12-29

| Voce | Valore |
|---|---|
| Release corrente | `v0.4.2`, release normale con `.deb` amd64 (1,7 MB) e arm64 (1,5 MB), tarball e `SHA256SUMS` |
| Build `.deb` | `./docker/run.sh deb` con `cargo-deb` nel container pinned Debian 13; nessuna directory `debian/` |
| Workflow release | `.github/workflows/release.yml`: build amd64/arm64, poi `publish` crea la release e carica gli asset |
| GitHub Pages | modalità legacy, sorgente `main:/docs`, URL `https://matteor23.github.io/snip-tux/` |
| Landing | `docs/index.html`, `.nojekyll` in `docs/`, istruzioni installazione in `docs/install.md` e README |
| Repository APT | assente |
| Chiave GPG archivio | assente |
| Branch `main` | non protetto |
| Licenza | GPL-3.0-or-later |
| Piattaforma pacchetto | solo Debian 13; floor glibc 2.41, GTK 4.18, libadwaita 1.7 |

Vincoli rilevanti di `AGENTS.md`: nessun binario generato o segreto committato,
nessuna nuova dipendenza Rust se basta lo standard, nessun cambio a ID app,
floor GTK/libadwaita, pin delle dipendenze, piattaforme supportate o metadati di
packaging.

## 3. Scelta richiesta: alternative di hosting

**Scelta approvata dall'autore: A — GitHub Pages via Actions.**

### A — GitHub Pages via Actions (consigliata)

- **URL:** `https://matteor23.github.io/snip-tux/apt/`
- **Costo e limiti:** GitHub Pages, repository pubblico; circa 1 GB di sito
  pubblicato e 100 GB/mese di banda come limiti soft; nessun account nuovo.
- **Come funziona:** si passa la sorgente Pages da legacy `main:/docs` a GitHub
  Actions. Un workflow assembla la landing da `docs/` e il repository APT in
  `/apt` a partire dagli asset `.deb` delle ultime 2 release, poi pubblica il
  sito come artifact Pages.
- **Pro:** stesso dominio e stessa landing, nessun PAT, nessun `.deb` in git.
- **Contro:** cambia la modalità di pubblicazione della landing; landing e
  repository APT vengono distribuiti insieme; il deploy va verificato prima di
  cambiare la sorgente Pages.

### B — GitHub Pages in un repository dedicato

- **URL:** `https://matteor23.github.io/snip-tux-apt/`
- **Costo e limiti:** come A; serve un secondo repository pubblico.
- **Come funziona:** il repository `snip-tux-apt` ha il proprio workflow Pages,
  attivato da un `repository_dispatch` inviato dalla release di `snip-tux` con
  un fine-grained PAT limitato a quel repository. Il workflow scarica gli asset
  `.deb` di `snip-tux`, esegue lo stesso generatore e pubblica solo il
  repository APT.
- **Pro:** isola sito e segreti APT dal repository principale; la landing su
  `main:/docs` non cambia.
- **Contro:** un repository e un PAT in più da creare, conservare e ruotare;
  due workflow accoppiati.

### C — Cloudflare Pages

- **URL:** `https://snip-tux-apt.pages.dev/` (custom domain opzionale, a carico
  dell'autore); la landing resta su GitHub Pages.
- **Costo e limiti:** piano gratuito Cloudflare Pages; banda e richieste
  statiche illimitate; 500 build/mese, 20.000 file e massimo 25 MiB per file;
  account Cloudflare e token API.
- **Come funziona:** il workflow di `snip-tux` costruisce il solo repository
  APT (landing esclusa) e lo pubblica con `wrangler pages deploy`; servono
  `CLOUDFLARE_API_TOKEN` e `CLOUDFLARE_ACCOUNT_ID`.
- **Pro:** nessun limite di banda pratico, nessun cambio alla sorgente Pages
  della landing, nessun `.deb` in git.
- **Contro:** account e token esterni; URL separato dalla landing; i termini
  del piano gratuito possono cambiare.

### D — Cloudsmith (piano Open Source)

- **URL:** dominio Cloudsmith del repository (custom domain non necessario).
- **Costo e limiti:** piano gratuito Open Source con repository pubblico,
  licenza OSS valida (GPL-3.0-or-later) e attribuzione se richiesta; limiti
  correnti dichiarati 50 GB di storage e 200 GB/mese di delivery, da verificare
  al momento dell'attivazione; account e API key.
- **Come funziona:** il workflow carica i `.deb` già costruiti tramite API/CLI
  Cloudsmith; indici, firma e hosting sono gestiti da Cloudsmith. Non servono
  chiave GPG locale, generatore di indici o sito statico.
- **Pro:** meno codice e manutenzione; nessuna gestione di chiave o hosting.
- **Contro:** dipendenza da un servizio esterno e dai suoi termini; URL di
  installazione sul dominio Cloudsmith; meno controllo su layout e chiave.

### Alternative non selezionabili in questa fase

- **Commit dei `.deb` in `docs/apt/` su `main`:** violerebbe il divieto di
  committare binari generati e farebbe crescere la storia del repository.
- **Packagecloud/Buildkite free:** free plan più stretto (2 GB storage, 10 GB
  mese) e stessi trade-off di lock-in di D.
- **OBS:** richiede packaging sorgente Debian e build sui worker OBS, fuori dal
  container pinned che garantisce il floor glibc 2.41.
- **PPA Launchpad:** solo Ubuntu, non Debian 13.
- **Archivio Debian ufficiale:** obiettivo di lungo periodo tramite RFS, non
  alternativa di hosting immediata.

## 4. Decisioni comuni (valide per qualsiasi scelta)

| Tema | Decisione |
|---|---|
| Suite | `trixie`, con `Codename: trixie`, `Components: main` |
| Architetture | `amd64` e `arm64`; se un asset manca, l'indice include solo quelle disponibili senza bloccare l'altra |
| Retention | ultime 2 release non draft/non prerelease con asset `.deb`; le release più vecchie restano su GitHub Releases ma escono dall'indice APT |
| Firma | A/B/C: chiave GPG dedicata dell'archivio, `InRelease` clearsigned e `Release.gpg` detach SHA-256; D: firma gestita da Cloudsmith |
| Chiave pubblica | A/B/C: `snip-tux-archive-keyring.gpg` e `.asc` pubblicati nella radice del repository APT, impronta in `docs/install.md` e README |
| Segreti | solo in GitHub Environment `apt-release` (o secret del repository dedicato), con deploy limitato a tag/main; mai nel repository |
| Chiave privata | generata e conservata offline dall'autore, con backup; nessuna chiave privata in CI se non come secret |
| Canali esistenti | `.deb` diretto, tarball e futura Flatpak restano invariati |
| Codice | nessun cambiamento a `src/`, `Cargo.toml`, `Cargo.lock`, metadati, ID app o packaging; nessuna nuova dipendenza Rust |
| Strumenti | script bash + strumenti Ubuntu runner (`dpkg-dev`, `apt-utils`, `gnupg`, `gzip`, `shellcheck`); nessuna modifica obbligatoria all'immagine pinned |
| Branch di lavoro | implementazione su branch dedicato; il piano è l'unico commit diretto su `main` |

## 5. Precondizioni

- L'autore fornisce la scelta **A, B, C o D** nell'ok.
- A: accesso GitHub per cambiare la sorgente Pages da `main:/docs` a GitHub
  Actions; chiave GPG e secret `APT_GPG_PRIVATE_KEY` (e passphrase, se usata)
  nell'environment `apt-release`.
- B: repository pubblico `MatteoR23/snip-tux-apt` creato con Pages abilitato;
  fine-grained PAT con permesso di dispatch sul repository, salvato come
  `APT_REPO_TOKEN` in `snip-tux`; chiave GPG e secret nel repository dedicato.
- C: account Cloudflare, progetto Pages creato, `CLOUDFLARE_API_TOKEN` con
  permesso Pages e `CLOUDFLARE_ACCOUNT_ID` nei secret di `snip-tux`.
- D: account Cloudsmith, repository APT pubblico sul piano Open Source
  approvato, API key nei secret, eventuale attribuzione nel README.
- Container Debian 13 amd64 disponibile per la verifica end-to-end (via
  Docker, senza dipendere dal compositor).
- La release `v0.4.2` (e almeno `v0.4.1` per testare l'upgrade) resta
  scaricabile da GitHub Releases.

## 6. Passi operativi

### A0 — Scelta hosting e prerequisiti

- Registrare nel piano l'alternativa scelta (A/B/C/D) e aggiornare la tabella
  di avanzamento.
- Per A/B/C: l'autore genera offline la chiave GPG dedicata dell'archivio
  (UID di progetto, senza dati personali non necessari; scadenza lunga o
  esplicita, con procedura di rotazione documentata), la salva in backup e
  carica chiave privata e passphrase nei secret dell'environment; verifica che
  il fingerprint corrisponda a quello documentato.
- Per A: preparare il workflow completo prima di cambiare la sorgente Pages;
  eseguire un deploy manuale di prova, verificare che landing e `/apt` siano
  corretti, poi cambiare la sorgente Pages a GitHub Actions.
- Per B: creare il repository dedicato, abilitare Pages via Actions, salvare
  PAT e secret, verificare che il dispatch raggiunga il workflow del repository
  dedicato.
- Per C: creare progetto Pages e token con permesso minimo; verificare il
  deploy su `pages.dev`.
- Per D: creare repository Cloudsmith, verificare i requisiti del piano Open
  Source e l'eventuale obbligo di attribuzione, salvare l'API key.
- Nessun segreto, chiave privata o token viene committato.

**Esito atteso.** Alternativa scritta nel piano, prerequisiti esterni
disponibili e verificati, nessuna modifica al repository oltre al piano.

### A1 — Repository APT e pubblicazione

**Per A/B/C (generazione locale):**

- Aggiungere `tools/apt-repo.sh` (bash, senza dipendenze Rust) che riceve una
  directory di `.deb` e una directory di output e genera:
  - `pool/main/s/snip-tux/snip-tux_<version>-1_<arch>.deb`;
  - `dists/trixie/main/binary-amd64/Packages` e `Packages.gz`;
  - `dists/trixie/main/binary-arm64/Packages` e `Packages.gz`;
  - `dists/trixie/Release` con `Origin`, `Label`, `Suite: trixie`,
    `Codename: trixie`, `Architectures: amd64 arm64`, `Components: main`,
    `Description`, `Date` e checksum;
  - `dists/trixie/InRelease` clearsigned e `dists/trixie/Release.gpg`
    detach SHA-256;
  - `snip-tux-archive-keyring.gpg` e `.asc` esportati dalla chiave pubblica.
- Usare `dpkg-scanpackages`/`apt-ftparchive` e `gpg`; compressione `gzip -9n`;
  date e input ordinati per output riproducibili il più possibile.
- Aggiungere un test headless `tests/apt-repo.sh` che costruisce un piccolo
  `.deb` fixture, genera il repository in una directory temporanea con una
  chiave di test effimera, verifica `gpgv` su `InRelease`, verifica i campi di
  `Release` e `Packages`, e prova `apt-get update`/`apt-get install` in un
  contesto Debian 13 temporaneo. Deve poter girare in CI su runner Ubuntu e
  localmente; `shellcheck` deve essere pulito.
- **A:** il workflow costruisce l'artifact Pages con `docs/` alla radice e il
  repository in `apt/`, poi usa `actions/upload-pages-artifact` e
  `actions/deploy-pages`; serve `pages: write`, `id-token: write`,
  `contents: read`. Il workflow parte sulla release e sulle modifiche a
  `docs/**` su `main`, con un unico concurrency group per Pages.
- **B:** il workflow in `snip-tux-apt` esegue `tools/apt-repo.sh` sul checkout
  pubblico di `snip-tux` e pubblica la radice `/apt` con Pages del repository
  dedicato; il workflow di `snip-tux` invia solo il dispatch con il tag.
- **C:** il workflow di `snip-tux` genera il solo sito APT e lo pubblica con
  `wrangler pages deploy` in versione pinned; la landing resta su GitHub Pages.
  Verificare che i `.deb` (circa 1,7 MB) restino sotto il limite di 25 MiB per
  file.

**Per D (Cloudsmith):**

- Aggiungere nel workflow il passaggio di upload dei `.deb` amd64/arm64 al
  repository Cloudsmith usando la CLI/API con l'API key in secret; niente
  generazione locale di indici, keyring o sito.
- Verificare che il caricamento sia ripetibile senza duplicare la stessa
  versione (replace o skip gestito esplicitamente) e che Cloudsmith firmi e
  pubblichi l'indice apt.

**Esito atteso.** Generatore/test locali verdi per A/B/C oppure upload
Cloudsmith funzionante per D; repository raggiungibile in HTTPS.

### A2 — Integrazione nel workflow di release

- In `.github/workflows/release.yml` aggiungere il job di pubblicazione APT
  dopo `publish` (`needs: publish`), senza modificare i job di build,
  `SHA256SUMS`, note o asset della release.
- Usare gli asset `.deb` della release pubblicata come sorgente di verità:
  scaricare con `gh` la release corrente e le ultime 2 release stabili (tag
  `v*`, non draft/non prerelease) e passare i pacchetti al generatore.
- Impostare permessi minimi, `environment: apt-release` per i secret di firma
  e concurrency coerente (A: group Pages condiviso con il workflow docs; B/C/D:
  group del job APT).
- Rendere il job idempotente: un rerun della release o del job deve produrre lo
  stesso indice/deploy e non corrompere il repository esistente. Un fallimento
  del job APT non deve cancellare la release GitHub già pubblicata; documentare
  come rilanciare solo il job.
- Non eseguire mai firma o deploy su `pull_request` da fork; i secret sono
  disponibili solo su tag/main e `workflow_dispatch` autorizzato.
- Verificare che `./docker/run.sh test` resti verde e che il nuovo test
  headless giri in un job CI dedicato su runner Ubuntu (pacchetti `dpkg-dev`,
  `apt-utils`, `gnupg`, `shellcheck`), senza ricostruire l'immagine pinned.

**Esito atteso.** Un tag futuro pubblica automaticamente il repository APT;
rerun sicuro e fallimenti visibili senza perdita di dati.

### A3 — Documentazione e landing

- Aggiornare `docs/install.md` con la sezione “APT repository (Debian 13)” come
  canale consigliato per Debian 13:
  - installazione della chiave in `/etc/apt/keyrings/snip-tux.gpg` tramite
    `curl` e `tee` (URL e nome file esatti della scelta);
  - riga `deb [signed-by=/etc/apt/keyrings/snip-tux.gpg] <URL> trixie main`
    in `/etc/apt/sources.list.d/snip-tux.list`;
  - `sudo apt update && sudo apt install snip-tux`, `sudo apt upgrade`,
    disinstallazione;
  - fingerprint della chiave e avvertenza di verificarlo;
  - limiti: solo Debian 13, `amd64`/`arm64`; altre distro usano tarball,
    Flatpak o build da sorgente.
- Per D usare le istruzioni di chiave/sorgente fornite da Cloudsmith e
  aggiungere l'attribuzione richiesta dal piano Open Source.
- Aggiornare le istruzioni di installazione in README e `docs/index.html` mantenendo
  il `.deb` diretto come alternativa; aggiornare eventuali comandi in
  `docs/launch/press-kit.md` se citano l'installazione.
- Non usare `apt-key` né `[trusted=yes]` nelle istruzioni.

**Esito atteso.** Un utente Debian 13 copia i comandi dalla documentazione e
installa/aggiorna con verifica della firma; la landing resta coerente.

### A4 — Verifica end-to-end Debian 13

- Eseguire un deploy reale sul canale scelto e verificare da zero in un
  container Debian 13 amd64:
  - scaricare la chiave pubblica dall'URL pubblicato e verificare il
    fingerprint;
  - `apt update`, `apt install snip-tux`, `snip-tux --doctor`;
  - con due release nel repository, installare la versione precedente e
    verificare che `apt upgrade` porti alla versione più recente;
  - verificare che `InRelease`/`Release.gpg` siano validi e che un indice
    manomesso o una firma rimossa vengano rifiutati da `apt update`;
  - ispezionare `Packages` e `Release`: suite `trixie`, component `main`,
    architetture e percorsi `Filename` corretti, `.deb` arm64 presente
    nell'indice quando l'asset esiste. Se non c'è una macchina arm64
    disponibile, verificare i metadati e documentare il limite di test.
- Per D: eseguire gli stessi controlli tramite il repository e la chiave
  Cloudsmith, verificando in più che l'upload ripetuto non duplichi la
  versione.
- Controllare via HTTPS gli URL pubblicati, la landing
  `https://matteor23.github.io/snip-tux/` e, per A, che `/apt` e la landing
  convivano senza rotture; misurare dimensione del sito e numero di file
  rispetto ai limiti dell'host.
- Registrare nel piano i comandi e gli esiti; correggere eventuali problemi
  prima della chiusura.

**Esito atteso.** Installazione, upgrade e rifiuto di indici non firmati
verificati su Debian 13; landing e repository pubblici raggiungibili.

### A5 — Chiusura della fase

- Spuntare tutti i criteri di accettazione, aggiornare la tabella di
  avanzamento e portare `Stato` a `completato`.
- Spostare il piano in `ai/plans/completed/` con `git mv` nello stesso commit
  di chiusura.
- Eseguire `./docker/run.sh test` prima del commit finale.

**Esito atteso.** Piano chiuso e archiviato, repository APT attivo e
documentato.

## 7. Criteri di accettazione

- [ ] Alternativa scelta (A/B/C/D) registrata nel piano e prerequisiti esterni
      completati.
- [ ] Repository APT pubblico raggiungibile in HTTPS e firmato: `InRelease` e
      `Release.gpg` verificati con la chiave pubblicata per A/B/C, firma
      Cloudsmith verificata per D; nessun `[trusted=yes]`.
- [ ] Su Debian 13 amd64: `apt update`, `apt install snip-tux` e `apt upgrade`
      da una release precedente funzionano; `snip-tux --doctor` è eseguito.
- [ ] Indici APT con suite `trixie`, component `main` e architetture `amd64` e
      `arm64` per le release che hanno entrambi gli asset; retention sulle
      ultime 2 release stabili.
- [ ] Un indice manomesso o non firmato viene rifiutato da `apt update`
      (A/B/C) o il pacchetto Cloudsmith non valido viene rifiutato (D).
- [ ] Il workflow di release pubblica automaticamente il repository APT; un
      rerun è idempotente e un fallimento APT non corrompe il repository né
      cancella la release GitHub.
- [ ] `docs/install.md`, README e landing riportano i comandi corretti con
      `signed-by` e fingerprint (o istruzioni Cloudsmith + attribuzione); la
      landing `https://matteor23.github.io/snip-tux/` resta online.
- [ ] Nessun `.deb`, chiave privata o segreto committato; nessuna modifica a
      `src/`, dipendenze Rust, metadati o packaging; `./docker/run.sh test`
      verde e test headless del generatore verde dove applicabile.
- [ ] Piani e documentazione aggiornati; piano spostato in
      `ai/plans/completed/` con `git mv`.

## 8. Rischi e fallback

| Rischio | Fallback |
|---|---|
| A rompe la landing cambiando la sorgente Pages | Primo deploy completo verificato prima del cambio; ripristino immediato della sorgente legacy `main:/docs` |
| Limiti di banda o dimensione di GitHub Pages | Retention a 2 release e monitoraggio; passaggio all'alternativa C (Cloudflare Pages) senza cambiare il formato del repository |
| Perdita, scadenza o compromissione della chiave GPG | Backup offline; procedura di rotazione con nuova chiave pubblicata, periodo di sovrapposizione e revoca della vecchia; documentazione aggiornata |
| Secret esposti o usati da fork | Secret solo nell'environment `apt-release`, deploy solo su tag/main, nessuna firma su PR; permessi minimi |
| Asset arm64 mancante o fallito | Pubblicare comunque amd64 e omettere arm64 da quell'indice senza bloccare la release |
| Rerun della release duplica o sovrascrive male | Job idempotente con download dagli asset della release; Cloudsmith con replace/skip esplicito; test di rerun documentato |
| Termini Cloudsmith cambiano o piano OSS non approvato | Verifica prima di A1; fallback ad A o C |
| Token Cloudflare/PAT compromesso | Token con permesso minimo e scadenza, rotazione documentata; revoca immediata |
| Conflitto tra deploy docs e deploy release | Concurrency group unico e deploy atomico; il sito precedente resta online finché il nuovo non è pronto |

## 9. Fuori perimetro

- Pubblicazione ufficiale nell'archivio Debian, PPA Ubuntu, OBS, AUR, COPR,
  Nixpkgs, Snap o AppImage.
- Modifiche al codice dell'applicazione, al formato dei pacchetti o ai canali
  di release esistenti.
- Deploy su un server VPS o infrastruttura a pagamento.
- Custom domain a pagamento (opzionale solo per C/D, a carico dell'autore).

## 10. Riferimenti

- `.github/workflows/release.yml`
- `docs/install.md`, `docs/index.html`, `README.md`
- `docker/Dockerfile`, `docker/entrypoint.sh` (`cmd_deb`)
- `ai/plans/2026-12-09_2358_lancio-pubblico-0-4.md`
- GitHub Pages: <https://docs.github.com/pages>
- GitHub Pages con Actions: <https://docs.github.com/pages/getting-started-with-github-pages/configuring-a-publishing-source-for-your-github-pages-site>
- Cloudflare Pages limits: <https://developers.cloudflare.com/pages/platform/limits/>
- Cloudsmith pricing: <https://cloudsmith.com/pricing>

## 11. Esito parziale (2026-12-29 1502)

- **Scelta:** A — GitHub Pages via Actions.
- **A0 — fatto.** Chiave GPG dedicata dell'archivio generata offline
  (`Snip Tux Archive <apt@snip-tux.invalid>`, impronta
  `DF7D A55F 2F04 0560 C70A  7C77 DEAB CE5A F64F 2B04`); chiave privata caricata
  nel secret `APT_GPG_PRIVATE_KEY` dell'environment `apt-release`, con branch
  policy limitata a `main`; backup locale tenuto fuori dal repository. La
  sorgente Pages resta da cambiare a GitHub Actions dopo il merge.
- **A1 — fatto.** `tools/apt-repo.sh` genera pool, `Packages`/`Packages.gz`,
  `Release`, `InRelease`, `Release.gpg` e keyring pubblico; test headless in
  `tests/apt-repo.sh` con pacchetti fixture, `gpgv`, `apt-get update`,
  simulazione install, download e indice manomesso rifiutato. Provato anche su
  `.deb` reali di `v0.4.1` e `v0.4.2`: sito locale 7,5 MB, 13 file.
- **A2 — fatto.** Il deploy è in `.github/workflows/pages.yml` con trigger
  `workflow_run` dopo `Release` (e su push `docs/**` o dispatch), non in un job
  di `release.yml`: l'environment `github-pages` esiste già con branch policy
  `main`/`gh-pages` e `workflow_run` gira nel contesto del branch di default,
  quindi evita di aggiungere un job al workflow di release e lascia invariati
  release e asset. Il job usa l'environment `apt-release`, raccoglie le ultime
  due release stabili con `.deb` e pubblica landing + `/apt` come artifact
  Pages; deploy idempotente con concurrency group `pages`. Aggiunto il job CI
  `apt-repo` per shellcheck e test.
- **A3 — fatto.** Aggiornati `docs/install.md`, README, `docs/index.html`,
  `docs/launch/press-kit.md` con i comandi `signed-by` e l'impronta della
  chiave; aggiunto `docs/apt-repository.md` con layout, firma, rotazione e
  comandi di verifica locali.
- **A4 — in corso.** Verifiche locali di generatore, firma, selezione release,
  sito e YAML completate; nessuna modifica a `src/`, `Cargo.toml` o
  `Cargo.lock`, quindi la suite Docker non è stata eseguita su indicazione
  dell'autore. Manca il deploy pubblico dopo merge, il cambio della sorgente
  Pages a GitHub Actions e la prova `apt install`/`apt upgrade` da URL
  pubblico su Debian 13.
- **A5 — da fare.**

## 12. Esito finale (2026-12-29 1506)

- **Merge e deploy:** PR #6 mergiata in `0b4d4a7`; sorgente GitHub Pages
  cambiata da legacy `main:/docs` a GitHub Actions. Il primo deploy è stato
  sovrascritto dal vecchio `pages-build-deployment` rimasto in coda; rilanciato
  il workflow Pages (run `52537049219`, build e deploy verdi), il sito pubblico
  serve landing e `/apt/`.
- **Verifica pubblica:** tutti gli URL restituiscono 200
  (`https://matteor23.github.io/snip-tux/` e `/apt/` con keyring, `InRelease`,
  `Release`, indici `amd64`/`arm64` e pacchetto); `gpgv` conferma
  `Good signature` dalla chiave con impronta
  `DF7D A55F 2F04 0560 C70A  7C77 DEAB CE5A F64F 2B04`.
- **Indici:** `Packages` amd64 e arm64 contengono `0.4.1-1` e `0.4.2-1`,
  suite `trixie`, component `main`.
- **Prova Debian 13 reale:** in container `debian:trixie` pulito,
  `apt-cache policy` vede candidate `0.4.2-1` dal repository; installato
  `snip-tux=0.4.1-1`, eseguito `apt-get upgrade` a `0.4.2-1`,
  `snip-tux --doctor` riporta versione `0.4.2` e configurazione valida.
- **Firma e sicurezza:** test headless con indice manomesso rifiutato,
  `shellcheck` pulito, `apt-repo` CI verde; nessun `.deb`, segreto o chiave
  privata nel repository. Backup della chiave privata conservato fuori dal
  repository con permessi 600.
- **Chiusura:** piano portato a `completato` e spostato in
  `ai/plans/completed/` con `git mv` nello stesso commit.
