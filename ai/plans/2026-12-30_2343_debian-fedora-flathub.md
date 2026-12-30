# Pubblicazione su Debian, Fedora e Flathub

## Stato avanzamento

- Stato: in corso
- Avanzamento: 3/8 passi (38%)
- Ultimo aggiornamento: 2026-12-31 0054
- In corso: G1 — Documentazione, tooling e verifica finale
- Bloccato da: —
- Prossima azione: committare e pushare il branch `distro-channels`

| Passo | Stato |
|---|---|
| D1 — Debian: audit Policy, sezione e crate Rust | fatto |
| D2 — Debian: pacchetto sorgente, build e lintian | fatto |
| D3 — Debian: ITP, firma, Mentors e RFS | da fare |
| F1 — Fedora: spec sorgente, SRPM e COPR | fatto |
| F2 — Fedora: audit dipendenze e review ufficiale | da fare |
| L1 — Flathub: audit, linter e build conforme | da fare |
| L2 — Flathub: riscrittura umana e PR | da fare |
| G1 — Documentazione, tooling e verifica finale | in corso |

- Data: 2026-12-30
- Timebox: 4-6 sessioni, oltre ai tempi di review esterni
- Fase precedente: automazione release, pacchetto Fedora RPM e cache RPM (completate)
- Fase successiva: —

## Obiettivo

Portare Snip Tux nei tre canali di distribuzione richiesti dall'autore:

- **Debian**: pacchetto sorgente conforme alla Debian Policy, pronto per
  l'upload tramite Mentors e la sponsorizzazione (ITP + RFS), e per l'ingresso
  nell'archivio ufficiale;
- **Fedora**: pacchetto RPM costruito dai sorgenti, pubblicabile su COPR e
  pronto per la Package Review ufficiale di Fedora;
- **Flathub**: manifest e metadati conformi ai requisiti Flathub, verificati
  con il linter e con una build pulita, pronti per la submission.

Gli artefatti attuali non sono riutilizzabili tali e quali per questi canali:

- il `.deb` di release è prodotto da `cargo-deb` e impacchetta il binario già
  compilato; Debian accetta solo source package ricostruiti dai sorgenti con
  `debian/`, senza rete in build;
- lo spec `packaging/rpm/snip-tux.spec` è uno spec di release che impacchetta
  un binario precompilato (`AutoReqProv: no`, nessun `Source0`); Fedora vieta i
  binari precompilati negli RPM e richiede uno spec sorgente con dipendenze e
  licenze conformi;
- il manifest Flatpak è un riferimento locale preparato con assistenza AI e
  non è submission-ready per la policy Flathub.

La pubblicazione esterna non può essere automatizzata dall'agente: Debian
richiede ITP, firma GPG, upload su Mentors e uno sponsor Debian; Fedora
richiede account FAS, progetto COPR, Bugzilla e una review; Flathub vieta
esplicitamente manifest generati da AI e PR/commenti aperti da agenti. L'agente
prepara, costruisce e verifica tutto il materiale; le azioni esterne restano
all'autore e sono tracciate nei passi D3, F2 e L2.

Non cambiano in questa fase: app ID, API floor GTK 4.18 / libadwaita 1.7,
versione Rust 1.85.1 e pin delle crate nel repository upstream. Il codice
applicativo viene toccato solo se un requisito di packaging lo rende
indispensabile, con test e senza regressioni. Per Debian il source package
può applicare un patch di adattamento alle crate di unstable, documentato e
limitato alla build Debian.

## Decisioni

