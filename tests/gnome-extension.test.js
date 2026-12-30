// Headless tests for the pure GNOME extension modules.
// Run with: gjs -m tests/gnome-extension.test.js

import {FRAME_MAGIC, PROTOCOL_VERSION, beginPid, frameHeader} from '../data/gnome-shell/snip-tux@matteor23.github.io/protocol.js';
import {monitorTuple, windowTuple} from '../data/gnome-shell/snip-tux@matteor23.github.io/geometry.js';

let failures = 0;

function check(name, condition, detail = '') {
    if (condition) {
        print(`ok - ${name}`);
    } else {
        failures++;
        printerr(`not ok - ${name}${detail ? `: ${detail}` : ''}`);
    }
}

check('protocol version is positive', PROTOCOL_VERSION >= 1);
check('frame magic is STX1', FRAME_MAGIC.join(',') === '83,84,88,49');

const header = frameHeader(1920, 1080, 7680);
check('frame header is 16 bytes', header.length === 16);
check('width is little endian u32',
    header[4] === 0x80 && header[5] === 0x07 && header[6] === 0 && header[7] === 0,
    [...header].join(','));
check('height is little endian u32',
    header[8] === 0x38 && header[9] === 0x04 && header[10] === 0 && header[11] === 0);
check('stride is little endian u32',
    header[12] === 0x00 && header[13] === 0x1e && header[14] === 0 && header[15] === 0);

let rejected = false;
try {
    frameHeader(-1, 1, 4);
} catch (error) {
    rejected = error instanceof RangeError;
}
check('negative dimensions are rejected', rejected);

const monitor = monitorTuple(
    {x: -1920, y: 0, width: 1920, height: 1080},
    1.5,
    0,
    false,
    'DP-1'
);
check('monitor tuple keeps negative origin and scale',
    monitor[0] === -1920 && monitor[1] === 0 && monitor[2] === 1920 &&
    monitor[3] === 1080 && monitor[4] === 1.5 && monitor[5] === 0 &&
    monitor[6] === false && monitor[7] === 'DP-1',
    JSON.stringify(monitor));

const badScale = monitorTuple({x: 0, y: 0, width: 10, height: 10}, 0, 0, true, '');
check('invalid scale falls back to 1', badScale[4] === 1.0);

let badGeometry = false;
try {
    monitorTuple({x: 0, y: 0, width: 0, height: 10}, 1, 0, true, 'x');
} catch (error) {
    badGeometry = error instanceof RangeError;
}
check('empty monitor geometry is rejected', badGeometry);

const window = windowTuple({x: 10, y: 20, width: 640, height: 480}, 'Editor', 'app');
check('window tuple carries geometry, title and class',
    window[0] === 10 && window[1] === 20 && window[2] === 640 &&
    window[3] === 480 && window[4] === 'Editor' && window[5] === 'app');

check('begin pid is read from the GJS argument array', beginPid([1234]) === 1234);
let badPid = false;
try {
    beginPid([0]);
} catch (error) {
    badPid = error instanceof RangeError;
}
check('zero pid is rejected', badPid);

if (failures > 0) {
    printerr(`${failures} test(s) failed`);
    imports.system.exit(1);
}
print('all GNOME extension tests passed');
