// Pure tuple builders for the extension's D-Bus reply.
//
// Keeping these separate from the Shell imports lets them run under plain gjs
// in the headless tests.

export function monitorTuple(geometry, scale, transform, primary, name) {
    if (!geometry || geometry.width <= 0 || geometry.height <= 0)
        throw new RangeError('invalid monitor geometry');
    if (!Number.isFinite(scale) || scale <= 0)
        scale = 1.0;
    return [
        Math.round(geometry.x),
        Math.round(geometry.y),
        Math.round(geometry.width),
        Math.round(geometry.height),
        scale,
        transform,
        Boolean(primary),
        String(name ?? ''),
    ];
}

export function windowTuple(rect, title, wmClass) {
    if (!rect || rect.width <= 0 || rect.height <= 0)
        throw new RangeError('invalid window rectangle');
    return [
        Math.round(rect.x),
        Math.round(rect.y),
        Math.round(rect.width),
        Math.round(rect.height),
        String(title ?? ''),
        String(wmClass ?? ''),
    ];
}