| Tema | Decisione | Motivo |
|---|---|---|
| Sezione Debian | Target `main`; `contrib` solo se emerge una dipendenza da pacchetti fuori da `main` o se l'autore motiva esplicitamente la scelta | La Policy 2.2.3 riserva `contrib` ai pacchetti che richiedono software fuori da `main`. `gtk4`, `libadwaita`, `gtk4-layer-shell`, `tesseract` e `leptonica` sono in `main` (trixie e forky/sid), quindi oggi `contrib` non è giustificato e verrebbe rifiutato o ricollocato |
| Sorgenti Rust Debian | Usare `dh-cargo` e le crate Debian da unstable; nessun binario precompilato e nessun download in build; le crate mancanti si confezionano separatamente con `debcargo`/team Rust, oppure si concorda con lo sponsor prima di qualsiasi vendor | La Debian Rust Packaging Policy impone di costruire dalle versioni impacchettate delle crate. `Cargo.lock` ha 269 package: serve un audit preliminare e il lavoro può richiedere ITP di crate aggiuntive |
| Posizione packaging Debian | Tenere i file in `packaging/debian/` e stagionarli come `debian/` alla radice di una copia sorgente ricavata dal tag; aggiungere il target `deb-src` con orig tarball generato dal tag | Non si aggiunge `debian/` all'albero upstream; il source package resta `3.0 (quilt)` standard e ricostruibile dal tag |
| Adattamento crate Debian | `debian/patches/01-debian-crates.patch` aggiorna i pin diretti alle versioni in unstable (`gtk4`/`gdk4` 0.11, `libadwaita` 0.9, `gio`/`glib` 0.22 + `glib-unix`, `gtk4-layer-shell` 0.8, `image` 0.25, `x11rb` 0.13, Rust 1.92) e sposta le due chiamate a `glib_unix::unix_fd_add_local` | Verifica del 2026-12-31: con queste versioni il codice compila in Debian sid e passano 222 test; il patch resta downstream finché l'autore non decide di aggiornare i pin upstream. Le crate Debian non richiedono vendor |
| Verifica ultime crate | Eseguita in albero temporaneo: `cargo check --all-features` e `cargo test --all-features` (222 test) verdi in Debian sid con Rust 1.99.1 e le versioni sopra | Risponde alla richiesta dell'autore di verificare la compatibilità con le versioni più recenti prima di aggiornare i pin |
| Ambiente Debian | Nuova immagine Debian unstable (sid) digest-pinnata in `docker/debian-sid/` per `deb-src` e `lintian`; l'immagine Debian 13 resta quella di test e release | Il pacchetto va in unstable e le crate Debian richieste (per esempio `librust-gtk4-dev` 0.10.3) non sono in trixie; così non si alza il floor degli artefatti di release |
| Canali Fedora | Tenere `packaging/rpm/snip-tux.spec` per l'RPM binario di release e aggiungere `packaging/fedora/snip-tux.spec` sorgente per COPR e review ufficiale | Non si rompe il canale release già pubblicato; lo spec sorgente rispetta il divieto Fedora di binari precompilati e le linee guida di packaging |
| Sorgenti Rust Fedora | Partire da `rust2rpm --path`/`cargo2rpm`; preferire le crate già in Fedora; se necessario usare un vendor tarball dichiarato con `%cargo_prep -v`, `%cargo_vendor_manifest`, `Provides: bundled(crate(...))` e `License` SPDX completo | 269 crate rendono impossibile presumere che tutte siano già in Fedora; COPR può fare da staging, mentre la review ufficiale richiede che ogni bundling sia dichiarato e giustificato |
| COPR e Fedora ufficiale | COPR è il primo canale operativo per Fedora; la review ufficiale Bugzilla resta l'obiettivo successivo con lo stesso SRPM | COPR dà subito un repository dnf installabile e serve anche come URL pubblico per spec/SRPM nella review |
| Flathub e policy AI | L'agente esegue solo audit tecnico, linter e verifiche; non apre la PR né scrive descrizioni, commenti o il manifest finale. La riscrittura del manifest/README e l'apertura della PR dal browser sono dell'autore, con disclosure dell'assistenza AI. Flathub è rinviato per ultimo su richiesta dell'autore | Policy Generative AI di Flathub: vietati manifest generati da AI, PR/commenti automatizzati da AI e mancata disclosure |
| Pin Flatpak e sorgenti | Allineare il manifest al tag/commit della release corrente e verificare che `cargo-sources.json` corrisponda a `Cargo.lock`; il controllo va reso ripetibile nei test/tooling, senza modificare il manifest al posto dell'autore | Oggi il file risulta ancora fermo a `v0.5.0` mentre la release corrente è `0.6.0`; un manifest non allineato o sorgenti mancanti fa fallire la build offline |

