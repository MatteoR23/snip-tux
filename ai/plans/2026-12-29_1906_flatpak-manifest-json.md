# Manifest Flatpak JSON ispirato a Mojitori

## Stato avanzamento

- Stato: pronto
- Avanzamento: 0/3 passi (0%)
- Ultimo aggiornamento: 2026-12-29 1923
- In corso: —
- Bloccato da: —
- Prossima azione: F1 — creare il manifest JSON ispirato a Mojitori

| Passo | Stato |
|---|---|
| F1 — Manifest JSON ispirato a Mojitori | da fare |
| F2 — Riferimenti e documentazione | da fare |
| F3 — Verifica e chiusura | da fare |

- Data: 2026-12-29
- Timebox: 1 sessione
- Fase precedente: lancio pubblico 0.4 (L5 Flathub bloccato dalla policy AI)
- Fase successiva: —

## 1. Obiettivo

Sostituire `packaging/flatpak/io.github.MatteoR23.snip_tux.yml` con il manifest
JSON `packaging/flatpak/io.github.MatteoR23.snip_tux.json`, prendendo la
struttura da `flathub/net.trowell.mojitori` (`net.trowell.mojitori.json`):

- runtime `org.gnome.Platform` versione `51`, SDK `org.gnome.Sdk`;
- estensioni `rust-stable` e `llvm22` sul branch `26.08` (base
  freedesktop di GNOME 51), con `append-path`
  `/usr/lib/sdk/rust-stable/bin:/usr/lib/sdk/llvm22/bin` e
  `LIBCLANG_PATH=/usr/lib/sdk/llvm22/lib`;
- chiave `id`, `command` prima di `sdk-extensions`;
- `finish-args` ordinate e limitate a quelle necessarie;
- `cleanup` standard e `build-options` globale;
- sorgente `git` pinnata al tag `v0.4.2` e al commit
  `fa44c7476edb855e84f13efc887f5817761cd6e8`, più `cargo-sources.json`;
- moduli invariati nella sostanza: tesseract 5.5.5, leptonica 1.87.0,
  tessdata_fast 4.1.0 (eng, ita, osd), gtk4-layer-shell 1.3.0, snip-tux.

Si mantengono i permessi e le variabili richiesti dall'app: Wayland e
fallback X11, IPC, DRI, Pictures, Downloads, autostart, StatusNotifier watcher
e `TESSDATA_PREFIX=/app/share/tessdata`.

## 2. Decisioni

| Tema | Decisione | Motivo |
|---|---|---|
| Formato | JSON, nome allineato all'app ID | Richiesta dell'autore, ispirata a Mojitori |
| Runtime | GNOME 51 con freedesktop 26.08 | Ultima versione come nel manifest di riferimento |
| LLVM | `llvm22//26.08` | `llvm20//26.08` non esiste; `llvm22` è usato da manifest 26.08 con bindgen |
| Sorgente app | `type: git` con tag e commit | Stessa forma di Mojitori, pin riproducibile |
| Sorgenti Cargo | restano in `cargo-sources.json` | Già generati e usati dalla build locale |
| Permessi | restano quelli funzionali all'app | Evitare regressioni su salvataggio, tray e OCR |
| Flathub | riferimento locale, non submission-ready | La policy Flathub vieta manifest generati da AI |

## 3. Passi operativi

### F1 — Manifest JSON ispirato a Mojitori

- Creare `io.github.MatteoR23.snip_tux.json` con la struttura del manifest di
  Mojitori e rimuovere il vecchio `.yml`.
- Dichiarare `rust-stable` e `llvm22` senza branch esplicito (flatpak-builder
  risolve `26.08` dal runtime) e usare i path verificati:
  `/usr/lib/sdk/llvm22/bin` e `/usr/lib/sdk/llvm22/lib`.
- Tenere i moduli OCR e layer-shell con pin e checksum attuali.

**Verifica estensioni (2026-12-29).** `org.gnome.Sdk//51` è basato su
freedesktop 26.08. Su Flathub, per `26.08` e per `x86_64`/`aarch64`, esistono
`rust-stable`, `llvm22` e `llvm23`; `llvm20` esiste solo per `24.08` e `25.08`.
Si sceglie `llvm22//26.08`: è la combinazione usata da manifest 26.08 con
bindgen e libclang, mentre `llvm23` è più recente e non necessario con
`bindgen 0.64`/`clang-sys 1.9.1`.

**Verifica bindgen (2026-12-29).** Test isolato dentro
`org.freedesktop.Sdk//26.08` con `llvm22` (libclang 22.1.8), `rust-stable`
(rustc/cargo 1.100.1), `LIBCLANG_PATH=/usr/lib/sdk/llvm22/lib`: compilati
`tesseract-sys 0.5.15` e `leptonica-sys 0.4.9` (quindi `bindgen 0.64.0` e
`clang-sys 1.9.1`) contro gli header reali di tesseract 5.5 e leptonica 1.87.
`cargo build --offline` esce 0 e genera i binding; restano solo due warning di
rustc 1.100 sul lint `suspicious_runtime_symbol_definitions` in leptonica, non
bloccanti.

**Esito atteso.** Manifest JSON valido e allineato alla struttura di Mojitori.

### F2 — Riferimenti e documentazione

- Aggiornare i riferimenti `.yml` → `.json` in `packaging/flatpak/README.md`,
  `packaging/README.md` e nel piano attivo del lancio 0.4.
- Descrivere nella documentazione del packaging il cambio di formato, il pin
  git e il runtime 51.
- Non riscrivere i piani storici in `ai/plans/completed/`.

**Esito atteso.** Nessun riferimento attivo al vecchio manifest `.yml`.

### F3 — Verifica e chiusura

- Validare il JSON e controllare i riferimenti residui.
- Installare `org.gnome.Sdk//51` se mancante e lanciare la build Flatpak reale
  con `flatpak-builder 1.4.4` (installato il 2026-12-29); verificare almeno
  `--version`, `--doctor` e una cattura di test.
- Aggiornare lo stato del piano e committare.

**Esito atteso.** Manifest valido, documentazione coerente, piano chiuso.

## 4. Rischi

| Rischio | Fallback |
|---|---|
| ~~`bindgen 0.64.0` non compatibile con libclang 22~~ | Chiuso: test isolato 2026-12-29 con tesseract-sys e leptonica-sys, build riuscita |
| ~~`flatpak-builder` non disponibile~~ | Chiuso: `flatpak-builder 1.4.4` installato il 2026-12-29 |
| Regressioni di funzionalità per permessi ridotti | Non rimuovere permessi senza test nel sandbox |
| Policy Flathub | Il manifest resta un riferimento locale; la submission va riscritta e aperta da un umano |

## 5. Criteri di accettazione

- [ ] `packaging/flatpak/io.github.MatteoR23.snip_tux.json` esiste ed è JSON
      valido.
- [ ] Il vecchio `packaging/flatpak/io.github.MatteoR23.snip_tux.yml` è
      rimosso.
- [ ] Il manifest segue la struttura di Mojitori e contiene i moduli e i
      permessi necessari all'app.
- [ ] Runtime 51, `rust-stable` e `llvm22` sono configurati con i path
      verificati.
- [ ] I riferimenti attivi puntano al `.json`.
- [ ] Stato del piano aggiornato a `completato` e spostato in
      `ai/plans/completed/`.
