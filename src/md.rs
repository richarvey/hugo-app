//! Render Markdown to egui widgets (live preview), using pulldown-cmark.

use egui::{text::LayoutJob, Color32, FontId, RichText, TextFormat, Ui};

use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

pub fn render_markdown(ui: &mut Ui, md: &str) {
    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_STRIKETHROUGH);
    let parser = Parser::new_ext(md, options);
    let mut ctx = Ctx {
        ui,
        list_stack: Vec::new(),
        in_paragraph: false,
        job: LayoutJob::default(),
        quote_depth: 0,
        link: None,
        heading_size: None,
        style_stack: Vec::new(),
        in_code: false,
        code: String::new(),
        code_lang: String::new(),
    };
    for event in parser {
        ctx.event(event);
    }
    ctx.flush_paragraph();
}

#[derive(PartialEq, Clone, Copy)]
enum Style {
    Bold,
    Italic,
    Strike,
}

struct Ctx<'a> {
    ui: &'a mut Ui,
    list_stack: Vec<Option<u64>>,
    in_paragraph: bool,
    job: LayoutJob,
    quote_depth: usize,
    link: Option<String>,
    heading_size: Option<f32>,
    style_stack: Vec<Style>,
    in_code: bool,
    code: String,
    code_lang: String,
}

impl<'a> Ctx<'a> {
    fn event(&mut self, event: Event) {
        match event {
            Event::Start(tag) => match tag {
                Tag::Paragraph => {
                    self.flush_paragraph();
                    self.in_paragraph = true;
                    self.job = LayoutJob::default();
                }
                Tag::Heading { level, .. } => {
                    self.flush_paragraph();
                    self.heading_size = Some(match level {
                        HeadingLevel::H1 => 28.0,
                        HeadingLevel::H2 => 24.0,
                        HeadingLevel::H3 => 20.0,
                        HeadingLevel::H4 => 18.0,
                        HeadingLevel::H5 => 16.0,
                        HeadingLevel::H6 => 14.0,
                    });
                    self.in_paragraph = true;
                    self.job = LayoutJob::default();
                }
                Tag::List(start) => {
                    self.flush_paragraph();
                    self.list_stack.push(start);
                }
                Tag::Item => {
                    self.flush_paragraph();
                    self.in_paragraph = true;
                    self.job = LayoutJob::default();
                    let bullet = match self.list_stack.last().copied().flatten() {
                        Some(n) => format!("{n}. "),
                        None => "• ".to_string(),
                    };
                    self.job.append(&bullet, 0.0, TextFormat::simple(FontId::proportional(15.0), self.ui.visuals().text_color()));
                }
                Tag::BlockQuote(_) => {
                    self.flush_paragraph();
                    self.quote_depth += 1;
                }
                Tag::CodeBlock(kind) => {
                    self.flush_paragraph();
                    self.in_code = true;
                    self.code_lang = match kind {
                        CodeBlockKind::Fenced(l) => l.to_string(),
                        CodeBlockKind::Indented => String::new(),
                    };
                    self.code = String::new();
                }
                Tag::Emphasis => self.style_stack.push(Style::Italic),
                Tag::Strong => self.style_stack.push(Style::Bold),
                Tag::Strikethrough => self.style_stack.push(Style::Strike),
                Tag::Link { dest_url, .. } => self.link = Some(dest_url.to_string()),
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Paragraph => self.flush_paragraph(),
                TagEnd::Heading(_) => {
                    self.flush_paragraph();
                    self.heading_size = None;
                }
                TagEnd::List(_) => {
                    self.flush_paragraph();
                    self.list_stack.pop();
                }
                TagEnd::Item => {
                    if let Some(Some(n)) = self.list_stack.last_mut() {
                        *n += 1;
                    }
                    self.flush_paragraph();
                }
                TagEnd::BlockQuote(_) => {
                    self.flush_paragraph();
                    self.quote_depth = self.quote_depth.saturating_sub(1);
                }
                TagEnd::CodeBlock => self.flush_code(),
                TagEnd::Emphasis => self.style_stack.retain(|s| *s != Style::Italic),
                TagEnd::Strong => self.style_stack.retain(|s| *s != Style::Bold),
                TagEnd::Strikethrough => self.style_stack.retain(|s| *s != Style::Strike),
                TagEnd::Link => self.link = None,
                _ => {}
            },
            Event::Text(text) => {
                if self.in_code {
                    self.code.push_str(&text);
                } else {
                    self.append_text(&text);
                }
            }
            Event::Code(text) => {
                let mut f = TextFormat::simple(FontId::monospace(14.0), self.ui.visuals().text_color());
                f.background = code_bg(self.ui);
                self.job.append(&format!(" {text} "), 0.0, f);
            }
            Event::InlineHtml(html) | Event::Html(html) => self.append_text(&format!(" {html} ")),
            Event::SoftBreak | Event::HardBreak => {
                self.job.append("\n", 0.0, TextFormat::simple(FontId::proportional(15.0), self.ui.visuals().text_color()));
            }
            Event::Rule => {
                self.flush_paragraph();
                self.ui.separator();
            }
            Event::TaskListMarker(checked) => {
                self.job.append(
                    if checked { "☑ " } else { "☐ " },
                    0.0,
                    TextFormat::simple(FontId::proportional(15.0), self.ui.visuals().text_color()),
                );
            }
            _ => {}
        }
    }