## Precondizioni

- Ok esplicito dell'autore al piano.
- `./docker/run.sh test` verde sul commit di partenza.
- L'autore dispone di: chiave GPG e account Mentors per Debian; account FAS,
  accesso COPR e Bugzilla per Fedora; account GitHub e disponibilità a
  riscrivere e inviare il manifest Flathub dal browser.
- Dopo eventuali modifiche a `docker/**`, il workflow Image pubblica e pinna i
  nuovi digest; in locale si può usare l'immagine locale e la variabile di
  override prevista da `docker/run.sh`.
- Non si cambiano nel repository upstream app ID, floor GTK/libadwaita,
  dipendenze crate o pin; ogni richiesta di modifica a questi elementi va
  prima concordata con l'autore. Il patch Debian di adattamento alle crate di
  unstable è limitato al source package.

## Passi operativi

### D1 — Debian: audit Policy, sezione e crate Rust

- Confermare la sezione con la Policy: verificare che tutte le dipendenze
  runtime e di build siano in `main` (`gtk4`, `libadwaita`,
  `gtk4-layer-shell`, `tesseract`, `leptonica`) e documentare l'esito; se
  l'autore vuole comunque `contrib`, chiedere quale dipendenza esterna lo
  giustifica prima di procedere.
- Censire le 269 crate di `Cargo.lock` contro unstable/sid: versioni
  disponibili come `librust-*-dev`, crate mancanti o più vecchie, requisiti di
  versione (in particolare `gtk4`, `libadwaita`, `gtk4-layer-shell`, `image`,
  `leptess`, `clap`), MSRV Rust 1.85/edition 2024 e binder clang/libclang.
- Scrivere in `packaging/debian/README.md` la strategia: usare `dh-cargo` con
  crate Debian, elenco delle crate mancanti da confezionare con `debcargo` o
  da concordare con il team Rust, nessun vendor non concordato.
- Preparare i sorgenti Debian: `control` (Source `snip-tux`, Binary
  `snip-tux`, `Section: graphics`, `Priority: optional`, `Maintainer`,
  `Build-Depends`, `Standards-Version`, `Rules-Requires-Root: no`,
  `Vcs-Git`/`Vcs-Browser` da definire), `changelog` `0.6.0-1` target
  `unstable`, `copyright` DEP-5 con licenza GPL-3.0-or-later e tutte le
  licenze delle crate, `watch`, `source/format 3.0 (quilt)`, regole
  `dh`/`dh-cargo`, file `.install` per binario, desktop entry, metainfo,
  icona, man page, configurazione di esempio, licenze, documenti e estensione
  GNOME opzionale.
- Aggiungere il minimo autopkgtest headless (`snip-tux --version`, eventualmente
  controllo asset) e gli override lintian solo se motivati.
- **Esito atteso.** Sezione e fattibilità documentate; elenco crate mancanti
  noto; scheletro `packaging/debian/` completo e allineato agli asset di
  release.
- **Esito (2026-12-31).** Sezione `main` documentata. Audit di unstable: 138
  crate esatte, 14 compatibili, 33 più vecchie, 61 incompatibili, 22 mancanti
  (quasi tutte Windows/wasm/target-only). Verifica in albero temporaneo con le
  versioni unstable (`gtk4`/`gdk4` 0.11.5, `libadwaita` 0.9.2, `gio`/`glib`
  0.22 + `glib-unix` 0.22, `gtk4-layer-shell` 0.8.1, `image` 0.25.10, `x11rb`
  0.13.2, Rust 1.99.1): `cargo check --all-features` e
  `cargo test --all-features` verdi (222 test). Le due chiamate
  `glib::unix_fd_add_local` diventano `glib_unix::unix_fd_add_local`; il patch
  downstream è in `packaging/debian/patches/01-debian-crates.patch`.

