//! Marca Rabbit Droid (kit Rabbit Squad): assinatura da tela inicial e ícone do Dock.
//! As imagens vêm de `assets/app/` e ficam embutidas no executável.

use eframe::egui::{self, ColorImage, IconData, TextureHandle, TextureOptions};

const ASSINATURA_NEGATIVA: &[u8] = include_bytes!("../../assets/app/assinatura-negativa.png");
const ICONE_PATCH: &[u8] = include_bytes!("../../assets/app/icone-dock-256.png");

/// Decodifica um PNG de 8 bits (RGB ou RGBA) para RGBA.
fn decode(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    buf.truncate(info.buffer_size());
    let rgba = match (info.color_type, info.bit_depth) {
        (png::ColorType::Rgba, png::BitDepth::Eight) => buf,
        (png::ColorType::Rgb, png::BitDepth::Eight) => buf.as_chunks::<3>().0.iter().flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        _ => return None,
    };
    Some((info.width, info.height, rgba))
}

/// As fontes embutidas do egui não têm setas nem os símbolos de teclado do Mac (⌘ ⌥ ⇧ ⌫).
/// Usa a primeira fonte de símbolos do sistema que existir (Apple Symbols, Segoe UI Symbol ou
/// DejaVu Sans) como última opção.
pub fn install_fonts(ctx: &egui::Context) {
    let Some(bytes) = crate::plataforma::symbol_fonts().into_iter().find_map(|p| std::fs::read(p).ok()) else { return };
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert("simbolos-do-sistema".into(), std::sync::Arc::new(egui::FontData::from_owned(bytes)));
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        fonts.families.entry(family).or_default().push("simbolos-do-sistema".into());
    }
    ctx.set_fonts(fonts);
}

/// Patch na edição Maré, usado como ícone do app no Dock enquanto ele roda.
pub fn app_icon() -> Option<IconData> {
    let (width, height, rgba) = decode(ICONE_PATCH)?;
    Some(IconData { rgba, width, height })
}

/// Assinatura horizontal negativa (Papel sobre Floresta). Carregada uma vez por contexto.
pub fn signature(ctx: &egui::Context) -> Option<TextureHandle> {
    let id = egui::Id::unique("rabbit-droid-assinatura");
    if let Some(t) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) {
        return Some(t);
    }
    let (w, h, rgba) = decode(ASSINATURA_NEGATIVA)?;
    let img = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
    let tex = ctx.load_texture("rabbit-droid-assinatura", img, TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, tex.clone()));
    Some(tex)
}
