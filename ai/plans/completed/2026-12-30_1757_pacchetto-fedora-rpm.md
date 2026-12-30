# Pacchetto RPM per Fedora

## Stato avanzamento

- Stato: completato
- Avanzamento: 4/4 passi (100%)
- Ultimo aggiornamento: 2026-12-30 1842
- In corso: —
- Bloccato da: —
- Prossima azione: —

| Passo | Stato |
|---|---|
| F1 — Specifica RPM, tessdata Fedora e test | fatto |
| F2 — Target `rpm` nell'immagine e strumenti | fatto |
| F3 — Release, note e documentazione | fatto |
| F4 — Verifica, registro e chiusura | fatto |

- Data: 2026-12-30
- Timebox: 1-2 sessioni
- Fase precedente: automazione release (completata)
- Fase successiva: —

## Obiettivo

La pipeline di release deve creare e pubblicare anche un pacchetto RPM per
Fedora 42+, per `x86_64` e `aarch64`, insieme al `.deb` e al tarball:

```text
snip-tux-<version>-1.x86_64.rpm
snip-tux-<version>-1.aarch64.rpm
```

Il pacchetto deve installare lo stesso binario e gli stessi asset degli altri
canali, dichiarare le dipendenze con i nomi dei pacchetti Fedora e rendere
funzionante anche l'OCR. Oggi `src/editor/ocr.rs` cerca tessdata in
`/usr/share/tesseract-ocr/5/tessdata`, `/usr/share/tesseract-ocr/4.00/tessdata`,
`/usr/share/tessdata` e `/usr/local/share/tessdata`; su Fedora i language pack
lo installano in `/usr/share/tesseract/tessdata`, quindi senza questo percorso
l'OCR non trova i dati anche con il pacchetto RPM installato.

La lista dei candidati deve inoltre essere esposta tramite la variabile
d'ambiente `TESSDATA_CANDIDATES` (percorsi separati da `:`), così un utente o un
packaging può indicare directory aggiuntive senza ricompilare. `TESSDATA_PREFIX`
resta l'override standard di Tesseract con precedenza.

Il canale resta un asset diretto di GitHub Releases, come il `.deb` diretto e
il tarball: nessun repository dnf, COPR o firma GPG in questa fase.

## Decisioni

| Tema | Decisione | Motivo |
|---|---|---|
| Ambiente di build | Fallback attivato: `.deb`, tarball e test restano nell'immagine Debian 13; l'RPM è costruito in una seconda immagine Fedora 42 fissata by digest (`docker/fedora/Dockerfile`), con Rust 1.85.1 e librerie Fedora native | Il binario Debian linka `libtesseract.so.5`, mentre Fedora fornisce `libtesseract.so.5.5`: l'RPM Debian non parte su Fedora. Fedora 42 mantiene glibc 2.41, GTK 4.18 e libadwaita 1.7 |
| Contenuto dello spec | `packaging/rpm/snip-tux.spec` impacchetta il binario release e gli asset già compilati | Nessuna seconda compilazione Rust e nessuna duplicazione di sorgenti o cache cargo nella release |
| Dipendenze RPM | `AutoReqProv: no` e Requires espliciti: `gtk4 >= 4.18`, `libadwaita >= 1.7`, `gtk4-layer-shell`, `tesseract-libs`, `leptonica`, `glibc >= 2.41`; `Recommends: tesseract-langpack-eng, tesseract-langpack-ita` | Evita dipendenze generate dall'rpmbuild Debian e usa i nomi Fedora corretti; `leptess` linka `libtesseract`, quindi serve `tesseract-libs`, non il comando `tesseract` |
| Formato e nome | `Release: 1` senza `.fcXX`, RPM v4, nome deterministico `snip-tux-<version>-1.<arch>.rpm` | Un solo artefatto generico per Fedora 42+, costruito su Debian; Fedora 42+ legge RPM v4 |
| Versione nello spec | Lo spec usa `Version: %{snip_version}`; il target `rpm` passa la versione letta da `Cargo.toml` con `--define "snip_version ..."`, senza aggiornamenti di versione sparsi in `prepare` | La versione della release è un concetto del tag/GitHub portato da `Cargo.toml`; lo spec non ne duplica una copia da tenere allineata |
| Tessdata Fedora | Confermato dall'autore: aggiornare la costante `TESSDATA_CANDIDATES` esistente aggiungendo `/usr/share/tesseract/tessdata`; non passare a `LepTess::new(None, ...)` né usare `TessBaseAPIGetDatapath` in questa fase; aggiornare i messaggi OCR/`--doctor` con i nomi dei pacchetti Debian e Fedora | Il pacchetto RPM deve rendere l'OCR utilizzabile senza variabili d'ambiente manuali; `--doctor` e il controllo delle lingue mancanti hanno comunque bisogno di scoprire la directory prima di inizializzare Tesseract |
| Env tessdata | Esporre la lista anche come `TESSDATA_CANDIDATES`: voci separate da `:`, voci vuote ignorate; se impostata e non vuota sostituisce la lista compilata, altrimenti si usa quella compilata; `TESSDATA_PREFIX` resta il primo override | Permette di aggiungere o riordinare directory di tessdata senza ricompilare, mantenendo il comportamento standard di Tesseract |
| Architetture | `x86_64` bloccante, `aarch64` best effort come il resto della release | Coerente con la policy attuale dei runner arm64 |
| Immagine e pin | Pubblicare e pinnare due immagini: `docker/image.lock` (Debian 13) e `docker/fedora/image.lock` (Fedora 42); `./docker/run.sh rpm` usa la seconda e un target dir separato `.docker-target/fedora` | Docker resta la fonte di verità; un'immagine non ancora pinnata deve far fallire presto, non a metà release |