### D2 — Debian: pacchetto sorgente, build e lintian

- Aggiungere l'immagine Debian sid digest-pinnata (`docker/debian-sid/`),
  l'entrypoint/target `deb-src` in `docker/run.sh` e `docker/entrypoint.sh`,
  i comandi in `justfile`, `AGENTS.md` e la pubblicazione/pin del digest nel
  workflow Image.
- Implementare `deb-src`: ricavare una copia pulita dal tag con `git archive`
  o equivalente, copiare `packaging/debian/` in `debian/`, generare
  `.orig.tar.*`, `.debian.tar.*` e `.dsc`, costruire il binario con
  `dpkg-buildpackage -us -uc` senza rete, preservare `SOURCE_DATE_EPOCH` e non
  sporcare il repository.
- Eseguire la build in ambiente sid pulito, verificare che il binario linki le
  librerie di sistema (non librerie bundle) e che OCR, estensione GNOME e asset
  siano installati negli stessi percorsi degli altri canali.
- Eseguire `lintian` sul `.changes`/`.dsc` e sul `.deb`; risolvere errori e
  warning non motivati. Eseguire l'autopkgtest e `./docker/run.sh test`.
- Verificare che il `.deb` di release prodotto da `cargo-deb` continui a
  funzionare e non venga sostituito da questo flusso.
- **Esito atteso.** Source package Debian riproducibile e lintian pulito,
  costruito in sid senza rete, pronto per la firma e l'upload.
- **Esito (2026-12-31).** Immagine Debian unstable costruita in locale e
  ridotta alle sole 24 crate dirette (`docker/debian-sid/rust-packages.txt`);
  `./docker/run.sh deb-src` costruisce offline il source package `3.0 (quilt)`
  e supera i 222 test. `lintian --fail-on error` non segnala errori; resta solo
  `initial-upload-closes-no-bugs`, rinviato all'ITP in D3. Verificati
  installazione del `.deb` in container sid pulito, smoke test, `--doctor`,
  asset, OCR eng/ita, `Built-Using`/`Static-Built-Using` e copia di
  `snip-tux-dbgsym` in `dist/` per `dput mentors`. Il target `deb` di release
  (`cargo-deb`) e `./docker/run.sh test` restano verdi.

### D3 — Debian: ITP, firma, Mentors e RFS

- Preparare nella documentazione il testo ITP (descrizione, licenza, URL,
  VCS, motivazione della sezione) e il template RFS per
  `sponsorship-requests`.
- Documentare i comandi per firmare (`debsign`), caricare su
  `mentors.debian.net` con `dput` e verificare la pagina del pacchetto.
- **Azione dell'autore:** aprire il bug ITP, firmare e caricare il pacchetto
  su Mentors, controllare il pre-review automatico, inviare l'RFS e rispondere
  alle review fino allo sponsor.
- Registrare nel piano numero ITP, URL Mentors, RFS e stato della sponsorship;
  l'ingresso effettivo in Debian dipende dallo sponsor e dalla coda NEW.
- **Esito atteso.** Materiale pronto e, a valle dell'azione dell'autore,
  pacchetto su Mentors con RFS aperta.

### F1 — Fedora: spec sorgente, SRPM e COPR

- Aggiungere `packaging/fedora/snip-tux.spec` costruito dai sorgenti:
  `Source0` tarball del tag (checksum verificato), eventuale vendor tarball
  riproducibile, `BuildRequires` Fedora (`gtk4-devel`, `libadwaita-devel`,
  `gtk4-layer-shell-devel`, `tesseract-devel`, `leptonica-devel`, `clang`,
  `clang-devel`, `pkgconf-pkg-config`, `desktop-file-utils`, `appstream`,
  macro Rust necessarie), `%build` con i macro Cargo e i flag Fedora, `%install`
  con gli stessi asset del pacchetto di release, `%check` con validazione
  desktop/metainfo, `%files` con `%license`/`%doc` e dipendenze automatiche
  (niente `AutoReqProv: no`).