    fn append_text(&mut self, text: &str) {
        let size = self.heading_size.unwrap_or(15.0);
        let bold = self.style_stack.contains(&Style::Bold);
        let italic = self.style_stack.contains(&Style::Italic);
        let strike = self.style_stack.contains(&Style::Strike);
        let linked = self.link.is_some();
        let mut color = if linked {
            self.ui.visuals().hyperlink_color
        } else {
            self.ui.visuals().strong_text_color()
        };
        if bold && !linked {
            color = self.ui.visuals().strong_text_color();
        }
        let mut f = TextFormat::simple(FontId::proportional(size), color);
        f.italics = italic;
        f.strikethrough = if strike { egui::Stroke::new(1.0_f32, color) } else { egui::Stroke::NONE };
        if linked {
            f.underline = egui::Stroke::new(1.0_f32, color);
        }
        self.job.append(text, 0.0, f);
    }

    fn flush_paragraph(&mut self) {
        if self.in_paragraph && !self.job.is_empty() {
            let indent = if self.quote_depth > 0 { 16.0 * self.quote_depth as f32 } else { 0.0 };
            let max = egui::Rect::from_min_size(
                self.ui.cursor().min + egui::vec2(indent, 0.0),
                egui::vec2((self.ui.available_width() - indent).max(0.0), f32::INFINITY),
            );
            let mut child = self.ui.new_child(egui::UiBuilder::new().max_rect(max));
            if self.quote_depth > 0 {
                let c = child.cursor().min;
                child
                    .painter()
                    .vline(c.x, egui::Rangef::new(c.y, c.y + 40.0), egui::Stroke::new(3.0_f32, child.visuals().weak_text_color()));
            }
            child.label(self.job.clone());
            child.allocate_space(egui::vec2(0.0, 6.0));
        }
        self.in_paragraph = false;
        self.job = LayoutJob::default();
    }

    fn flush_code(&mut self) {
        self.in_code = false;
        let lang = self.code_lang.clone();
        let code = std::mem::take(&mut self.code);
        let max = egui::Rect::from_min_size(self.ui.cursor().min, egui::vec2(self.ui.available_width(), f32::INFINITY));
        let mut child = self.ui.new_child(egui::UiBuilder::new().max_rect(max));
        egui::Frame::new()
            .fill(code_bg(&child))
            .inner_margin(egui::Margin::same(8))
            .show(&mut child, |ui| {
                ui.set_width(ui.available_width());
                if !lang.is_empty() {
                    ui.label(RichText::new(lang).small().weak());
                }
                ui.label(RichText::new(code).monospace().size(13.0));
            });
        self.ui.add_space(6.0);
    }
}

fn code_bg(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(30, 30, 35)
    } else {
        Color32::from_rgb(245, 245, 247)
    }
}