## Precondizioni

- `./docker/run.sh test` verde sul commit di partenza.
- Ok esplicito dell'autore al piano.
- Dopo la modifica delle Dockerfile, il workflow Image deve pubblicare e
  pinnare entrambe le immagini: `release.yml` usa i digest in
  `docker/image.lock` e `docker/fedora/image.lock`. In locale
  `./docker/run.sh image` costruisce `snip-tux-local:dev` e
  `snip-tux-local:fedora`; per l'RPM si usa
  `SNIP_TUX_FEDORA_IMAGE=snip-tux-local:fedora ./docker/run.sh rpm`.
- Un ambiente Fedora 42+ (container o host) per verificare installazione,
  dipendenze e `--doctor`; l'host di sviluppo attuale è Fedora 45.
- Restano validi i vincoli: nessuna dipendenza nuova nel crate, nessun bump
  delle crate fissate, API floor GTK 4.18 / libadwaita 1.7 invariato, app ID e
  piattaforme supportate invariati.

## Passi operativi

### F1 — Specifica RPM, tessdata Fedora e test

- Creare `packaging/rpm/snip-tux.spec`:
  - `Name: snip-tux`, `Version:` allineata a `Cargo.toml`, `Release: 1`,
    `Summary`, `License: GPL-3.0-or-later`, `URL` del progetto;
  - `AutoReqProv: no`, Requires e Recommends espliciti con i nomi Fedora;
  - `%global debug_package %{nil}` e configurazione che eviti script/brp non
    adatti alla build su Debian;
  - `%install` installa il binario in `%{_bindir}`, desktop entry, metainfo,
    icona, man page, `config.toml.example`, `LICENSE` in
    `/usr/share/licenses/snip-tux/`, `README.md` e
    `THIRD-PARTY-LICENSES.md` in `/usr/share/doc/snip-tux/`;
  - `%files` elenca gli stessi asset del `.deb`, senza script di maintainer e
    senza schema GSettings.
- Aggiornare `src/editor/ocr.rs` (decisione confermata dall'autore il
  2026-12-30: modifica minima alla lista esistente, senza refactor su
  `LepTess::new(None, ...)` o `TessBaseAPIGetDatapath`):
  - aggiungere `/usr/share/tesseract/tessdata` a `TESSDATA_CANDIDATES`;
  - esporre la lista come variabile d'ambiente `TESSDATA_CANDIDATES`:
    percorso separato da `:` con `std::env::split_paths`, voci vuote ignorate;
    se impostata e non vuota sostituisce la lista compilata, altrimenti si usa
    quella compilata; `TESSDATA_PREFIX` resta il primo override;
  - isolare il parsing/la risoluzione in una funzione pura testabile senza
    mutare l'ambiente globale nei test paralleli; coprire lista multi-voce,
    voci vuote, override della lista compilata e precedenza di
    `TESSDATA_PREFIX`;
  - aggiornare i messaggi di errore per indicare i language pack sia Debian
    (`tesseract-ocr-<lang>`) sia Fedora (`tesseract-langpack-<lang>`), senza
    cambiare il comportamento di Debian;
  - aggiornare il commento sui percorsi e aggiungere un test unitario che
    protegga il percorso Fedora.
