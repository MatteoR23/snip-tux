# How Snip Tux differs

This is not a feature-by-feature ranking. Screenshot tools change, and the
right tool depends on the desktop and the workflow. This page explains the
choices behind Snip Tux so you can decide quickly whether it fits.

## One flow, one process

Snip Tux starts a capture immediately: a frozen screen, a floating bar with
four modes, then the editor or the clipboard. There is no launcher window and no
second application to open after the selection.

The binary is native Rust and GTK4. It does not embed a browser engine and does
not require a Python or Qt runtime.

## The frozen overlay is the centre

Rectangle, window, fullscreen and freeform are chosen from the same bar while
the screen is frozen. The mode can change before the first click without
starting over. Multi-monitor layouts with mixed DPI and rotation are handled in
the same selection.

## The editor is part of the capture

Crop, pen, highlighter, rectangle and ellipse outlines, eraser, ruler, undo and
redo are in the same window. OCR reads the capture and turns the recognised
words into a selection you can copy. You do not need a separate image editor for
the common annotation pass.

## Wayland is a first-class path, with explicit limits

On GNOME Wayland an optional GNOME-only Shell extension gives Snip Tux the
compositor freeze, its own selection overlay and cross-monitor selection; when
it is not installed or enabled, Snip Tux falls back to GNOME's native
interactive screenshot UI through the desktop portal and imports the cropped
result into its editor. On KDE Snip Tux draws its own per-output layer-shell
overlay over the frozen capture, and the clipboard keeper can use
`wlr-data-control`. The Flatpak does not include or install the extension.

The limits are stated instead of hidden: without the GNOME extension the
selection modes belong to GNOME's native UI; on KDE/wlroots window mode is
unavailable and a selection cannot span two monitors with Snip Tux's own
overlay.

## What Snip Tux does not try to do

- It is not a full image editor. For heavy retouching, use a dedicated editor.
- It does not capture video.
- It does not upload to a cloud service or require an account.
- It does not ship a plugin ecosystem.
- It does not hide a beta behind a stable label.

If your current tool already covers your workflow, keep it. If you want the
frozen-overlay flow with annotations and OCR in a small native binary, try the
beta and report what breaks.
