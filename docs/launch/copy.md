# Announcement copy

Drafts for the 0.4 public beta. Keep the claims aligned with
`docs/platform-support.md`. Do not use vendor names or trademarks to describe
the product.

## One-liner

> Snip Tux is a native Linux screenshot and annotation tool with a frozen
> overlay, rectangle/window/fullscreen/freeform selection, annotations and OCR.
> Rust + GTK4, no Electron.

## Mastodon

> Snip Tux 0.4 public beta is out: a native Linux screenshot and annotation
> tool with a frozen overlay, rectangle/window/fullscreen/freeform selection,
> annotations and OCR. Rust + GTK4, X11 and Wayland. It's beta: rough edges
> expected, feedback welcome.
> https://github.com/MatteoR23/snip-tux
> #Linux #OpenSource #GTK #Rust #Wayland #Screenshot

## Bluesky

> Snip Tux 0.4 public beta: a native Linux screenshot and annotation tool.
> Frozen overlay, four capture modes, annotations and OCR. Rust + GTK4, X11 and
> Wayland. Beta, so expect rough edges; feedback welcome.
> https://github.com/MatteoR23/snip-tux

## X

> Snip Tux 0.4 public beta: native Linux screenshot + annotation. Frozen
> overlay, four modes, OCR, X11 + Wayland. Rust + GTK4, no Electron. Beta:
> feedback welcome. https://github.com/MatteoR23/snip-tux

## r/linux

**Title**

> Snip Tux 0.4 public beta – a native Linux screenshot and annotation tool

**Body**

> I built Snip Tux because I wanted a single native tool for the capture
> workflow I use every day: press a shortcut, get a frozen overlay, choose
> rectangle/window/fullscreen/freeform, then annotate or OCR before saving.
>
> It is written in Rust with GTK4 and libadwaita, and it runs on X11 and on
> Wayland through the desktop portal. There is no Electron, Qt or Python
> runtime.
>
> 0.4.0 is a public beta. The X11 path is covered by a headless test suite; the
> Wayland path is exercised by container harnesses, but real-session feedback
> is exactly what I need now. Known limits: no window mode on Wayland and no
> selection that spans two monitors.
>
> Install on Debian 13 with the `.deb` from the release page, or use the
> tarball. Flathub is in progress.
>
> Feedback, bugs and “this is how it behaves on your desktop” reports are
> welcome: https://github.com/MatteoR23/snip-tux

## r/gnome

**Title**

> Snip Tux 0.4 beta – screenshot and annotation tool using the desktop portal

**Body**

> Snip Tux is a native GTK4 screenshot and annotation tool. On GNOME Wayland
> it takes the pixels from `org.freedesktop.portal.Screenshot` and shows a
> fullscreen overlay over the frozen capture; it does not use a Shell
> extension.
>
> 0.4.0 is a public beta. The portal permission dialog and the real GNOME Shell
> path are the parts I most want tested on real sessions. Known limits: no
> window mode on Wayland and no selection across two monitors.
>
> Repository and release: https://github.com/MatteoR23/snip-tux

## r/kde

**Title**

> Snip Tux 0.4 beta – screenshot tool with layer-shell on KDE Wayland

**Body**

> Snip Tux is a native GTK4 screenshot and annotation tool. On KDE Wayland it
> uses the portal for pixels and `gtk4-layer-shell` for the overlay, with an
> optional resident clipboard keeper through `wlr-data-control`.
>
> 0.4.0 is a public beta. I am looking for feedback on Plasma 6, layer-shell
> placement and the clipboard keeper. Known limits: no window mode on Wayland
> and no selection across two monitors.
>
> Repository and release: https://github.com/MatteoR23/snip-tux

## r/rust

**Title**

> Snip Tux 0.4 beta – a GTK4 screenshot tool in Rust, from overlay to OCR

**Body**

