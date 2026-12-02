use eframe::egui;

#[derive(Default)]
pub(crate) struct Playback(Option<(f64, f64)>);

impl Playback {
    pub fn stop(&mut self) {
        self.0 = None;
    }

    fn position(&mut self, now: f64, end: f64) -> Option<f64> {
        let (start, position) = self.0?;
        let position = (position + (now - start).max(0.0)).min(end);
        if position >= end {
            self.stop();
        }
        Some(position)
    }

    pub fn controls(&mut self, ui: &mut egui::Ui, cursor: f64, end: f64) -> Option<f64> {
        let now = ui.input(|input| input.time);
        let position = self.position(now, end);
        if self.0.is_some() {
            if ui.button("Pause playback").clicked() {
                self.stop();
            }
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(40));
        } else if ui
            .add_enabled(end > 0.0, egui::Button::new("Play recording"))
            .clicked()
        {
            self.0 = Some((now, if cursor >= end { 0.0 } else { cursor }));
            ui.ctx().request_repaint();
        }
        position
    }
}

#[cfg(test)]
mod tests {
    use super::Playback;

    #[test]
    fn playback_advances_by_elapsed_time_and_stops_at_end() {
        let mut playback = Playback(Some((100.0, 2.0)));
        assert_eq!(playback.position(101.5, 5.0), Some(3.5));
        assert_eq!(playback.position(104.0, 5.0), Some(5.0));
        assert_eq!(playback.position(105.0, 5.0), None);
    }
}
