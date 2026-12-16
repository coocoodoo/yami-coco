// External UI icon packs (~/.config/yami/ui-icons/<pack>/):
// Overrides for the built-in 7x7 status bar / UI icons (gfx::icon7).
//
// Each pack folder can contain:
//   - pack.json   (optional): {"name": "Display Title", "description": "..."}
//   - icons.json  (optional): {"wifi": ["....", ...], ...} — square N×N grids (4..=32)
//                             '#' / '@' = full theme color, ':' / '+' / '=' = 55% shaded tone, '.' / ' ' = transparent
//   - <name>.png  (optional): pixel-art PNG (<=64x64). Pure-white masks tint to theme color; colored PNGs render as-is.
//   - <name>.svg  (optional, when `svg` feature enabled): SVG rasterized to 28x28, same mono/color rule.
//
// Any icon missing from the active pack falls back seamlessly to gfx::icon7(name).

use crate::gfx::{Canvas, Img, C, R};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

#[derive(Clone)]
pub struct PackInfo {
    pub name: String,
    pub title: String,
    pub dir: PathBuf,
}

#[derive(Clone)]
enum UiGlyph {
    /// Square grid of side `size` (4..=32); values: 0 = empty, 1 = shaded (55%), 2 = full (100%)
    Grid { size: i32, cells: Vec<u8> },
    /// Straight-alpha RGBA pixels (0xAARRGGBB). If `mono`, alpha is tinted with caller color.
    Bitmap { w: i32, h: i32, px: Vec<u32>, mono: bool },
}

#[derive(Default)]
struct LoadedPack {
    name: String,
    glyphs: HashMap<String, UiGlyph>,
}

static PACK: RwLock<Option<LoadedPack>> = RwLock::new(None);

/// User directory for external UI icon packs: ~/.config/yami/ui-icons
pub fn user_dir() -> PathBuf {
    crate::paths::config_dir().join("yami/ui-icons")
}

/// Search roots in priority order (user config first, then system share dirs)
pub fn roots() -> Vec<PathBuf> {
    let mut v = vec![user_dir()];
    for d in ["/usr/local/share/yami/ui-icons", "/usr/share/yami/ui-icons"] {
        let p = PathBuf::from(d);
        if !v.contains(&p) {
            v.push(p);
        }
    }
    v
}

pub fn good_pack_name(n: &str) -> bool {
    !n.is_empty()
        && n.len() <= 64
        && !n.starts_with('.')
        && !n.chars().any(|c| c.is_control() || "/\"\\'`$;,{}<>|&#=".contains(c))
        && !matches!(n, "builtin" | "built-in" | "default")
}

/// Returns true if `dir` looks like a UI icon pack (contains pack.json, icons.json, or any .png/.svg file).
pub fn is_pack_dir(dir: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    if dir.join("icons.json").is_file() || dir.join("pack.json").is_file() {
        return true;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return false };
    for e in rd.flatten().take(128) {
        let p = e.path();
        if p.is_file() {
            if let Some(ext) = p.extension().and_then(|s| s.to_str()) {
                if ext.eq_ignore_ascii_case("png") || ext.eq_ignore_ascii_case("svg") {
                    return true;
                }
            }
        }
    }
    false
}

/// Discover all installed external UI icon packs.
pub fn list() -> Vec<PackInfo> {
    let mut out: Vec<PackInfo> = Vec::new();
    for root in roots() {
        let Ok(rd) = std::fs::read_dir(&root) else { continue };
        let mut here: Vec<PackInfo> = rd
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                let dir = e.path();
                if !good_pack_name(&name) || !is_pack_dir(&dir) {
                    return None;
                }
                let title = read_title(&dir).unwrap_or_else(|| name.clone());
                Some(PackInfo { name, title, dir })
            })
            .collect();
        here.sort_by(|a, b| crate::paths::natural(&a.name.to_lowercase(), &b.name.to_lowercase()));
        for f in here {
            if !out.iter().any(|o| o.name == f.name) {
                out.push(f);
            }
        }
    }
    out.truncate(64);
    out
}

fn read_title(dir: &Path) -> Option<String> {
    let data = crate::paths::read_capped(&dir.join("pack.json"), 64 << 10)?;
    let v: serde_json::Value = serde_json::from_slice(&data).ok()?;
    let t = v.get("name")?.as_str()?.trim();
    if t.is_empty() {
        None
    } else {
        Some(t.chars().take(40).collect())
    }
}

fn find_pack_dir(name: &str) -> Option<PathBuf> {
    if !good_pack_name(name) {
        return None;
    }
    roots().into_iter().map(|r| r.join(name)).find(|d| is_pack_dir(d))
}

