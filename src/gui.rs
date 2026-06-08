// This file defines the GUI components and interactions using egui, eframe, winit and egui-wgpu.
use eframe::egui;

/// A struct to manage multi-touch interactions for 3D visualization, including rotation, translation, and zoom.
#[allow(dead_code)]
pub struct MultiTouch {
    rotation: f32,
    translation: egui::Vec2,
    zoom: f32,
    last_touch_time: f64,
    pub should_reset: bool,
    pub should_download: bool,
}

impl Default for MultiTouch {
    fn default() -> Self {
        Self {
            rotation: 0.0,
            translation: egui::Vec2::ZERO,
            zoom: 1.0,
            last_touch_time: 0.0,
            should_reset: false,
            should_download: false,
        }
    }
}

impl MultiTouch {
    pub fn ui(&mut self, ctx: &egui::Context) {
        // Top Right: Download Button
        egui::Area::new(egui::Id::new("download_button_area"))
            .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-16.0, 16.0))
            .show(ctx, |ui| {
                // To use an SVG, you use `egui::include_image!`.
                // Note: The path is relative to this file.
                let icon = egui::include_image!(
                    "../img/download_24dp_E3E3E3_FILL0_wght400_GRAD0_opsz24.svg"
                );
                let img = egui::Image::new(icon).fit_to_exact_size(egui::vec2(24.0, 24.0));
                if ui.add(egui::Button::image(img)).clicked() {
                    self.should_download = true;
                    log::info!("Download triggered!");
                }
            });

        // Bottom Right: Reset Button
        egui::Area::new(egui::Id::new("reset_button_area"))
            .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-16.0, -16.0))
            .show(ctx, |ui| {
                let icon = egui::include_image!(
                    "../img/center_focus_strong_24dp_E3E3E3_FILL0_wght400_GRAD0_opsz24.svg"
                );
                let img = egui::Image::new(icon).fit_to_exact_size(egui::vec2(24.0, 24.0));
                if ui.add(egui::Button::image(img)).clicked() {
                    self.should_reset = true;
                    log::info!("Reset triggered!");
                }
            });
    }
}
