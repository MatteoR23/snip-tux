//! Render every UI icon into one PNG, for a quick visual check.
use gtk4::cairo::{Context, ImageSurface};
use snip_tux::ui::icons::{self, Icon};

fn main() {
    let all = [
        Icon::Rectangle,
        Icon::Window,
        Icon::Fullscreen,
        Icon::Freeform,
        Icon::Pen,
        Icon::Highlighter,
        Icon::Eraser,
        Icon::Ruler,
        Icon::Crop,
        Icon::Zoom,
        Icon::Undo,
        Icon::Redo,
        Icon::Copy,
        Icon::Save,
        Icon::Close,
        Icon::Menu,
    ];
    let cell = 64i32;
    let mut surface =
        ImageSurface::create(gtk4::cairo::Format::ARgb32, cell * 8, cell * 2).unwrap();
    {
        let cr = Context::new(&surface).unwrap();
        cr.set_source_rgb(1.0, 1.0, 1.0);
        cr.paint().unwrap();
        for (index, icon) in all.iter().enumerate() {
            let x = ((index % 8) as f64) * f64::from(cell);
            let y = ((index / 8) as f64) * f64::from(cell);
            icons::paint(*icon, &cr, x + 16.0, y + 16.0, 32.0, (0.1, 0.1, 0.1, 1.0));
        }
    }
    // cairo is ARGB32 (BGRA on little-endian); the sheet is opaque, so alpha
    // needs no unpremultiplication.
    let stride = surface.stride() as usize;
    let (width, height) = (surface.width() as u32, surface.height() as u32);
    let data = surface.data().unwrap();
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for row in 0..height as usize {
        for column in 0..width as usize {
            let offset = row * stride + column * 4;
            rgba.extend_from_slice(&[data[offset + 2], data[offset + 1], data[offset], 255]);
        }
    }

    let path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "icon-sheet.png".to_owned());

    image::RgbaImage::from_raw(width, height, rgba)
        .unwrap()
        .save(&path)
        .unwrap();

    println!("wrote {path}");
}