fn parse_grid(rows: &[serde_json::Value]) -> Option<UiGlyph> {
    let n = rows.len();
    if !(4..=32).contains(&n) {
        return None;
    }
    let mut cells = Vec::with_capacity(n * n);
    for r in rows {
        let s = r.as_str()?;
        let mut cnt = 0usize;
        for ch in s.chars() {
            let v = match ch {
                '#' | '@' | 'X' | 'x' | '*' => 2,
                ':' | '+' | '=' | 'o' | 'O' => 1,
                _ => 0,
            };
            cells.push(v);
            cnt += 1;
        }
        if cnt != n {
            return None;
        }
    }
    Some(UiGlyph::Grid { size: n as i32, cells })
}

fn decode_png(path: &Path) -> Option<UiGlyph> {
    let bytes = crate::paths::read_capped(path, 256 << 10)?;
    let dyn_img = image::load_from_memory(&bytes).ok()?;
    let rgba = dyn_img.to_rgba8();
    let (w, h) = (rgba.width() as i32, rgba.height() as i32);
    if !(1..=64).contains(&w) || !(1..=64).contains(&h) {
        return None;
    }
    let mut px = Vec::with_capacity((w * h) as usize);
    let mut mono = true;
    let mut any_opaque = false;
    for p in rgba.pixels() {
        let [r, g, b, a] = p.0;
        if a > 16 {
            any_opaque = true;
            if r < 235 || g < 235 || b < 235 {
                mono = false;
            }
        }
        px.push((a as u32) << 24 | (r as u32) << 16 | (g as u32) << 8 | b as u32);
    }
    if !any_opaque {
        return None;
    }
    Some(UiGlyph::Bitmap { w, h, px, mono })
}

#[cfg(feature = "svg")]
fn decode_svg(path: &Path) -> Option<UiGlyph> {
    let bytes = crate::paths::read_capped(path, 256 << 10)?;
    let opt = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_data(&bytes, &opt).ok()?;
    let size = 28u32;
    let mut pm = resvg::tiny_skia::Pixmap::new(size, size)?;
    let sz = tree.size();
    if sz.width() <= 0.0 || sz.height() <= 0.0 {
        return None;
    }
    let sx = size as f32 / sz.width();
    let sy = size as f32 / sz.height();
    let s = sx.min(sy);
    let tx = (size as f32 - sz.width() * s) * 0.5;
    let ty = (size as f32 - sz.height() * s) * 0.5;
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(s, s).post_translate(tx, ty), &mut pm.as_mut());
    let mut px = Vec::with_capacity((size * size) as usize);
    let mut mono = true;
    let mut any_opaque = false;
    for c in pm.data().chunks_exact(4) {
        let a = c[3];
        let (r, g, b) = if a > 0 {
            let af = a as u32;
            (((c[0] as u32 * 255) / af).min(255) as u8, ((c[1] as u32 * 255) / af).min(255) as u8, ((c[2] as u32 * 255) / af).min(255) as u8)
        } else {
            (0, 0, 0)
        };
        if a > 16 {
            any_opaque = true;
            if r < 235 || g < 235 || b < 235 {
                mono = false;
            }
        }
        px.push((a as u32) << 24 | (r as u32) << 16 | (g as u32) << 8 | b as u32);
    }
    if !any_opaque {
        return None;
    }
    Some(UiGlyph::Bitmap { w: size as i32, h: size as i32, px, mono })
}

fn load_pack(name: &str) -> LoadedPack {
    let mut pack = LoadedPack { name: name.to_string(), glyphs: HashMap::new() };
    let Some(dir) = find_pack_dir(name) else { return pack };

    // 1. Load grid definitions from icons.json (if present)
    if let Some(data) = crate::paths::read_capped(&dir.join("icons.json"), 2 << 20) {
        if let Ok(serde_json::Value::Object(map)) = serde_json::from_slice::<serde_json::Value>(&data) {
            for (k, v) in map {
                if let Some(arr) = v.as_array() {
                    if let Some(g) = parse_grid(arr) {
                        pack.glyphs.insert(k, g);
                    }
                }
            }
        }
    }

    // 2. Load per-icon PNG/SVG overrides in the pack directory (takes precedence over icons.json)
    if let Ok(rd) = std::fs::read_dir(&dir) {
        let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
        entries.sort();
        for p in entries.into_iter().take(512) {
            let Some(stem) = p.file_stem().and_then(|s| s.to_str()) else { continue };
            let Some(ext) = p.extension().and_then(|s| s.to_str()) else { continue };
            if ext.eq_ignore_ascii_case("png") {
                if let Some(g) = decode_png(&p) {
                    pack.glyphs.insert(stem.to_string(), g);
                }
            } else if ext.eq_ignore_ascii_case("svg") {
                #[cfg(feature = "svg")]
                if !pack.glyphs.contains_key(stem) {
                    if let Some(g) = decode_svg(&p) {
                        pack.glyphs.insert(stem.to_string(), g);
                    }
                }
            }
        }
    }

    pack
}

