# Automazione del processo di release

## Stato avanzamento

- Stato: completato
- Avanzamento: 4/4 passi (100%)
- Ultimo aggiornamento: 2026-12-29 2252
- In corso: —
- Bloccato da: —
- Prossima azione: —

| Passo | Stato |
|---|---|
| R1 — Script di release e test | fatto |
| R2 — Workflow PR di release, draft e pin | fatto |
| R3 — Action pinnate a SHA e documentazione | fatto |
| R4 — Verifica, registro e chiusura | fatto |

- Data: 2026-12-29
- Timebox: 1 sessione
- Fase precedente: lancio pubblico 0.4 e cache GitHub Actions (in corso)
- Fase successiva: —

## 1. Obiettivo

Eliminare le modifiche manuali prima e dopo ogni release. Il rilascio parte
da Actions con la sola scelta del tipo di bump, genera una PR di release con
versione, note dai Conventional Commit, metainfo, man page e riferimenti
versionati; dopo il merge il workflow tagga, costruisce, pubblica come bozza e
rende immutabile la release, quindi aggiorna i pin di packaging.

Le note di rilascio nascono dal log dei commit, non da file scritti a mano.

## 2. Decisioni

- **PR di release con merge umano.** `prepare-release.yml` apre o aggiorna
  `release/vX`; il merge su `main` è il gate di release.
- **Script interno in Python stdlib.** `tools/release.py` con sottocomandi
  `prepare`, `notes`, `pin`. Nessuna action o dipendenza nuova per le note;
  il repository usa già Python stdlib in `tools/third-party-licenses.py`.
- **Note dai Conventional Commit.** Includere `feat`, `fix`, `perf`, `revert`
  e breaking change (`!` o `BREAKING CHANGE:`); escludere merge commit,
  `docs`, `chore`, `ci`, `test`, `style`, `refactor`, `build`. Raggruppare in
  Features, Fixes, Performance, Reverts, Breaking changes.
- **Un solo workflow per tag, build e pubblicazione.** Il tag creato con
  `GITHUB_TOKEN` non avvia un altro workflow: `release.yml` rileva la versione
  non ancora taggata su `main`, crea il tag e costruisce nello stesso run.
- **Draft release e release immutabili.** Creare la bozza, caricare `.deb`,
  tarball e `SHA256SUMS`, poi pubblicare. Rimuovere `--clobber`: una release
  pubblicata non si modifica. Se esiste già una release pubblicata il job si
  ferma; una bozza esistente può essere completata e pubblicata.
- **Pin packaging automatico.** Dopo la pubblicazione, `pin` calcola lo sha256
  dell'archivio del tag, aggiorna `pkgver`/`sha256sums` in
  `packaging/arch/PKGBUILD` e `tag`/`commit` nel manifest Flatpak, e committa
  `chore(release): pin the X archive` su `main` (con rebase se `main` è
  avanzato). Il README Flatpak non viene riscritto automaticamente: le sue
  note di verifica sono un registro umano.
- **Action pinnate a commit SHA completo** in tutti i workflow, con commento
  della versione; Dependabot `github-actions` già configurato le aggiorna.
- **Nessuna modifica a codice Rust, dipendenze del crate, immagine Docker,
  app ID o metadati di packaging oltre ai pin automatici.** Il packaging
  resta invariato come formato.

## 3. Precondizioni

- `main` deve accettare il push del commit di pin da Actions; in alternativa
  serve un token GitHub App/PAT nel secret del workflow.
