//! Textura de GPU com o último quadro da tela do dispositivo.
//!
//! Os pixels saem da memória compartilhada direto para a GPU (uma única cópia), e só quando
//! chega um quadro novo.

use crate::session::Shared;
use eframe::egui::TextureId;
use eframe::egui_wgpu::RenderState;
use eframe::wgpu;

#[derive(Default)]
pub struct Video {
    texture: Option<wgpu::Texture>,
    id: Option<TextureId>,
    size: (u32, u32),
    seq: u64,
    pub rotation: i32,
}

impl Video {
    pub fn size(&self) -> Option<(u32, u32)> {
        self.id.map(|_| self.size)
    }

    pub fn texture(&self) -> Option<TextureId> {
        self.id
    }

    /// Envia o quadro mais recente para a GPU, se houver um novo.
    pub fn update(&mut self, rs: &RenderState, shared: &Shared) {
        let frame = shared.frame.lock().unwrap();
        if frame.seq == self.seq || frame.w == 0 || frame.h == 0 {
            return;
        }
        let (w, h) = (frame.w, frame.h);
        let need = w as usize * h as usize * 4;
        let data: &[u8] = match (&frame.shm, &frame.inline) {
            (Some(s), _) if s.len() >= need => &s.bytes()[..need],
            (_, Some(b)) if b.len() >= need => &b[..need],
            _ => return,
        };

        if self.texture.is_none() || self.size != (w, h) {
            let texture = rs.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("tela-do-dispositivo"),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            let mut renderer = rs.renderer.write();
            match self.id {
                Some(id) => renderer.update_egui_texture_from_wgpu_texture(&rs.device, &view, wgpu::FilterMode::Linear, id),
                None => self.id = Some(renderer.register_native_texture(&rs.device, &view, wgpu::FilterMode::Linear)),
            }
            if let Some(old) = self.texture.replace(texture) {
                old.destroy();
            }
            self.size = (w, h);
        }

        if let Some(texture) = &self.texture {
            rs.queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                data,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * w), rows_per_image: Some(h) },
                wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            );
        }
        if let Some(t) = frame.arrived {
            let skipped = if self.seq == 0 { 0 } else { frame.seq.saturating_sub(self.seq + 1) };
            shared.latency.lock().unwrap().push(t.elapsed().as_micros().min(u32::MAX as u128) as u32, skipped);
        }
        self.seq = frame.seq;
        self.rotation = frame.rotation;
    }

    pub fn free(&mut self, rs: &RenderState) {
        if let Some(id) = self.id.take() {
            rs.renderer.write().free_texture(&id);
        }
        if let Some(t) = self.texture.take() {
            t.destroy();
        }
        self.seq = 0;
    }
}
