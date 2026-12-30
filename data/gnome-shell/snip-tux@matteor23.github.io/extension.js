// Optional GNOME Wayland capture bridge for Snip Tux.
//
// The extension owns the two things a regular Wayland client cannot do:
// freeze the compositor stage without the portal's flash/dialog, and let
// Snip Tux's own overlay windows sit above that freeze on every monitor. It
// does not draw the selection or editor; those stay in Snip Tux.

import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';

import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {PROTOCOL_VERSION, beginPid, frameHeader} from './protocol.js';
import {monitorTuple, windowTuple} from './geometry.js';

const BUS_NAME = 'io.github.MatteoR23.snip_tux.Gnome';
const OBJECT_PATH = '/io/github/MatteoR23/snip_tux/Gnome';
const IFACE = 'io.github.MatteoR23.snip_tux.Gnome';

const IFACE_XML = `
<node>
  <interface name="${IFACE}">
    <method name="Version">
      <arg type="u" direction="out" name="version"/>
    </method>
    <method name="Begin">
      <arg type="u" direction="in" name="pid"/>
      <arg type="s" direction="out" name="frame_path"/>
      <arg type="u" direction="out" name="width"/>
      <arg type="u" direction="out" name="height"/>
      <arg type="a(iiuudubs)" direction="out" name="monitors"/>
      <arg type="a(iiuuss)" direction="out" name="windows"/>
    </method>
    <method name="End"/>
  </interface>
</node>`;

const SIGNATURE = '(suua(iiuudubs)a(iiuuss))';

function runtimeDir() {
    return GLib.build_filenamev([GLib.get_user_runtime_dir(), 'snip-tux']);
}

function removeFile(path) {
    if (!path)
        return;
    try {
        Gio.File.new_for_path(path).delete(null);
    } catch (_) {}
}

function surfaceOf(actor) {
    const children = actor?.get_children?.() ?? [];
    for (const child of children) {
        const name = child.constructor?.$gtype?.name ?? '';
        if (name.startsWith('MetaSurface'))
            return child;
    }
    return actor?.get_last_child?.() ?? null;
}

export default class SnipTuxExtension extends Extension {
    enable() {
        this._capture = null;
        this._frameCounter = 0;
        this._dbus = Gio.DBusExportedObject.wrapJSObject(IFACE_XML, this);
        this._dbus.export(Gio.DBus.session, OBJECT_PATH);
        this._nameId = Gio.bus_own_name(
            Gio.BusType.SESSION,
            BUS_NAME,
            Gio.BusNameOwnerFlags.NONE,
            null,
            null,
            null
        );
        this._sessionId = Main.sessionMode.connect('updated', () => {
            if (Main.sessionMode.isLocked)
                this._endCapture();
        });
    }

    disable() {
        this._endCapture();
        if (this._sessionId)
            Main.sessionMode.disconnect(this._sessionId);
        this._sessionId = 0;
        if (this._dbus)
            this._dbus.unexport();
        this._dbus = null;
        if (this._nameId)
            Gio.bus_unown_name(this._nameId);
        this._nameId = 0;
    }

    Version() {
        return PROTOCOL_VERSION;
    }

    End() {
        this._endCapture();
    }

    BeginAsync(params, invocation) {
        if (this._capture) {
            invocation.return_dbus_error(
                `${IFACE}.Busy`,
                'a Snip Tux capture is already active'
            );
            return;
        }

        const pid = beginPid(params);
        const capture = {
            pid,
            invocation,
            replied: false,
            framePath: null,
            frameActor: null,
            clones: [],
            windowCreatedId: 0,
            frameWatches: [],
        };
        this._capture = capture;

        try {
            const shooter = new Shell.Screenshot();
            shooter.screenshot_stage_to_content((object, result) => {
                if (this._capture !== capture) {
                    this._cleanup(capture);
                    return;
                }
                try {
                    const [content] = shooter.screenshot_stage_to_content_finish(result);
                    this._onStageContent(capture, content);
                } catch (error) {
                    this._fail(capture, error);
                }
            });
        } catch (error) {
            this._fail(capture, error);
        }
    }

    _onStageContent(capture, content) {
        const texture = content.get_texture();
        const actor = new Clutter.Actor({
            content,
            x: 0,
            y: 0,
            width: global.stage.width,
            height: global.stage.height,
            reactive: false,
        });
        Main.layoutManager.uiGroup.add_child(actor);
        capture.frameActor = actor;

        Main.layoutManager.emit('system-modal-opened');
        if (Main.overview.visible)
            Main.overview.hide();

        capture.windowCreatedId = global.display.connect(
            'window-created',
            (_display, window) => this._onWindowCreated(capture, window)
        );

        this._writeFrame(capture, texture, (path) => {
            if (this._capture !== capture) {
                removeFile(path);
                return;
            }
            const width = texture.get_width();
            const height = texture.get_height();
            const monitors = this._monitors();
            const windows = this._windows(capture.pid);
            capture.framePath = path;
            capture.replied = true;
            capture.invocation.return_value(
                new GLib.Variant(SIGNATURE, [path, width, height, monitors, windows])
            );
        }, (error) => this._fail(capture, error));
    }

