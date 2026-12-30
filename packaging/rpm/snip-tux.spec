%global debug_package %{nil}
%global _build_id_links none
%global __os_install_post %{nil}

Name: snip-tux
Version: %{snip_version}
Release: 1
Summary: Native Linux screenshot and annotation tool
License: GPL-3.0-or-later
URL: https://github.com/MatteoR23/snip-tux
AutoReqProv: no

Requires: gtk4 >= 4.18
Requires: libadwaita >= 1.7
Requires: gtk4-layer-shell
Requires: tesseract-libs
Requires: leptonica
Requires: glibc >= 2.41
Recommends: tesseract-langpack-eng
Recommends: tesseract-langpack-ita

%description
Snip Tux is a native screenshot and annotation tool for Linux with a
frozen-screen capture workflow. A capture starts immediately, in rectangle,
single window, whole desktop, or freeform mode, with a floating bar over the
frozen screen to switch mode before selecting. Multi-monitor layouts with
mixed DPI and rotated outputs are kept correct.

Captures open an editor with crop, pen, highlighter, eraser, ruler, undo/redo
and fit/100% zoom, then go to the clipboard or to disk as PNG, JPEG or WebP.

X11 and Wayland are supported. On Wayland the desktop is captured through the
screenshot portal, with a layer-shell surface on KDE. On GNOME an optional
GNOME Shell extension provides the compositor freeze, Snip Tux's own overlay
and cross-monitor selection; without it Snip Tux falls back to GNOME's native
interactive screenshot UI. The extension is installed but never enabled
automatically and is not part of the Flatpak. OCR reads text from the capture.
A tray icon, held by a supervisor that does not initialize GTK, can keep the
last capture in the clipboard when no clipboard manager is running; every
capture runs as a separate process that exits when the editor closes.

%prep

%build

%install
install -Dm0755 %{_sourcedir}/snip-tux %{buildroot}%{_bindir}/snip-tux
install -Dm0644 %{_sourcedir}/io.github.MatteoR23.snip_tux.desktop \
    %{buildroot}%{_datadir}/applications/io.github.MatteoR23.snip_tux.desktop
install -Dm0644 %{_sourcedir}/io.github.MatteoR23.snip_tux.metainfo.xml \
    %{buildroot}%{_datadir}/metainfo/io.github.MatteoR23.snip_tux.metainfo.xml
install -Dm0644 %{_sourcedir}/io.github.MatteoR23.snip_tux.svg \
    %{buildroot}%{_datadir}/icons/hicolor/scalable/apps/io.github.MatteoR23.snip_tux.svg
install -Dm0644 %{_sourcedir}/snip-tux.1 \
    %{buildroot}%{_mandir}/man1/snip-tux.1
install -Dm0644 %{_sourcedir}/gnome-shell/metadata.json \
    %{buildroot}%{_datadir}/gnome-shell/extensions/snip-tux@matteor23.github.io/metadata.json
install -Dm0644 %{_sourcedir}/gnome-shell/extension.js \
    %{buildroot}%{_datadir}/gnome-shell/extensions/snip-tux@matteor23.github.io/extension.js
install -Dm0644 %{_sourcedir}/gnome-shell/protocol.js \
    %{buildroot}%{_datadir}/gnome-shell/extensions/snip-tux@matteor23.github.io/protocol.js
install -Dm0644 %{_sourcedir}/gnome-shell/geometry.js \
    %{buildroot}%{_datadir}/gnome-shell/extensions/snip-tux@matteor23.github.io/geometry.js
install -Dm0644 %{_sourcedir}/config.toml.example \
    %{buildroot}%{_datadir}/doc/snip-tux/config.toml.example
install -Dm0644 %{_sourcedir}/LICENSE \
    %{buildroot}%{_datadir}/licenses/snip-tux/LICENSE
install -Dm0644 %{_sourcedir}/README.md \
    %{buildroot}%{_datadir}/doc/snip-tux/README.md
install -Dm0644 %{_sourcedir}/THIRD-PARTY-LICENSES.md \
    %{buildroot}%{_datadir}/doc/snip-tux/THIRD-PARTY-LICENSES.md

%files
%{_bindir}/snip-tux
%{_datadir}/applications/io.github.MatteoR23.snip_tux.desktop
%{_datadir}/metainfo/io.github.MatteoR23.snip_tux.metainfo.xml
%{_datadir}/icons/hicolor/scalable/apps/io.github.MatteoR23.snip_tux.svg
%{_mandir}/man1/snip-tux.1
%{_datadir}/gnome-shell/extensions/snip-tux@matteor23.github.io/metadata.json
%{_datadir}/gnome-shell/extensions/snip-tux@matteor23.github.io/extension.js
%{_datadir}/gnome-shell/extensions/snip-tux@matteor23.github.io/protocol.js
%{_datadir}/gnome-shell/extensions/snip-tux@matteor23.github.io/geometry.js
%{_datadir}/doc/snip-tux/config.toml.example
%license %{_datadir}/licenses/snip-tux/LICENSE
%doc %{_datadir}/doc/snip-tux/README.md
%doc %{_datadir}/doc/snip-tux/THIRD-PARTY-LICENSES.md
