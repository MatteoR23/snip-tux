// Wire protocol shared by the GNOME extension and Snip Tux.
//
// Versioned separately from the extension metadata: the app probes Version()
// before asking for a capture and falls back to the desktop portal when the
// extension is missing or speaks another protocol.

export const PROTOCOL_VERSION = 1;
export const FRAME_MAGIC = [0x53, 0x54, 0x58, 0x31]; // "STX1"

function u32(value, what) {
    if (!Number.isInteger(value) || value < 0 || value > 0xffffffff)
        throw new RangeError(`${what} is not a u32: ${value}`);
    return [
        value & 0xff,
        (value >>> 8) & 0xff,
        (value >>> 16) & 0xff,
        (value >>> 24) & 0xff,
    ];
}

// Frame file header: magic, width, height, row stride in bytes.
export function frameHeader(width, height, stride) {
    return new Uint8Array([
        ...FRAME_MAGIC,
        ...u32(width, 'width'),
        ...u32(height, 'height'),
        ...u32(stride, 'stride'),
    ]);
}