- Generare/convalidare lo spec con `rust2rpm --path`/`cargo2rpm`; se si usa il
  vendor tarball, generarlo da `Cargo.lock` in modo deterministico e dichiarare
  `%cargo_prep -v`, `%cargo_vendor_manifest`, `Provides: bundled(crate(...))`
  e `License` SPDX completo.
- Estendere l'immagine Fedora pinata con gli strumenti necessari (macro
  cargo, strumenti SRPM/review, validazione desktop/AppStream) e aggiungere il
  target per costruire l'SRPM; mantenere invariato il target `rpm` di release.
- Costruire l'SRPM in Fedora 42 e, se disponibile, rawhide; verificare
  `rpm -qpR`, `rpm -qlp`, `Provides`, licenze e assenza di file precompilati
  nel sorgente.
- Documentare in `packaging/fedora/README.md` la creazione del progetto COPR e
  i comandi `copr-cli`/web per caricare spec e sorgenti.
- **Esito atteso.** SRPM Fedora sorgente che compila in ambiente Fedora pulito,
  pronto per COPR e review ufficiale.
- **Esito (2026-12-31).** `packaging/fedora/snip-tux.spec` genera
  `snip-tux-0.6.0-1.fc42.src.rpm` con vendor tarball riproducibile;
  `rpmbuild --rebuild` in Fedora 42 pulito compila, esegue `%check`
  (desktop, AppStream e `snip-tux --version`), dichiara i `Provides:
  bundled(crate(...))` e le dipendenze automatiche di sistema. `rpmlint`
  sullo spec e sull'SRPM riporta 0 errori e 0 warning.

### F2 — Fedora: audit dipendenze e review ufficiale

- Completare l'audit delle 269 crate rispetto a Fedora 42/rawhide: crate già
  disponibili, versioni compatibili e crate mancanti; preferire le crate di
  sistema, usare il vendor solo se necessario e dichiararlo integralmente.
- Eseguire `fedora-review`/strumenti equivalenti sull'SRPM e correggere i
  MUST delle linee guida (nomi, licenze SPDX, file, scriptlet, dipendenze,
  `%check`, mancata inclusione di binari precompilati).
- **Azione dell'autore:** creare il progetto COPR con l'account FAS, caricare
  spec e sorgenti, avviare le build Fedora 42+/rawhide (`x86_64` bloccante,
  `aarch64` best effort), verificare l'installazione con `dnf` in un container
  Fedora pulito e `snip-tux --doctor`.
- **Azione dell'autore:** se si vuole l'ingresso nei repository ufficiali,
  aprire la richiesta di review su Bugzilla con URL pubblici di spec e SRPM,
  seguire la review e importare in dist-git dopo l'approvazione.
- **Esito atteso.** Build COPR verde e pacchetto installabile; richiesta di
  review ufficiale presentata o, se il canale ufficiale non è ancora
  desiderato, COPR documentato come canale Fedora attivo.

### L1 — Flathub: audit, linter e build conforme

- Eseguire `flatpak-builder-lint` su manifest, metainfo e repository esportato
  (`manifest`, `appstream`, `repo`/`builddir` secondo disponibilità),
  raccogliere tutti gli errori/warning e le eccezioni richieste.
- Verificare e correggere i problemi tecnici indipendenti dalla riscrittura
  del manifest:
  - pin del sorgente all'ultimo tag/commit e `cargo-sources.json` allineato a
    `Cargo.lock`;
  - metainfo conforme ad AppStream/Flathub: id, developer, licenze, release,
    screenshots raggiungibili e conformi alle linee guida (finestra singola,
    dimensioni, nessuna grafica promozionale), categorie, content rating;
  - build offline completa in un ambiente Flathub-like, installazione,
    `--version`, `--doctor`, cattura di test rect/fullscreen e smoke del
    portale; verificare i limiti sandbox documentati (tray, clipboard,
    estensione GNOME assente, layer-shell).