/// Set the active external UI icon pack (empty string = built-in 7x7 icons).
pub fn set(name: &str) {
    let clean = name.trim();
    if let Ok(guard) = PACK.read() {
        if let Some(p) = guard.as_ref() {
            if p.name == clean {
                return;
            }
        } else if clean.is_empty() {
            return;
        }
    }
    let loaded = if clean.is_empty() { None } else { Some(load_pack(clean)) };
    if let Ok(mut guard) = PACK.write() {
        *guard = loaded;
    }
}

/// Force-reload the current pack from disk (e.g. after installing or editing a pack).
pub fn reload() {
    let cur = PACK.read().ok().and_then(|g| g.as_ref().map(|p| p.name.clone())).unwrap_or_default();
    let loaded = if cur.is_empty() { None } else { Some(load_pack(&cur)) };
    if let Ok(mut guard) = PACK.write() {
        *guard = loaded;
    }
}

fn draw_glyph(cv: &mut Canvas, g: &UiGlyph, x: i32, y: i32, cell: i32, c: C) {
    if cell <= 0 {
        return;
    }
    let box_sz = 7 * cell;
    match g {
        UiGlyph::Grid { size, cells } => {
            let sz = *size;
            if sz <= 0 || cells.len() != (sz * sz) as usize {
                return;
            }
            let c_dim = c.fade(0.55);
            for py in 0..box_sz {
                let sy = (py * sz / box_sz).min(sz - 1);
                let row = (sy * sz) as usize;
                for px in 0..box_sz {
                    let sx = (px * sz / box_sz).min(sz - 1);
                    match cells[row + sx as usize] {
                        2 => cv.fill(R::new(x + px, y + py, 1, 1), c),
                        1 => cv.fill(R::new(x + px, y + py, 1, 1), c_dim),
                        _ => {}
                    }
                }
            }
        }
        UiGlyph::Bitmap { w, h, px, mono } => {
            let (w, h) = (*w, *h);
            if w <= 0 || h <= 0 || px.len() != (w * h) as usize {
                return;
            }
            let ca = c.a() as f32 / 255.0;
            for py in 0..box_sz {
                let sy = (py * h / box_sz).min(h - 1);
                let row = (sy * w) as usize;
                for ox in 0..box_sz {
                    let sx = (ox * w / box_sz).min(w - 1);
                    let argb = px[row + sx as usize];
                    let a = (argb >> 24) & 255;
                    if a == 0 {
                        continue;
                    }
                    let col = if *mono {
                        c.fade(a as f32 / 255.0)
                    } else {
                        let a_out = ((a as f32 * ca).round() as u32).min(255);
                        C((a_out << 24) | (argb & 0x00ff_ffff))
                    };
                    cv.fill(R::new(x + ox, y + py, 1, 1), col);
                }
            }
        }
    }
}

/// Draw `name` from the active external pack if present; returns `true` if drawn.
pub fn draw(cv: &mut Canvas, name: &str, x: i32, y: i32, cell: i32, c: C) -> bool {
    let Ok(guard) = PACK.read() else { return false };
    let Some(pack) = guard.as_ref() else { return false };
    let Some(g) = pack.glyphs.get(name) else { return false };
    draw_glyph(cv, g, x, y, cell, c);
    true
}

/// Render preview images for a given pack name ("" = built-in 7x7) without touching global state.
pub fn preview(pack_name: &str, samples: &[&str], cell: i32, fg: C) -> Vec<Img> {
    let loaded = if pack_name.is_empty() { None } else { Some(load_pack(pack_name)) };
    let sz = (7 * cell).max(1);
    let mut out = Vec::with_capacity(samples.len());
    for &name in samples {
        let mut buf = vec![0u32; (sz * sz) as usize];
        let mut cv = Canvas::new(&mut buf, sz, sz);
        let mut drew = false;
        if let Some(p) = loaded.as_ref() {
            if let Some(g) = p.glyphs.get(name) {
                draw_glyph(&mut cv, g, 0, 0, cell, fg);
                drew = true;
            }
        }
        if !drew {
            if let Some(rows) = crate::gfx::icon7(name) {
                for (j, row) in rows.iter().enumerate() {
                    for (i, ch) in row.bytes().enumerate() {
                        if ch == b'#' {
                            cv.fill(R::new(i as i32 * cell, j as i32 * cell, cell, cell), fg);
                        }
                    }
                }
            }
        }
        out.push(Img { w: sz, h: sz, px: buf });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_parser_accepts_square_and_rejects_ragged() {
        let ok = serde_json::json!(["#..#", ".::.", ".::.", "#..#"]);
        let g = parse_grid(ok.as_array().unwrap()).unwrap();
        match g {
            UiGlyph::Grid { size, cells } => {
                assert_eq!(size, 4);
                assert_eq!(cells[0], 2);
                assert_eq!(cells[5], 1);
                assert_eq!(cells[1], 0);
            }
            _ => panic!("expected Grid"),
        }
        let bad = serde_json::json!(["###", "##", "###"]);
        assert!(parse_grid(bad.as_array().unwrap()).is_none());
    }
}
