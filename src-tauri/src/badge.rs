//! Pastille du nombre de messages non lus, dessinée à la volée avec une police du système.

use std::sync::OnceLock;

const RED: [u8; 3] = [229, 72, 77];

fn font() -> Option<&'static fontdue::Font> {
    static FONT: OnceLock<Option<fontdue::Font>> = OnceLock::new();
    FONT.get_or_init(|| {
        // Police grasse du système : Windows, puis macOS, puis Linux.
        let win = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
        let candidates = [
            format!("{win}\\Fonts\\segoeuib.ttf"),
            format!("{win}\\Fonts\\arialbd.ttf"),
            "/System/Library/Fonts/Supplemental/Arial Bold.ttf".into(),
            "/Library/Fonts/Arial Bold.ttf".into(),
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf".into(),
            "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf".into(),
            "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans-Bold.ttf".into(),
            "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf".into(),
        ];
        candidates
            .iter()
            .find_map(|f| std::fs::read(f).ok())
            .and_then(|bytes| fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default()).ok())
    })
    .as_ref()
}

pub fn label(count: u32) -> String {
    if count > 99 { "99+".into() } else { count.to_string() }
}

/// Mélange une couleur opaque dans un pixel RGBA, avec une couverture de 0 à 1.
fn blend(px: &mut [u8], rgb: [u8; 3], coverage: f32) {
    if coverage <= 0.0 { return; }
    let a = coverage.min(1.0);
    let dst_a = px[3] as f32 / 255.0;
    let out_a = a + dst_a * (1.0 - a);
    for i in 0..3 {
        let c = (rgb[i] as f32 * a + px[i] as f32 * dst_a * (1.0 - a)) / out_a.max(1e-6);
        px[i] = c.round() as u8;
    }
    px[3] = (out_a * 255.0).round() as u8;
}

/// Dessine une pastille rouge (cercle ou gélule) contenant `text` dans un tampon RGBA.
fn draw_pill(buf: &mut [u8], size: usize, cx: f32, cy: f32, height: f32, text: &str) {
    let Some(font) = font() else { return };
    let px = height * if text.len() > 2 { 0.62 } else { 0.72 };
    let glyphs: Vec<_> = text.chars().map(|c| font.rasterize(c, px)).collect();
    let text_w: f32 = glyphs.iter().map(|(m, _)| m.advance_width).sum();
    let r = height / 2.0;
    let width = (text_w + height * 0.45).max(height);
    let (left, right) = (cx - width / 2.0 + r, cx + width / 2.0 - r);

    // Gélule lissée : distance au segment central.
    for y in 0..size {
        for x in 0..size {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let nx = fx.clamp(left, right);
            let d = ((fx - nx).powi(2) + (fy - cy).powi(2)).sqrt();
            let i = (y * size + x) * 4;
            // Liseré blanc pour détacher la pastille de l'icône, puis le rouge.
            blend(&mut buf[i..i + 4], [255, 255, 255], r + 1.2 - d);
            blend(&mut buf[i..i + 4], RED, r - d + 0.5);
        }
    }

    // Texte blanc centré (centrage vertical sur la hauteur des chiffres).
    let digit_h = glyphs.iter().map(|(m, _)| m.height).max().unwrap_or(0) as f32;
    let baseline = cy + digit_h / 2.0;
    let mut pen = cx - text_w / 2.0;
    for (m, bitmap) in &glyphs {
        let gx = (pen + m.xmin as f32).round() as i32;
        let gy = (baseline - m.height as f32 - m.ymin as f32).round() as i32;
        for row in 0..m.height {
            for col in 0..m.width {
                let (x, y) = (gx + col as i32, gy + row as i32);
                if x < 0 || y < 0 || x as usize >= size || y as usize >= size { continue; }
                let i = (y as usize * size + x as usize) * 4;
                blend(&mut buf[i..i + 4], [255, 255, 255], bitmap[row * m.width + col] as f32 / 255.0);
            }
        }
        pen += m.advance_width;
    }
}

/// Icône de la zone de notification : le logo avec la pastille en haut à droite.
pub fn tray_icon(base: &[u8], size: usize, count: u32) -> Vec<u8> {
    let mut buf = base.to_vec();
    if count > 0 {
        // Pastille compacte dans le coin : le logo doit rester reconnaissable.
        let h = size as f32 * 0.44;
        let text = label(count);
        let w_extra = if text.len() > 1 { h * 0.28 * (text.len() - 1) as f32 } else { 0.0 };
        draw_pill(&mut buf, size, size as f32 - h / 2.0 - w_extra, h / 2.0, h, &text);
    }
    buf
}

/// Pastille seule pour la barre des tâches (Windows la place en bas à droite de l'icône).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn overlay(count: u32) -> (Vec<u8>, u32) {
    const SIZE: usize = 32;
    let mut buf = vec![0u8; SIZE * SIZE * 4];
    let text = label(count);
    // Plus il y a de chiffres, plus la pastille est basse, pour tenir dans les 32 px.
    let height = match text.len() { 1 => 30.0, 2 => 24.0, _ => 19.0 };
    draw_pill(&mut buf, SIZE, 16.0, 16.0, height, &text);
    (buf, SIZE as u32)
}

#[cfg(test)]
mod tests {
    /// Écrit les pastilles en RGBA brut dans SIDMAIL_BADGE_DIR, pour contrôle visuel.
    #[test]
    fn render_samples() {
        let Ok(dir) = std::env::var("SIDMAIL_BADGE_DIR") else { return };
        let base = vec![60u8; 64 * 64 * 4];
        for n in [1u32, 7, 42, 150] {
            std::fs::write(format!("{dir}/tray_{n}.rgba"), super::tray_icon(&base, 64, n)).unwrap();
            std::fs::write(format!("{dir}/overlay_{n}.rgba"), super::overlay(n).0).unwrap();
        }
        assert_eq!(super::label(150), "99+");
    }
}