- Abilitare **Immutable releases** nelle impostazioni GitHub del repository
  (operazione manuale dell'autore). Il workflow è già compatibile.
- La policy existente su arm64 resta best effort: un fallimento arm64 non
  blocca la release amd64.

## 4. Passi operativi

### R1 — Script di release e test

Creare `tools/release.py`:

- `notes --from REF --to REF --version X`: legge `git log --no-merges`,
  filtra i tipi visibili, estrae scope, breaking change e descrizione, produce
  Markdown con sezioni raggruppate e link al confronto GitHub;
- `prepare --version X`: valida la versione rispetto all'ultimo tag, aggiorna
  `Cargo.toml`, `Cargo.lock`, metainfo AppStream (nuovo `<release>` prima dei
  precedenti, con escape XML), `data/snip-tux.1`, `README.md`,
  `docs/install.md`, `docs/index.html`, `docs/launch/press-kit.md` e
  `docs/releases/X.md`;
- `pin --tag vX --commit SHA --archive PATH`: calcola lo sha256 e aggiorna
  `PKGBUILD` e manifest Flatpak;
- `bump --bump patch|minor|major`: calcola la versione dall'ultimo tag e
  stampa la nuova versione;
- validazione: versione già taggata, note vuote o commit non convenzionali
  nei tipi visibili falliscono con messaggio chiaro; nessun file parziale se
  la validazione fallisce.

Aggiungere test `unittest` con fixture in `tests/release_test.py` e integrarli
in CI. I test coprono parsing, escaping XML, esclusione dei tipi interni,
breaking change, aggiornamento file e pin.

### R2 — Workflow PR di release, draft e pin

- Nuovo `.github/workflows/prepare-release.yml`:
  - `workflow_dispatch` con input `bump` (`patch`, `minor`, `major`);
  - calcola la versione, esegue `prepare`, crea il branch `release/vX`,
    committa `chore(release): prepare X`, pusha e apre/aggiorna la PR con
    `gh pr create`; rifiuta se il tag esiste già;
  - permissions `contents: write`, `pull-requests: write`.
- Riscrivere `.github/workflows/release.yml`:
  - trigger su push `main` (più `workflow_dispatch` per riparare una bozza o
    un tag esistente);
  - job `detect`: legge la versione in `Cargo.toml`; se il tag `vX` non esiste
    crea il tag sul commit corrente e lo espone come output; se esiste già e
    non c'è release/bozza da completare, esce senza pubblicare;
  - build amd64/arm64 sul tag/SHA come oggi, con cache read-only;
  - publish: verifica tag/versione, genera `SHA256SUMS`, crea la release
    **bozza** con le note generate dal tag (stesso script), carica gli asset,
    poi pubblica; niente `--clobber`; se la release è già pubblicata fallisce
    senza modificarla;
  - pin: dopo la pubblicazione, scarica l'archivio del tag, esegue `pin` e
    committa/pusha su `main`; conflitto o push rifiutato falliscono con
    messaggio chiaro.
- Mantenere il nome workflow `Release` così `pages.yml` continua a partire via
  `workflow_run`.

### R3 — Action pinnate a SHA e documentazione

- Sostituire tutti gli `uses: owner/action@vN` in `.github/workflows/*.yml`
  con lo SHA completo della release, aggiungendo il commento `# vN`.
- Documentare il flusso in `CONTRIBUTING.md` (commit visibili nelle note) e
  in `AGENTS.md`/`packaging/README.md` dove serve; aggiornare la checklist di
  lancio solo se necessario.
- Verificare che Dependabot `github-actions` aggiorni gli SHA con commento.

### R4 — Verifica, registro e chiusura

- Eseguire test Python, `shellcheck`/validazione YAML e `python3 -m py_compile`.
- Eseguire un dry-run locale di `notes`/`prepare` su un tag esistente in un
  worktree temporaneo e verificare il diff generato, senza toccare `main`.
- Verificare `./docker/run.sh check-assets` sul metainfo generato e
  `./docker/run.sh pkgbuild`.
- Registrare esito e deviazioni nel piano; al termine spostarlo in
  `ai/plans/completed/` con `git mv` nel commit di chiusura.

## 5. Criteri di accettazione

- [x] Esiste un solo comando manuale (scegliere `bump` e lanciare
      `prepare-release.yml`); il merge della PR pubblica la release.
- [x] Nessun file di versione, metainfo, man page, note o packaging viene
      modificato a mano prima o dopo la release.
- [x] Le note della release sono generate dai Conventional Commit del range
      dall'ultimo tag e compaiono in `docs/releases/<ver>.md`, nel corpo della
      release e nel metainfo AppStream.
- [x] La release nasce come bozza, riceve tutti gli asset e `SHA256SUMS`, poi
      viene pubblicata; nessun `--clobber`.
- [x] Dopo la pubblicazione `PKGBUILD` e manifest Flatpak sono aggiornati
      automaticamente.
- [x] `tag`/versione diversi, versione già taggata, note vuote e release già
      pubblicata falliscono con errore chiaro.
- [x] Tutte le action dei workflow sono pinnate a SHA completo.
- [x] Test dello script verdi; YAML validi; nessuna dipendenza nuova nel
      crate e nessuna modifica al codice Rust.

## Esito (2026-12-29 2252)

- **R1 — fatto.** `tools/release.py` implementa `bump`, `notes`, `prepare` e
  `pin` con solo stdlib; `tests/test_release.py` copre parsing, escaping XML,
  tipi esclusi, breaking change, bump, versioni già taggate, note vuote, commit
  non convenzionali e pin. Test verdi (3 test) e integrati nel job CI
  `apt-repository`.
- **R2 — fatto.** `prepare-release.yml` apre/aggiorna la PR `release/vX`;
  `release.yml` rileva la versione, crea il tag nello stesso run, costruisce
  amd64/arm64, pubblica una bozza con asset e `SHA256SUMS`, poi la rende
  pubblica e pinna packaging su `main`. Rimossi `--clobber` e il trigger su
  tag; il nome `Release` resta per `workflow_run` di Pages.
- **R3 — fatto.** Tutti gli `uses` dei workflow sono pinnati a SHA completo con
  commento versione; documentati flusso e regole note in `CONTRIBUTING.md`,
  `AGENTS.md`, `packaging/README.md` e `packaging/flatpak/README.md`.
- **R4 — fatto.** `./docker/run.sh test` verde (202 test Rust, asset validati);
  dry-run reale di `prepare` e `pin` in worktree temporaneo; `appstreamcli`
  valida il nuovo metainfo; YAML dei workflow validi con `yaml.safe_load`.
  Deviazione: `./docker/run.sh pkgbuild` fallisce già su `main` per warning
  ShellCheck preesistenti nel `PKGBUILD` (SC2148/SC2034/SC2164/SC2154), non
  introdotti da questa fase e non corretti qui.
- **Prerequisiti operativi rimasti all'autore:** abilitare Immutable releases
  nelle impostazioni GitHub e assicurare che Actions possa pushare su `main`
  per il commit di pin (o configurare un token App/PAT).

## 6. Rischi e fallback

| Rischio | Fallback |
|---|---|
| `main` protetto blocca il push del pin | Aprire automaticamente una PR di pin da mergiare, oppure configurare un token GitHub App |
| `GITHUB_TOKEN` non avvia altri workflow | Tutto il ciclo tag/build/publish è nello stesso workflow `release.yml` |
| Release immutabili impediscono un rerun dopo pubblicazione | Il job si ferma senza modificare gli asset; per correzioni si pubblica una nuova versione |
| arm64 non disponibile | Resta best effort come oggi; la bozza pubblica gli asset disponibili |
| Commit non convenzionali o note vuote | Lo script fallisce in preparazione, prima di taggare |
| `main` avanza durante build/publish | Il job di pin fa fetch/rebase prima del push e fallisce chiaramente su conflitto |

## 7. Riferimenti

- GitHub Docs, automatically generated release notes:
  <https://docs.github.com/en/repositories/releasing-projects-on-github/automatically-generated-release-notes>
- GitHub Docs, triggering a workflow con `GITHUB_TOKEN`:
  <https://docs.github.com/en/actions/how-tos/write-workflows/choose-when-workflows-run/trigger-a-workflow>
- GitHub Docs, immutable releases:
  <https://docs.github.com/en/code-security/concepts/supply-chain-security/immutable-releases>
- GitHub Docs, secure use / SHA pinning:
  <https://docs.github.com/en/actions/reference/security/secure-use>
- Conventional Commits 1.0.0: <https://www.conventionalcommits.org/en/v1.0.0/>
- Keep a Changelog 2.0.0: <https://keepachangelog.com/en/2.0.0/>
