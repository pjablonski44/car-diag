use eframe::egui::{RichText, Ui};
use pulldown_cmark::{Event, Parser, Tag, TagEnd};

const GUIDE: &str = include_str!("../../../docs/ADAPTER_SETUP.md");

pub(crate) fn show(ui: &mut Ui) {
    let mut text = String::new();
    let mut list = None;
    let mut link = None;
    let mut links = Vec::new();
    for event in Parser::new(GUIDE) {
        match event {
            Event::Start(Tag::List(start)) => list = Some(start),
            Event::End(TagEnd::List(_)) => {
                list = None;
                ui.add_space(5.0);
            }
            Event::Start(Tag::Item) => match &mut list {
                Some(Some(number)) => {
                    text.push_str(&format!("{number}. "));
                    *number += 1;
                }
                _ => text.push_str("• "),
            },
            Event::Start(Tag::Link { dest_url, .. }) => link = Some((text.len(), dest_url)),
            Event::End(TagEnd::Link) => {
                if let Some((start, target)) = link.take() {
                    links.push((text[start..].to_owned(), target));
                }
            }
            Event::Text(fragment) | Event::Code(fragment) => text.push_str(&fragment),
            Event::SoftBreak | Event::HardBreak => text.push(' '),
            Event::End(TagEnd::Heading(level)) => {
                ui.add_space(8.0);
                let size = if level == pulldown_cmark::HeadingLevel::H1 {
                    21.0
                } else {
                    17.0
                };
                ui.label(RichText::new(std::mem::take(&mut text)).size(size).strong());
                ui.add_space(3.0);
            }
            Event::End(TagEnd::Paragraph | TagEnd::Item) if !text.is_empty() => {
                ui.label(std::mem::take(&mut text));
                for (label, target) in links.drain(..) {
                    ui.hyperlink_to(label, target.as_ref());
                }
                ui.add_space(3.0);
            }
            _ => {}
        }
    }
}
