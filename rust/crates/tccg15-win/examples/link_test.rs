//! Smoke test: COM + Direct2D + DirectWrite all link and initialize.

use tccg15_win::com::ComApartment;
use tccg15_win::types::COINIT_APARTMENTTHREADED;

fn main() {
    let apt = ComApartment::init(COINIT_APARTMENTTHREADED);
    println!("com initialized: {}", apt.is_ok());

    match tccg15_win::d2d::create_factory() {
        Ok(f) => {
            println!("d2d factory: {:p}", f.as_raw());
            match f.create_dc_render_target(96.0, true) {
                Ok(_) => println!("dc render target: ok"),
                Err(hr) => println!("dc render target failed: {hr:#010X}"),
            }
            match f.create_path_geometry() {
                Ok(_) => println!("path geometry: ok"),
                Err(hr) => println!("path geometry failed: {hr:#010X}"),
            }
        }
        Err(hr) => println!("d2d factory failed: {hr:#010X}"),
    }

    match tccg15_win::dwrite::create_factory() {
        Ok(f) => {
            println!("dwrite factory: {:p}", f.as_raw());
            match f.create_text_format("Segoe UI", 600, 14.0) {
                Ok(tf) => {
                    tf.set_text_alignment(tccg15_win::dwrite::DWRITE_TEXT_ALIGNMENT_LEADING);
                    println!("text format: ok, size={}", tf.font_size());
                }
                Err(hr) => println!("text format failed: {hr:#010X}"),
            }
        }
        Err(hr) => println!("dwrite factory failed: {hr:#010X}"),
    }

    println!("admin={}", tccg15_win::sys::is_admin());
    println!("data_dir={:?}", tccg15_win::sys::resolve_data_dir().path);
    println!("mem={} bytes", tccg15_win::sys::process_memory_bytes());
}