- Aggiornare `packaging/flatpak/README.md` con l'esito del linter, i limiti
  verificati e le istruzioni di build; il manifest finale destinato a Flathub
  resta da riscrivere all'autore secondo la policy AI.
- **Esito atteso.** Audit tecnico completo, linter pulito o eccezioni
  documentate, build e smoke test verdi; nessuna submission automatizzata.

### L2 — Flathub: riscrittura umana e PR

- **Azione dell'autore:** riscrivere/revisionare il manifest e il README del
  repository Flathub in modo indipendente, verificare i sorgenti e la
  conformità con la policy Generative AI, includere la disclosure
  dell'assistenza AI su codice, documentazione e packaging.
- **Azione dell'autore:** fare fork di `flathub/flathub`, aggiungere il
  manifest e aprire la PR dal browser GitHub, senza testi o commenti generati
  dall'agente; rispondere alle review e mantenere allineato il manifest nel
  repository dell'app.
- Verificare che la build Flathub remota passi e registrare l'esito; in caso
  di rifiuto per beta/storia del progetto, mantenere il canale locale e
  aggiornare la documentazione con "Flathub in arrivo" senza forzare la
  submission.
- **Esito atteso.** PR Flathub aperta dall'autore e, dopo la review,
  applicazione pubblicata su Flathub.

### G1 — Documentazione, tooling e verifica finale

- Aggiornare `packaging/README.md`, `packaging/flatpak/README.md`,
  `packaging/debian/README.md`, `packaging/fedora/README.md`, `docker/README.md`,
  `justfile`, `AGENTS.md`, `docs/install.md`, `docs/platform-support.md`,
  `README.md` e le note di release quando i canali diventano pubblici.
- Aggiungere o aggiornare i controlli ripetibili: coerenza
  manifest/`cargo-sources.json` con `Cargo.lock`, JSON/XML/control/spec validi,
  test Python del release tooling se toccato, comandi di build locali.
- Eseguire `./docker/run.sh test`, i test Debian/Fedora/Flatpak previsti e
  registrare i digest delle immagini e gli esiti nel piano.
- Aggiornare lo stato del piano e i passi D3/F2/L2 con gli esiti esterni;
  chiudere il piano solo quando i tre canali sono pubblicati o esplicitamente
  rinviati dall'autore, spostandolo in `ai/plans/completed/` con `git mv` nel
  commit di chiusura.
- **Esito atteso.** Documentazione e tooling coerenti, test verdi, stato reale
  dei tre canali registrato.

## Criteri di accettazione

- [x] D1: sezione Debian conforme alla Policy documentata (`main` salvo
      dipendenza non-main) e audit delle crate Rust in unstable completato.
- [x] D2: `packaging/debian/` genera un source package `3.0 (quilt)` dai
      sorgenti, costruito in Debian sid senza rete, con `lintian` senza errori
      e autopkgtest minimo verde; il `.deb` di release resta invariato.
- [ ] D3: materiale ITP/RFS e comandi di firma/upload documentati; a valle
      dell'azione dell'autore, pacchetto firmato su Mentors e RFS aperta.
- [x] F1: `packaging/fedora/snip-tux.spec` costruisce un SRPM dai sorgenti in
      Fedora 42/rawhide, senza binari precompilati, con dipendenze, licenze e
      eventuale bundling dichiarati; il target RPM di release resta invariato.
- [ ] F2: audit crate completato, build COPR verde per Fedora 42+/rawhide e
      installazione verificata con `--doctor`; richiesta di review ufficiale
      presentata o COPR documentato come canale attivo.
- [ ] L1: manifest allineato alla release, `cargo-sources.json` coerente con
      `Cargo.lock`, `flatpak-builder-lint` pulito o con eccezioni documentate,
      build offline e smoke test verdi.
- [ ] L2: manifest/README riscritti e PR Flathub aperta dall'autore dal
      browser, con disclosure AI e senza automazioni dell'agente.
- [ ] G1: documentazione, tooling e test aggiornati; piano chiuso solo con
      esito reale dei tre canali o rinvio esplicito dell'autore.