    _writeFrame(capture, texture, done, failed) {
        const sink = Gio.File.new_for_path('/dev/null').append_to(
            Gio.FileCreateFlags.NONE,
            null
        );
        Shell.Screenshot.composite_to_stream(
            texture, 0, 0, -1, -1, 1, null, 0, 0, 1, sink,
            (object, result) => {
                try {
                    sink.close(null);
                    const pixbuf = Shell.Screenshot.composite_to_stream_finish(result);
                    if (this._capture !== capture) {
                        failed(new Error('capture was cancelled'));
                        return;
                    }
                    if (pixbuf.get_n_channels() !== 4 || pixbuf.get_bits_per_sample() !== 8) {
                        throw new Error('unexpected compositor frame layout');
                    }

                    const dir = runtimeDir();
                    GLib.mkdir_with_parents(dir, 0o700);
                    const path = GLib.build_filenamev(
                        [dir, `frame-${capture.pid}-${++this._frameCounter}-${Date.now()}.stx`]
                    );
                    const output = Gio.File.new_for_path(path).replace(
                        null,
                        false,
                        Gio.FileCreateFlags.PRIVATE,
                        null
                    );
                    let written = false;
                    try {
                        output.write_all(
                            frameHeader(
                                pixbuf.get_width(),
                                pixbuf.get_height(),
                                pixbuf.get_rowstride()
                            ),
                            null
                        );
                        const pixels = pixbuf.read_pixel_bytes();
                        const size = pixels.get_size();
                        for (let offset = 0; offset < size;) {
                            const chunk = offset === 0
                                ? pixels
                                : GLib.Bytes.new_from_bytes(pixels, offset, size - offset);
                            const count = output.write_bytes(chunk, null);
                            if (count <= 0)
                                throw new Error(`short frame write at ${offset}`);
                            offset += count;
                        }
                        written = true;
                    } finally {
                        output.close(null);
                        if (!written)
                            removeFile(path);
                    }
                    done(path);
                } catch (error) {
                    failed(error);
                }
            }
        );
    }

    _monitors() {
        const monitors = [];
        const count = global.display.get_n_monitors();
        const primary = typeof global.display.get_primary_monitor === 'function'
            ? global.display.get_primary_monitor()
            : 0;
        for (let index = 0; index < count; index++) {
            const geometry = global.display.get_monitor_geometry(index);
            let scale = 1.0;
            try {
                if (typeof global.display.get_monitor_scale === 'function')
                    scale = global.display.get_monitor_scale(index);
            } catch (_) {}
            monitors.push(monitorTuple(
                geometry,
                scale,
                0,
                index === primary,
                `monitor-${index + 1}`
            ));
        }
        return monitors;
    }

    _isCapturable(window) {
        const type = window.get_window_type?.();
        if (type !== Meta.WindowType.NORMAL &&
            type !== Meta.WindowType.DIALOG &&
            type !== Meta.WindowType.MODAL_DIALOG)
            return false;
        return !window.minimized;
    }

    _windows(pid) {
        const windows = [];
        for (const actor of global.get_window_actors()) {
            const window = actor.get_meta_window?.();
            if (!window || window.get_pid() === pid || !this._isCapturable(window))
                continue;
            const rect = window.get_frame_rect();
            windows.push(windowTuple(
                rect,
                window.get_title?.() ?? '',
                window.get_wm_class?.() ?? ''
            ));
        }
        return windows;
    }

    _onWindowCreated(capture, window) {
        if (this._capture !== capture || window.get_pid() !== capture.pid)
            return;
        const actor = window.get_compositor_private();
        if (!actor)
            return;

        const frameId = actor.connect('first-frame', () => {
            if (this._capture !== capture || !capture.frameActor)
                return;
            const surface = surfaceOf(actor);
            if (!surface)
                return;
            const clone = new Clutter.Clone({source: surface, reactive: false});
            clone.add_constraint(new Clutter.BindConstraint({
                source: actor,
                coordinate: Clutter.BindCoordinate.POSITION,
            }));
            Main.layoutManager.uiGroup.insert_child_above(clone, capture.frameActor);
            capture.clones.push(clone);
            if (window.can_focus?.())
                Main.activateWindow(window);
        });
        capture.frameWatches.push({actor, id: frameId});
    }

    _fail(capture, error) {
        const message = error?.message ?? String(error);
        const invocation = capture.invocation;
        const pending = !capture.replied;
        this._cleanup(capture);
        if (pending) {
            try {
                invocation.return_dbus_error(`${IFACE}.Failed`, message);
            } catch (_) {}
        }
    }

    _endCapture() {
        if (!this._capture)
            return;
        const capture = this._capture;
        const invocation = capture.invocation;
        const pending = !capture.replied;
        this._cleanup(capture);
        if (pending) {
            try {
                invocation.return_dbus_error(`${IFACE}.Cancelled`, 'capture was cancelled');
            } catch (_) {}
        }
    }

    _cleanup(capture) {
        if (this._capture === capture)
            this._capture = null;
        if (capture.windowCreatedId) {
            global.display.disconnect(capture.windowCreatedId);
            capture.windowCreatedId = 0;
        }
        for (const {actor, id} of capture.frameWatches) {
            try {
                actor.disconnect(id);
            } catch (_) {}
        }
        capture.frameWatches = [];
        for (const clone of capture.clones)
            clone.destroy();
        capture.clones = [];
        if (capture.frameActor) {
            capture.frameActor.destroy();
            capture.frameActor = null;
        }
        removeFile(capture.framePath);
        capture.framePath = null;
    }
}