- Aggiornare `src/main.rs` per il messaggio `tessdata=missing` del `--doctor`
  con riferimenti validi anche su Fedora.
- Lo spec non contiene una versione cablata: `cmd_rpm` passa
  `--define "snip_version $(crate_version)"` a `rpmbuild`; non modificare
  `tools/release.py prepare` per lo spec.

### F2 — Target `rpm` nell'immagine e strumenti

- Creare `docker/fedora/Dockerfile` da Fedora 42 fissata by digest, con Rust
  1.85.1, rustfmt/clippy, sviluppo GTK/libadwaita/gtk4-layer-shell,
  tesseract/leptonica, clang, `rpm-build`, e utente uid 1000; il target `rpm`
  compila il binario nella stessa immagine, quindi linka le librerie Fedora.
- Aggiornare `docker/run.sh`:
  - instradare `rpm` a `docker/fedora/image.lock` o
    `SNIP_TUX_FEDORA_IMAGE`, e gli altri target a `docker/image.lock` /
    `SNIP_TUX_IMAGE`;
  - usare `/build/.docker-target/fedora` per l'RPM e
    `/build/.docker-target` per Debian;
  - costruire entrambe le immagini con `./docker/run.sh image`.
- Aggiungere `cmd_rpm` in `docker/entrypoint.sh`:
  - esegue `cmd_build` e prepara un `_topdir` temporaneo con lo spec e i file
    già compilati, più un rpmdb temporaneo;
  - invoca `rpmbuild -bb` per l'architettura corrente (`x86_64`/`aarch64`),
    passando `snip_version` da `Cargo.toml`, con output in
    `dist/snip-tux-<version>-1.<arch>.rpm`;
  - non lascia directory temporanee e non modifica `packaging/rpm/` durante la
    build.
- Aggiungere il target `rpm` a `justfile`, `docker/README.md`, `AGENTS.md` e
  `.gitignore` (`*.rpm`).
- Aggiornare `.github/workflows/image.yml` per costruire, verificare e pinnare
  anche l'immagine Fedora (`snip-tux-fedora-dev`), con il lock in
  `docker/fedora/image.lock`.
- Aggiornare `docker/README.md` con le due immagini, i due lock e i comandi
  locali.

### F3 — Release, note e documentazione

- In `.github/workflows/release.yml`:
  - nei job `packages-amd64` e `packages-arm64`, eseguire anche
    `./docker/run.sh rpm` dopo `deb` e `tarball`;
  - includere `./*.rpm` in `SHA256SUMS` nel job `publish`;
  - gli asset di `dist/*` vengono già caricati nella bozza; verificare che
    l'RPM compaia nella release senza `--clobber`.
- In `tools/release.py notes_markdown` aggiungere la sezione Fedora 42+ con:
  - `sudo dnf install ./snip-tux-<version>-1.x86_64.rpm`;
  - `snip-tux --doctor`;
  - nota che il pacchetto è per Fedora 42+.
- Aggiornare la documentazione:
  - `README.md`: sezione Fedora 42+ con installazione da RPM e uninstall;
  - `docs/install.md`: sezione Fedora 42+, dipendenze Fedora, rimozione con
    `sudo dnf remove snip-tux`, nota sul floor glibc 2.41;
  - `docs/platform-support.md`: riga OCR/tessdata con il percorso Fedora e
    supporto Fedora 42+;
  - `data/snip-tux.1`: documentare `TESSDATA_PREFIX` e `TESSDATA_CANDIDATES`
    nella sezione ENVIRONMENT;
  - `packaging/README.md`: riga `Fedora .rpm` nella tabella, sezione Fedora con
    build, dipendenze e limiti; aggiornare la frase sulle dipendenze per
    includere `tesseract-libs`/`gtk4-layer-shell`;
  - `docker/README.md` e `AGENTS.md`: comando `rpm` e strumento `rpmbuild`.
- Verificare che `tools/release.py prepare` aggiorni già i riferimenti
  versionati in `README.md` e `docs/install.md`; in `tests/test_release.py`
  controllare la sezione Fedora nelle note generate senza cablare versioni
  aggiuntive.

### F4 — Verifica, registro e chiusura

- Eseguire `./docker/run.sh test`: fmt, clippy, test Rust (incluso il nuovo
  test tessdata), asset e harness X11 invariati.
- Eseguire `python3 -m py_compile tools/release.py tests/test_release.py` e
  `python3 -m unittest tests/test_release.py`.