> Snip Tux is a small native screenshot tool written in Rust with GTK4 and
> libadwaita. The interesting parts are the frozen-overlay state machine, the
> multi-output export path, the X11 SHM capture, the Wayland portal backend,
> and the OCR bridge through `leptess`.
>
> The release is a public beta. The build is reproducible in a pinned Debian 13
> container, tests are headless, and the binary is a single native executable.
> I would value feedback on the Rust/GTK structure and on the Wayland paths.
>
> https://github.com/MatteoR23/snip-tux

## r/unixporn

**Title**

> [OC] Snip Tux 0.4 beta – frozen overlay and editor

**Body**

> A native GTK4 screenshot and annotation tool for Linux. Overlay, four capture
> modes, editor and OCR; Rust + GTK4. Public beta, feedback welcome.
>
> https://github.com/MatteoR23/snip-tux

Attach the GIF, not a link-only post.

## Show HN

**Title**

> Show HN: Snip Tux – a native screenshot and annotation tool for Linux (Rust/GTK4)

**Body**

> Snip Tux is a native Linux screenshot and annotation tool I have been
> building in Rust with GTK4. It starts with a frozen overlay and a floating
> mode bar, then opens an editor with annotations, crop, undo/redo and OCR.
>
> The interesting engineering bits are the multi-output export path, the X11
> SHM capture, the Wayland portal backend, and the clipboard supervisor that
> keeps an image alive when no clipboard manager is running.
>
> 0.4.0 is a public beta. X11 is covered by a headless test suite; Wayland is
> exercised by container harnesses, and real-session feedback is what I need
> now. Known limits: no window mode on Wayland and no selection across two
> monitors.
>
> Repository: https://github.com/MatteoR23/snip-tux
>
> I am happy to answer questions about the GTK4/GLib structure, the portal
> path, or the memory measurements.

## Press email

**Subject**

> Snip Tux 0.4 – a native screenshot and annotation app for Linux

**Body**

> Hi,
>
> Snip Tux 0.4.0 is a public beta of a native Linux screenshot and annotation
> tool, written in Rust with GTK4 and libadwaita.
>
> It starts with a frozen overlay, offers rectangle/window/fullscreen/freeform
> selection, then opens an editor with annotations and OCR. It runs on X11 and
> on Wayland through the desktop portal, with no Electron, Qt or Python
> runtime. Flathub is in progress; a Debian 13 `.deb` and a tarball are
> available now.
>
> Repository: https://github.com/MatteoR23/snip-tux
> Screenshots: https://matteor23.github.io/snip-tux/
> Press material: https://github.com/MatteoR23/snip-tux/blob/main/docs/launch/press-kit.md
>
> If you want to cover it, I can provide a short demo video and answer
> technical questions. It is a beta, so the Wayland limits are explicit.
>
> Thanks,
> Matteo

## Directory blurbs

**AlternativeTo**

> Native Linux screenshot and annotation tool: frozen overlay, four capture
> modes, editor, OCR, X11 and Wayland. Rust + GTK4, GPL-3.0.

**LibHunt**

> A native Rust/GTK4 screenshot and annotation tool for Linux with a frozen
> overlay, four capture modes, an editor and OCR.

## Italian communities

**Titolo**

> Snip Tux 0.4 public beta – strumento nativo Linux per cattura e annotazione

**Testo**

> Ho pubblicato la public beta di Snip Tux, uno strumento nativo per Linux
> scritto in Rust con GTK4: overlay congelato, selezione
> rettangolo/finestra/fullscreen/freeform, editor con annotazioni e OCR.
> Funziona su X11 e su Wayland tramite il portale desktop, senza Electron, Qt o
> Python.
>
> La 0.4.0 è una beta: la parte X11 è coperta dai test headless, la parte
> Wayland dagli harness in container; mi servono soprattutto prove su sessioni
> reali. Limiti noti: niente modalità finestra su Wayland e nessuna selezione
> che attraversa due monitor.
>
> https://github.com/MatteoR23/snip-tux
