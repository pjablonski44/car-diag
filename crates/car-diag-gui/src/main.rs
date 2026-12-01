mod help;
mod state;
mod tpms;
mod tpms_view;
mod view;
mod worker;

use eframe::egui;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1000.0, 720.0])
            .with_min_inner_size([700.0, 520.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Car Diagnostics",
        options,
        Box::new(|cc| {
            cc.egui_ctx.set_visuals(egui::Visuals::light());
            let ctx = cc.egui_ctx.clone();
            let mut model =
                state::Model::new(worker::Worker::start(move || ctx.request_repaint())?);
            let ctx = cc.egui_ctx.clone();
            model.tpms.worker = Some(tpms::Worker::start(move || ctx.request_repaint())?);
            Ok(Box::new(App { model }))
        }),
    )
}

struct App {
    model: state::Model,
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.model.update(ui.input(|input| input.time));
        view::show(ui, &mut self.model);
        if self.model.polling() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(200));
        }
    }
}