## Rischi e fallback

| Rischio | Fallback |
|---|---|
| Sezione `contrib` richiesta ma non giustificata | La Policy colloca il pacchetto in `main` se tutte le dipendenze sono in `main`; chiarire con l'autore e usare `contrib` solo con una dipendenza esterna reale |
| Molte delle 269 crate mancano in Debian unstable | Confezionare le crate mancanti con `debcargo`/team Rust o concordare con lo sponsor; se il lavoro è troppo grande, parcheggiare il solo upload Debian tenendo il `.deb` di release |
| `dh-cargo` non soddisfa una versione fissata (per esempio `gtk4-layer-shell` crate 0.7.1) | Verificare le versioni in sid, coordinarsi con il team Rust o aggiornare solo se non viola i pin; non vendere crate senza accordo dello sponsor |
| Rust in Debian unstable non soddisfa edition 2024/MSRV 1.85.1 | Dichiarare il `Build-Depends` minimo corretto e attendere/segnalare al team; non abbassare il progetto né usare il binario precompilato |
| Fedora rifiuta il vendor tarball o troppe crate mancano | Pubblicare su COPR come canale attivo, dichiarare tutto il bundling e rimandare la review ufficiale finché le crate necessarie non sono pacchettizzate |
| Lo spec sorgente Fedora non compila in COPR/Fedora pulito | Usare l'immagine Fedora 42 pinata e i macro Fedora, niente binari precompilati; correggere BuildRequires e `%cargo_*` prima di caricare su COPR |
| Flathub rifiuta per policy AI, beta o storia breve | Nessuna submission automatizzata: l'autore riscrive e decide; in caso di rifiuto, mantenere il manifest locale e documentare il canale come non attivo |
| Metainfo o screenshot non conformi a Flathub | Correggere i dati tecnici e chiedere all'autore scatti conformi; non inventare screenshot promozionali né alterare le immagini |
| `cargo-sources.json` non allineato dopo un nuovo tag | Rigenerarlo da `Cargo.lock` e bloccare la submission se la build offline fallisce; il controllo va aggiunto nel tooling senza riscrivere il manifest dell'autore |
| Nuovo digest immagine non ancora pubblicato | In locale usare immagine locale e variabili di override; dopo il merge il workflow Image pubblica e pinna i digest |
| Revisione esterna lenta o sponsor non disponibile | Il piano resta in corso/bloccato con lo stato reale; gli artefatti pronti e i canali release esistenti restano utilizzabili |

## Riferimenti

- Debian Policy, aree di archivio e `contrib`:
  <https://www.debian.org/doc/debian-policy/ch-archive.html#the-contrib-archive-area>
- Debian Rust Packaging Policy: <https://wiki.debian.org/Teams/RustPackaging/Policy>
- Debian Mentors, introduzione e RFS:
  <https://mentors.debian.net/intro-maintainers> e
  <https://mentors.debian.net/sponsors/rfs-howto>
- Fedora Rust Packaging Guidelines:
  <https://docs.fedoraproject.org/en-US/packaging-guidelines/Rust>
- Fedora Package Review Process:
  <https://docs.fedoraproject.org/en-US/package-maintainers/Package_Review_Process>
- Fedora, divieto di binari precompilati:
  <https://docs.fedoraproject.org/en-US/packaging-guidelines/what-can-be-packaged>
- COPR, documentazione utente:
  <https://docs.copr.fedorainfracloud.org/user_documentation.html>
- Flathub, requisiti:
  <https://docs.flathub.org/docs/for-app-authors/requirements>
- Flathub, linter:
  <https://docs.flathub.org/docs/for-app-authors/linter>
- Flathub, submission:
  <https://docs.flathub.org/docs/for-app-authors/submission>
- Flathub, MetaInfo e screenshot:
  <https://docs.flathub.org/docs/for-app-authors/metainfo-guidelines>

## Prossime mosse

Dopo l'ok esplicito dell'autore, partire da D1 (audit Debian di sezione e crate
Rust) senza toccare il codice applicativo.
