# Manifest Flatpak JSON ispirato a Mojitori

## Stato avanzamento

- Stato: pronto
- Avanzamento: 0/3 passi (0%)
- Ultimo aggiornamento: 2026-12-29 1906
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
| Runtime | GNOME 51 | Ultima versione come nel manifest di riferimento |
| Sorgente app | `type: git` con tag e commit | Stessa forma di Mojitori, pin riproducibile |
| Sorgenti Cargo | restano in `cargo-sources.json` | Già generati e usati dalla build locale |
| Permessi | restano quelli funzionali all'app | Evitare regressioni su salvataggio, tray e OCR |
| Flathub | riferimento locale, non submission-ready | La policy Flathub vieta manifest generati da AI |

## 3. Passi operativi

### F1 — Manifest JSON ispirato a Mojitori

- Creare `io.github.MatteoR23.snip_tux.json` con la struttura del manifest di
  Mojitori e rimuovere il vecchio `.yml`.
- Verificare che le estensioni SDK `rust-stable` e `llvm20` siano disponibili
  per il branch usato dal runtime 51 e aggiornare il branch se necessario.
- Tenere i moduli OCR e layer-shell con pin e checksum attuali.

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
- Eseguire le verifiche disponibili sulla macchina/container; registrare
  l'esito della build Flatpak se `flatpak-builder` non è disponibile.
- Aggiornare lo stato del piano e committare.

**Esito atteso.** Manifest valido, documentazione coerente, piano chiuso.

## 4. Rischi

| Rischio | Fallback |
|---|---|
| Il branch delle estensioni SDK non è disponibile per il runtime 51 | Usare il branch corretto o restare su GNOME 50 documentando il motivo |
| `flatpak-builder` non è disponibile per una build completa | Validare sintassi e pin; documentare la build non eseguita |
| Regressioni di funzionalità per permessi ridotti | Non rimuovere permessi senza test nel sandbox |
| Policy Flathub | Il manifest resta un riferimento locale; la submission va riscritta e aperta da un umano |

## 5. Criteri di accettazione

- [ ] `packaging/flatpak/io.github.MatteoR23.snip_tux.json` esiste ed è JSON
      valido.
- [ ] Il vecchio `packaging/flatpak/io.github.MatteoR23.snip_tux.yml` è
      rimosso.
- [ ] Il manifest segue la struttura di Mojitori e contiene i moduli e i
      permessi necessari all'app.
- [ ] I riferimenti attivi puntano al `.json`.
- [ ] Stato del piano aggiornato a `completato` e spostato in
      `ai/plans/completed/`.
