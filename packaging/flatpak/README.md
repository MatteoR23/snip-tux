# Flatpak

`io.github.MatteoR23.snip_tux.yml` is the Flathub manifest for 0.4. It points at
the `v0.4.2` release archive. It was last built with `flatpak-builder` on
2026-12-11 against `v0.4.1`; the `v0.4.2` pin has not been rebuilt locally.

## What the manifest does

- Uses the GNOME 50 runtime and the Rust SDK extension.
- Bundles tesseract 5.5.5, leptonica 1.87.0, `tessdata_fast` and
  `gtk4-layer-shell` 1.3.0.
- Builds Snip Tux with `cargo build --release --locked --offline` and installs
  the desktop entry, metainfo, icon, man page and license files.
- Sets `TESSDATA_PREFIX=/app/share/tessdata`, because the app's native search
  paths do not include the Flatpak prefix.
- Requests Wayland, fallback X11, IPC, DRI, Pictures/Downloads, the autostart
  directory and the KDE StatusNotifier watcher.

## Build

```bash
flatpak install flathub org.gnome.Platform//50 org.gnome.Sdk//50 \
    org.freedesktop.Sdk.Extension.rust-stable//25.08 \
    org.freedesktop.Sdk.Extension.llvm20//25.08
flatpak-builder --user --install --force-clean \
    --state-dir=/tmp/snip-tux-flatpak-state \
    /tmp/snip-tux-flatpak-build io.github.MatteoR23.snip_tux.yml
```

The extension branch must match the freedesktop SDK branch used by the GNOME
runtime. Adjust `llvm20` and `25.08` if the runtime moves.

Then check:

```bash
flatpak run io.github.MatteoR23.snip_tux --doctor
flatpak run io.github.MatteoR23.snip_tux --rect
flatpak run io.github.MatteoR23.snip_tux --fullscreen
```

## Verified on 2026-12-11 (v0.4.1)

- Build completes on GNOME 50 with the Rust and LLVM extensions.
- `flatpak run io.github.MatteoR23.snip_tux --version` prints `snip-tux 0.4.1`.
- `--doctor` reports `tessdata=/app/share/tessdata installed=[eng ita osd]`.
- A test fullscreen capture with `SNIP_TUX_TEST_FRAME=1` saved a 1280×720 PNG.

Not yet verified inside the sandbox: the Wayland portal capture, layer-shell
on KDE, the clipboard keeper and the tray.

## Known risks

- `gtk4-layer-shell` is bundled, but the sandbox may filter the
  `zwlr_layer_shell_v1` protocol. If it is blocked, the Flatpak uses the portal
  and the fullscreen overlay; KDE layer-shell stays in the native package.
- The clipboard keeper through `wlr-data-control` may be filtered by the
  sandbox. Document it if it does not work.
- Autostart needs the `xdg-config/autostart:create` permission; verify that the
  entry is written and read by the desktop.
- The default save directory is `~/Pictures/Screenshots`; the manifest grants
  Pictures and Downloads. A custom directory outside those needs the file
  chooser.
- The tesseract build needs the LLVM extension for bindgen. If `llvm20` is not
  the right extension version for the chosen runtime, adjust it before
  submitting.

## Flathub policy

The official Flathub requirements include a Generative AI policy:

- Flathub manifests must not contain AI-generated or AI-assisted content.
- AI tools or agents must not open or automate submission pull requests, nor
  generate their commit messages, descriptions, review comments or replies.
- Submitters must disclose any AI-generated code, documentation, packaging or
  other material included in the application or its Flathub packaging.

This manifest and README were prepared with AI assistance. They are a **local
build reference, not a submission-ready artifact**. A human maintainer must
review and rewrite the manifest, then open the pull request through the GitHub
web interface. Do not submit this generated manifest as-is.

The submission must also disclose any AI-assisted application code or
documentation. That disclosure is the submitter's responsibility.

Flathub already hosts comparable screenshot tools (Flameshot, ksnip, Wayshot,
Gradia and others), so the category itself is not a system-utility exclusion.
The risks are the stable-only policy, the short project history and the static
permissions.

Two further requirements apply:

- The Flathub stable repository hosts stable software. 0.4 is labelled a public
  beta, and new applications must be submitted to stable first, not to the beta
  repository.
- Submissions must show a meaningful development history and real-world use.
  The project is recent, so reviewers may reject it as too early. Waiting for a
  stable release and real usage is the safer path.

## Submit

1. A human maintainer reviews and rewrites the manifest to comply with the
   Generative AI policy.
2. Fork `flathub/flathub` and follow the official submission guide; open the
   pull request from the GitHub web interface, not from an AI agent.
3. Answer the review comments; keep the repository manifest in sync.
4. When a new release is cut, update the archive URL and checksum.
