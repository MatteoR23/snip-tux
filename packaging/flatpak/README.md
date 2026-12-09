# Flatpak

`io.github.MatteoR23.SnipTux.yml` is the Flathub manifest for 0.4. It is a
draft: it has not been built with `flatpak-builder` yet, and the tag `v0.4.0`
must exist before it can be used.

## What the manifest does

- Uses the GNOME runtime and the Rust SDK extension.
- Bundles tesseract 5.5.5, leptonica 1.87.0 and `tessdata_fast` for OCR.
- Builds Snip Tux with `cargo build --release --locked --offline` and installs
  the desktop entry, metainfo, icon, man page and license files.
- Requests Wayland, fallback X11, IPC, DRI, Pictures/Downloads, the autostart
  directory and the KDE StatusNotifier watcher.

## Build

```bash
flatpak install flathub org.gnome.Platform//49 org.gnome.Sdk//49 \
    org.freedesktop.Sdk.Extension.rust-stable//25.08 \
    org.freedesktop.Sdk.Extension.llvm20//25.08
flatpak-builder --user --install --force-clean build-dir \
    io.github.MatteoR23.SnipTux.yml
```

The extension branch must match the freedesktop SDK branch used by the GNOME
runtime. Adjust `llvm20` and `25.08` if the runtime moves.

Then check:

```bash
flatpak run io.github.MatteoR23.SnipTux --doctor
flatpak run io.github.MatteoR23.SnipTux --rect
flatpak run io.github.MatteoR23.SnipTux --fullscreen
```

## Known risks

- `gtk4-layer-shell` may not be available inside the sandbox. If it is blocked,
  the Flatpak uses the portal and the fullscreen overlay; KDE layer-shell stays
  in the native package.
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

## Submit

1. Build and run the checks above.
2. Replace the `type: git` source with the release archive once the tag exists,
   or pin the tag to a commit.
3. Fork `flathub/flathub`, add the manifest and `cargo-sources.json`, and open a
   pull request from the maintainer account.
4. Answer the review comments; keep the repository manifest in sync.