- Costruire l'RPM con `./docker/run.sh rpm` (immagine locale se il digest
  pubblico non contiene ancora `rpmbuild`) e controllare:
  - `rpm -qip` per nome, versione, licenza, architettura e descrizione;
  - `rpm -qpR` per le dipendenze Fedora e nessuna dipendenza Debian;
  - `rpm -qlp` per l'elenco completo degli asset e nessun file temporaneo;
  - estrazione con `rpm2cpio`/`cpio` per confrontare binario e asset con il
    tarball.
- Su Fedora 42+ (host Fedora 45 o container pulito) installare l'RPM con
  `sudo dnf install ./snip-tux-<version>-1.x86_64.rpm`, eseguire
  `snip-tux --doctor` e verificare che `tessdata` trovi
  `/usr/share/tesseract/tessdata` e che l'installazione/rimozione con dnf sia
  pulita; registrare l'esito nel piano.
- Verificare YAML dei workflow con `python3 -c 'import yaml; ...'` o
  equivalente disponibile e controllare che `SHA256SUMS` includa l'RPM.
- Aggiornare stato, esito e deviazioni; al termine spostare il piano in
  `ai/plans/completed/` con `git mv` nel commit di chiusura.

## Criteri di accettazione

- [x] `./docker/run.sh rpm` produce un RPM valido per `x86_64` (e `aarch64` sul
      runner arm64) con binario e stessi asset del `.deb`.
- [x] I metadati RPM dichiarano `GPL-3.0-or-later`, la versione letta da
      `Cargo.toml` a build time e dipendenze Fedora corrette; `rpm -qpR` non
      mostra dipendenze Debian o soname non risolti.
- [x] L'OCR trova `/usr/share/tesseract/tessdata` su Fedora; il test unitario
      copre il percorso e i messaggi indicano i pacchetti Fedora.
- [x] `TESSDATA_CANDIDATES` è configurabile via ambiente con voci separate da
      `:`, sostituisce la lista compilata quando impostata e non vuota, e
      `TESSDATA_PREFIX` continua ad avere la precedenza; i test coprono i casi.
- [x] `release.yml` costruisce l'RPM su amd64 e, best effort, arm64, lo carica
      nella release e lo include in `SHA256SUMS`; le note di release spiegano
      l'installazione su Fedora 42+.
- [x] `README.md`, `docs/install.md`, `docs/platform-support.md`,
      `packaging/README.md`, `docker/README.md`, `AGENTS.md` e `justfile` sono
      aggiornati.
- [x] `./docker/run.sh test` è verde e warning-free; i test Python della release
      sono verdi; nessuna dipendenza crate nuova, nessun bump delle crate
      fissate, API floor GTK 4.18 / libadwaita 1.7 e app ID invariati.
- [x] Le immagini sono definite e testate in locale (`snip-tux-local:dev` e
      `snip-tux-local:fedora`); il workflow Image pubblica e pinna entrambi i
      digest al merge su `main`. L'RPM installato su Fedora arriva a
      `snip-tux --doctor` con `/usr/share/tesseract/tessdata`.
- [x] Il piano è aggiornato e spostato in `ai/plans/completed/` nel commit di
      chiusura.

## Esito (2026-12-30 1842)

- **F1 — fatto.** `src/editor/ocr.rs` include `/usr/share/tesseract/tessdata`
  in `TESSDATA_CANDIDATES`, supporta `TESSDATA_CANDIDATES` con voci separate da
  `:`, mantiene la precedenza di `TESSDATA_PREFIX` e aggiorna i messaggi con i
  nomi dei pacchetti Debian/Fedora. `packaging/rpm/snip-tux.spec` impacchetta
  binario e asset con Requires/Recommends Fedora espliciti; `Version` arriva da
  `Cargo.toml` a build time via `snip_version`. Test unitari aggiunti per
  percorso Fedora, override env, lista vuota e precedenza.
- **F2 — fatto.** Deviazione necessaria rispetto al piano iniziale: l'RPM
  costruito dal binario Debian 13 non parte su Fedora perché Debian linka
  `libtesseract.so.5` mentre Fedora fornisce `libtesseract.so.5.5`.
  Aggiunta l'immagine Fedora 42 fissata by digest
  (`docker/fedora/Dockerfile`), `docker/run.sh rpm` usa
  `docker/fedora/image.lock` (o `SNIP_TUX_FEDORA_IMAGE`) e target dir separato,
  `cmd_rpm` usa rpmdb temporaneo, il workflow Image pubblica/verifica/pinna
  entrambe le immagini (incluso `verify-fedora`).
