%global _hardened_build 1

Name:           snip-tux
Version:        0.6.0
Release:        1%{?dist}
Summary:        Native Linux screenshot and annotation tool
License:        GPL-3.0-or-later AND ((MIT OR Apache-2.0) AND NCSA) AND ((MIT OR Apache-2.0) AND Unicode-3.0) AND (0BSD OR MIT OR Apache-2.0) AND Apache-2.0 AND (Apache-2.0 OR MIT) AND (Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT) AND BSD-2-Clause AND (BSD-2-Clause OR Apache-2.0 OR MIT) AND BSD-3-Clause AND (BSD-3-Clause OR Apache-2.0) AND (CC0-1.0 OR Apache-2.0) AND MIT AND (MIT OR Apache-2.0) AND (MIT OR Apache-2.0 OR LGPL-2.1-or-later) AND (MIT OR Apache-2.0 OR Zlib) AND (MIT OR Zlib OR Apache-2.0) AND (Unlicense OR MIT) AND (Zlib OR Apache-2.0 OR MIT)
URL:            https://github.com/MatteoR23/snip-tux
Source0:        %{url}/archive/refs/tags/v%{version}.tar.gz#/%{name}-%{version}.tar.gz
Source1:        %{url}/releases/download/v%{version}/%{name}-%{version}-vendor.tar.xz

BuildRequires:  cargo-rpm-macros
BuildRequires:  rust-srpm-macros
BuildRequires:  pkgconf-pkg-config
BuildRequires:  gtk4-devel
BuildRequires:  libadwaita-devel
BuildRequires:  gtk4-layer-shell-devel
BuildRequires:  clang
BuildRequires:  clang-devel
BuildRequires:  tesseract-devel
BuildRequires:  leptonica-devel
BuildRequires:  desktop-file-utils
BuildRequires:  appstream

Recommends:     tesseract-langpack-eng
Recommends:     tesseract-langpack-ita

%description
Snip Tux is a native screenshot and annotation tool for Linux with a
frozen-screen capture workflow. A capture starts immediately, in rectangle,
single window, whole desktop, or free-form mode, with a floating bar over the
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
%autosetup -n %{name}-%{version} -p1 -a1
%cargo_prep -v vendor

%build
%cargo_build
%cargo_license_summary
%{cargo_license} > LICENSE.dependencies
%cargo_vendor_manifest

%install
install -Dpm0755 target/rpm/snip-tux %{buildroot}%{_bindir}/snip-tux
install -Dpm0644 data/io.github.MatteoR23.snip_tux.desktop \
    %{buildroot}%{_datadir}/applications/io.github.MatteoR23.snip_tux.desktop
install -Dpm0644 data/io.github.MatteoR23.snip_tux.metainfo.xml \
    %{buildroot}%{_datadir}/metainfo/io.github.MatteoR23.snip_tux.metainfo.xml
install -Dpm0644 data/icons/hicolor/scalable/apps/io.github.MatteoR23.snip_tux.svg \
    %{buildroot}%{_datadir}/icons/hicolor/scalable/apps/io.github.MatteoR23.snip_tux.svg
install -Dpm0644 data/snip-tux.1 \
    %{buildroot}%{_mandir}/man1/snip-tux.1
install -Dpm0644 data/gnome-shell/snip-tux@matteor23.github.io/metadata.json \
    %{buildroot}%{_datadir}/gnome-shell/extensions/snip-tux@matteor23.github.io/metadata.json
install -Dpm0644 data/gnome-shell/snip-tux@matteor23.github.io/extension.js \
    %{buildroot}%{_datadir}/gnome-shell/extensions/snip-tux@matteor23.github.io/extension.js
install -Dpm0644 data/gnome-shell/snip-tux@matteor23.github.io/protocol.js \
    %{buildroot}%{_datadir}/gnome-shell/extensions/snip-tux@matteor23.github.io/protocol.js
install -Dpm0644 data/gnome-shell/snip-tux@matteor23.github.io/geometry.js \
    %{buildroot}%{_datadir}/gnome-shell/extensions/snip-tux@matteor23.github.io/geometry.js
install -Dpm0644 data/config.toml.example \
    %{buildroot}%{_datadir}/doc/snip-tux/config.toml.example
install -Dpm0644 README.md \
    %{buildroot}%{_datadir}/doc/snip-tux/README.md
install -Dpm0644 THIRD-PARTY-LICENSES.md \
    %{buildroot}%{_datadir}/doc/snip-tux/THIRD-PARTY-LICENSES.md
install -Dpm0644 LICENSE \
    %{buildroot}%{_datadir}/licenses/snip-tux/LICENSE
install -Dpm0644 LICENSE.dependencies \
    %{buildroot}%{_datadir}/licenses/snip-tux/LICENSE.dependencies
install -Dpm0644 cargo-vendor.txt \
    %{buildroot}%{_datadir}/licenses/snip-tux/cargo-vendor.txt

%check
desktop-file-validate \
    %{buildroot}%{_datadir}/applications/io.github.MatteoR23.snip_tux.desktop
appstreamcli validate --no-net \
    %{buildroot}%{_datadir}/metainfo/io.github.MatteoR23.snip_tux.metainfo.xml
%{buildroot}%{_bindir}/snip-tux --version

%files
%{_bindir}/snip-tux
%{_datadir}/applications/io.github.MatteoR23.snip_tux.desktop
%{_datadir}/metainfo/io.github.MatteoR23.snip_tux.metainfo.xml
%{_datadir}/icons/hicolor/scalable/apps/io.github.MatteoR23.snip_tux.svg
%{_mandir}/man1/snip-tux.1*
%{_datadir}/gnome-shell/extensions/snip-tux@matteor23.github.io/metadata.json
%{_datadir}/gnome-shell/extensions/snip-tux@matteor23.github.io/extension.js
%{_datadir}/gnome-shell/extensions/snip-tux@matteor23.github.io/protocol.js
%{_datadir}/gnome-shell/extensions/snip-tux@matteor23.github.io/geometry.js
%{_datadir}/doc/snip-tux/config.toml.example
%doc %{_datadir}/doc/snip-tux/README.md
%doc %{_datadir}/doc/snip-tux/THIRD-PARTY-LICENSES.md
%license %{_datadir}/licenses/snip-tux/LICENSE
%license %{_datadir}/licenses/snip-tux/LICENSE.dependencies
%license %{_datadir}/licenses/snip-tux/cargo-vendor.txt

%changelog
* Wed Dec 30 2026 MatteoR91 <matteorosada@gmail.com> - 0.6.0-1
- Initial Fedora source package for COPR and package review
