# Pacchetto RPM per Fedora

## Stato avanzamento

- Stato: pronto
- Avanzamento: 0/4 passi (0%)
- Ultimo aggiornamento: 2026-12-30 1805
- In corso: —
- Bloccato da: —
- Prossima azione: attendere l'ok dell'autore e avviare F1 — specifica RPM, tessdata Fedora e test

| Passo | Stato |
|---|---|
| F1 — Specifica RPM, tessdata Fedora e test | da fare |
| F2 — Target `rpm` nell'immagine e strumenti | da fare |
| F3 — Release, note e documentazione | da fare |
| F4 — Verifica, registro e chiusura | da fare |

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
| Ambiente di build | Costruire l'RPM nell'immagine Debian 13 già fissata, con `rpmbuild` del pacchetto Debian `rpm` | Un solo toolchain fissato e lo stesso binario di `.deb` e tarball; Debian 13 ha glibc 2.41, come Fedora 42, e il floor GTK 4.18 / libadwaita 1.7 coincide |
| Contenuto dello spec | `packaging/rpm/snip-tux.spec` impacchetta il binario release e gli asset già compilati | Nessuna seconda compilazione Rust e nessuna duplicazione di sorgenti o cache cargo nella release |
| Dipendenze RPM | `AutoReqProv: no` e Requires espliciti: `gtk4 >= 4.18`, `libadwaita >= 1.7`, `gtk4-layer-shell`, `tesseract-libs`, `leptonica`, `glibc >= 2.41`; `Recommends: tesseract-langpack-eng, tesseract-langpack-ita` | Evita dipendenze generate dall'rpmbuild Debian e usa i nomi Fedora corretti; `leptess` linka `libtesseract`, quindi serve `tesseract-libs`, non il comando `tesseract` |
| Formato e nome | `Release: 1` senza `.fcXX`, RPM v4, nome deterministico `snip-tux-<version>-1.<arch>.rpm` | Un solo artefatto generico per Fedora 42+, costruito su Debian; Fedora 42+ legge RPM v4 |
| Versione nello spec | `tools/release.py prepare` aggiorna `Version:` nello spec insieme a `Cargo.toml` e al resto | La build parte dal tag e deve avere già la versione nuova; `pin` resta solo per PKGBUILD e Flatpak |
| Tessdata Fedora | Confermato dall'autore: aggiornare la costante `TESSDATA_CANDIDATES` esistente aggiungendo `/usr/share/tesseract/tessdata`; non passare a `LepTess::new(None, ...)` né usare `TessBaseAPIGetDatapath` in questa fase; aggiornare i messaggi OCR/`--doctor` con i nomi dei pacchetti Debian e Fedora | Il pacchetto RPM deve rendere l'OCR utilizzabile senza variabili d'ambiente manuali; `--doctor` e il controllo delle lingue mancanti hanno comunque bisogno di scoprire la directory prima di inizializzare Tesseract |
| Env tessdata | Esporre la lista anche come `TESSDATA_CANDIDATES`: voci separate da `:`, voci vuote ignorate; se impostata e non vuota sostituisce la lista compilata, altrimenti si usa quella compilata; `TESSDATA_PREFIX` resta il primo override | Permette di aggiungere o riordinare directory di tessdata senza ricompilare, mantenendo il comportamento standard di Tesseract |
| Architetture | `x86_64` bloccante, `aarch64` best effort come il resto della release | Coerente con la policy attuale dei runner arm64 |
| Immagine e pin | Aggiungere `rpm` alla Dockerfile; l'immagine pubblicata e il digest in `docker/image.lock` vanno aggiornati prima di usare il target in release | Docker resta la fonte di verità; un'immagine non ancora pinnata con `rpmbuild` deve far fallire presto, non a metà release |

## Precondizioni

- `./docker/run.sh test` verde sul commit di partenza.
- Ok esplicito dell'autore al piano.
- Dopo la modifica della Dockerfile, il workflow Image deve pubblicare e
  pinnare la nuova immagine: `release.yml` la usa dal digest in
  `docker/image.lock`. In locale il target si può provare con
  `./docker/run.sh image` e `SNIP_TUX_IMAGE=snip-tux-local:dev`.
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
- In `tools/release.py prepare`, aggiornare `Version:` dello spec e aggiungere
  il controllo in `tests/test_release.py`; lo spec deve restare valido dopo
  ogni bump.

### F2 — Target `rpm` nell'immagine e strumenti