- **F3 — fatto.** `release.yml` esegue `./docker/run.sh rpm` su amd64/arm64 e
  include `*.rpm` in `SHA256SUMS`; `tools/release.py` genera la sezione Fedora
  42+ nelle note; aggiornati README, `docs/install.md`,
  `docs/platform-support.md`, `packaging/README.md`, `docker/README.md`,
  `AGENTS.md`, man page e `justfile`.
- **F4 — fatto.** `./docker/run.sh test` verde (206 test, asset, Xvfb, tray,
  clipboard); test Python verdi; `shellcheck` pulito salvo SC1091 preesistente;
  YAML validi. RPM costruito nell'immagine Fedora 42, ispezionato (`rpm -qip`,
  `rpm -qpR`, `rpm -qlp`), binario con `NEEDED libtesseract.so.5.5`. Installato
  su Fedora 45 con `dnf`: `snip-tux 0.4.3`, `--doctor` in sessione
  Wayland/GNOME riporta `tessdata=/usr/share/tesseract/tessdata installed=[eng
  ita]`, `rpm -V snip-tux` pulito.
- **Prerequisito operativo rimasto all'autore:** dopo il merge su `main`, il
  workflow Image pubblicherà e scriverà i digest in `docker/image.lock` e
  `docker/fedora/image.lock`; `docker/fedora/image.lock` non esiste ancora nel
  branch finché quel workflow non gira. Il test manuale Wayland reale resta
  all'autore.

## Rischi e fallback

| Rischio | Fallback |
|---|---|
| L'immagine Fedora non è ancora pubblicata/pinnata | Pubblicare e pinnare prima la nuova immagine; in locale usare `./docker/run.sh image` e `SNIP_TUX_FEDORA_IMAGE=snip-tux-local:fedora ./docker/run.sh rpm` |
| `rpmbuild` Debian inserisce dipendenze o script non adatti a Fedora | Tenere `AutoReqProv: no`, disabilitare `debug_package`/brp, verificare `rpm -qpR` e l'installazione su Fedora; in extremis forzare `_rpmformat 4` |
| Il binario Debian 13 non parte su Fedora 42 per differenze di librerie | Verificato: Debian linka `libtesseract.so.5`, Fedora fornisce `libtesseract.so.5.5`. Fallback attivato: immagine Fedora 42 nativa digest-pinnata per l'RPM, stesso floor glibc/GTK |
| Fedora usa un percorso tessdata diverso o multiplo | Aggiungere il percorso ai candidati e lasciare `TESSDATA_CANDIDATES` e `TESSDATA_PREFIX` come override; il test unitario protegge il percorso noto |
| La variabile d'ambiente tessdata è vuota o contiene voci non valide | Le voci vuote vengono ignorate e, se la variabile manca o è vuota, si usa la lista compilata; i test usano una funzione pura per evitare corse sull'ambiente globale |
| Lo spec si disallinea dalla versione della crate | La versione non è nello spec: `cmd_rpm` la passa da `Cargo.toml` a ogni build; nessuna copia da aggiornare |
| Runner arm64 non disponibile | Resta best effort: la release pubblica comunque `.deb`, tarball e RPM `x86_64` |
| Richieste di pacchetti non previste (COPR, repo dnf firmato, i686) | Fuori ambito: si valutano in un piano successivo solo su richiesta dell'autore |

## Riferimenti

- Fedora Packages, `gtk4-layer-shell`:
  <https://packages.fedoraproject.org/pkgs/gtk4-layer-shell/gtk4-layer-shell>
- Fedora Packages, `tesseract` e `tesseract-libs`:
  <https://packages.fedoraproject.org/pkgs/tesseract/tesseract/fedora-42.html>
- Fedora Packages, language pack e percorso
  `/usr/share/tesseract/tessdata`:
  <https://packages.fedoraproject.org/pkgs/tesseract-tessdata/tesseract-langpack-eng/>
- Fedora Project Wiki, GNU Toolchain F42 (glibc 2.41):
  <https://fedoraproject.org/wiki/Changes/GNUToolchainF42>
- Debian package `rpm` in trixie (include `rpmbuild`):
  <https://packages.debian.org/trixie/rpm>
- RPM build process: <https://rpm.org/docs/latest/manual/buildprocess.html>
- Piano precedente: `ai/plans/completed/2026-12-29_2248_automazione-release.md`