- Aggiungere `rpm` ai pacchetti APT della `docker/Dockerfile` e mostrare
  `rpmbuild --version` nel target `doctor`.
- Aggiungere `cmd_rpm` in `docker/entrypoint.sh`:
  - esegue `cmd_build` e prepara un `_topdir` temporaneo con lo spec e i file
    già compilati;
  - invoca `rpmbuild -bb` per l'architettura corrente (`x86_64`/`aarch64`),
    con output in `dist/snip-tux-<version>-1.<arch>.rpm`;
  - non lascia directory temporanee e non modifica `packaging/rpm/` durante la
    build.
- Aggiungere il target `rpm` a `justfile`, `docker/README.md`, `AGENTS.md` e
  `.gitignore` (`*.rpm`).
- Aggiornare `docker/README.md` con la nota che `rpmbuild` arriva dal pacchetto
  Debian `rpm` e che ogni persona/runners deve usare l'immagine pinnata che lo
  contiene.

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
  versionati in `README.md` e `docs/install.md`; estendere
  `tests/test_release.py` per controllare almeno un esempio RPM versionato e la
  sezione Fedora nelle note generate.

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

- [ ] `./docker/run.sh rpm` produce un RPM valido per `x86_64` (e `aarch64` sul
      runner arm64) con binario e stessi asset del `.deb`.
- [ ] I metadati RPM dichiarano `GPL-3.0-or-later`, versione uguale a
      `Cargo.toml` e dipendenze Fedora corrette; `rpm -qpR` non mostra
      dipendenze Debian o soname non risolti.
- [ ] L'OCR trova `/usr/share/tesseract/tessdata` su Fedora; il test unitario
      copre il percorso e i messaggi indicano i pacchetti Fedora.
- [ ] `TESSDATA_CANDIDATES` è configurabile via ambiente con voci separate da
      `:`, sostituisce la lista compilata quando impostata e non vuota, e
      `TESSDATA_PREFIX` continua ad avere la precedenza; i test coprono i casi.
- [ ] `release.yml` costruisce l'RPM su amd64 e, best effort, arm64, lo carica
      nella release e lo include in `SHA256SUMS`; le note di release spiegano
      l'installazione su Fedora 42+.
- [ ] `README.md`, `docs/install.md`, `docs/platform-support.md`,
      `packaging/README.md`, `docker/README.md`, `AGENTS.md` e `justfile` sono
      aggiornati.
- [ ] `./docker/run.sh test` è verde e warning-free; i test Python della release
      sono verdi; nessuna dipendenza crate nuova, nessun bump delle crate
      fissate, API floor GTK 4.18 / libadwaita 1.7 e app ID invariati.
- [ ] L'immagine con `rpmbuild` è pubblicata e pinnata in `docker/image.lock`
      prima della prima release che usa il target `rpm`.
- [ ] Il piano è aggiornato e spostato in `ai/plans/completed/` nel commit di
      chiusura.

## Rischi e fallback

| Rischio | Fallback |
|---|---|
| L'immagine attuale non contiene `rpmbuild` e il target fallisce in CI | Pubblicare e pinnare prima la nuova immagine; in locale usare `./docker/run.sh image` e `SNIP_TUX_IMAGE=snip-tux-local:dev ./docker/run.sh rpm` |
| `rpmbuild` Debian inserisce dipendenze o script non adatti a Fedora | Tenere `AutoReqProv: no`, disabilitare `debug_package`/brp, verificare `rpm -qpR` e l'installazione su Fedora; in extremis forzare `_rpmformat 4` |
| Il binario Debian 13 non parte su Fedora 42 per differenze di librerie | Il floor glibc 2.41 e GTK 4.18/libadwaita 1.7 coincidono; verificare su Fedora 42+ e, solo se necessario, costruire l'RPM in un contenitore Fedora digest-pinnato separato |
| Fedora usa un percorso tessdata diverso o multiplo | Aggiungere il percorso ai candidati e lasciare `TESSDATA_CANDIDATES` e `TESSDATA_PREFIX` come override; il test unitario protegge il percorso noto |
| La variabile d'ambiente tessdata è vuota o contiene voci non valide | Le voci vuote vengono ignorate e, se la variabile manca o è vuota, si usa la lista compilata; i test usano una funzione pura per evitare corse sull'ambiente globale |
| Lo spec si disallinea dalla versione della crate | `prepare` aggiorna lo spec e il test verifica il bump; nessuna modifica manuale |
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
