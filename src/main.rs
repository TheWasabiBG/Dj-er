#![windows_subsystem = "windows"]

mod analyse;
mod audio;
mod download;
mod drop;
mod saved;
mod theme;
mod tools;
mod welcome;

use download::{Format, Group, Options, Player, Queue, Status, Video, plain_error};
use eframe::egui::{
    self, Align, Align2, Button, CentralPanel, Color32, ComboBox, CursorIcon, Modal, Frame, Id, Key, Label, Layout, Margin, Panel,
    ProgressBar, Rect, ResizeDirection, RichText, Role, ScrollArea, Sense, Stroke, TextEdit, Ui, UiBuilder, ViewportCommand, WidgetInfo, pos2,
    scroll_area::ScrollBarVisibility, vec2,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use saved::{Entry, Folder, Look, Settings, disk_name, load_folders, save_folders};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use theme::*;
use welcome::Welcome;
// egui_extras decodes the thumbnails, but the JPEG support is switched on through our own dependency.
use image as _;

const ICON: &[u8] = include_bytes!("../assets/icon.png");
const ROW: f32 = 56.0;
/// The strip at the top that moves the window and holds its buttons: a small control with 8 px above and below.
const TITLE: f32 = 48.0;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_icon(eframe::icon_data::from_png_bytes(ICON).unwrap_or_default())
            .with_decorations(false)
            // Djer's own takes links too.
            .with_drag_and_drop(false)
            .with_inner_size([960.0, 620.0])
            .with_min_inner_size([700.0, 580.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Djer",
        options,
        Box::new(|cc| {
            egui_extras::install_image_loaders(&cc.egui_ctx);
            let settings = Settings::load();
            theme::set_fonts(&cc.egui_ctx);
            theme::apply(&cc.egui_ctx, &settings);
            let ctx = cc.egui_ctx.clone();
            let queue = Queue::new(move || ctx.request_repaint(), true);
            queue.prepare_tools();
            let dropped = match cc.window_handle().map(|handle| handle.as_raw()) {
                Ok(RawWindowHandle::Win32(handle)) => drop::listen(handle.hwnd.get(), cc.egui_ctx.clone()),
                _ => Arc::default(),
            };
            Ok(Box::new(App {
                dropped,
                queue,
                folders: load_folders(),
                folder: 0,
                input: String::new(),
                format: Format::Mp4,
                link_error: false,
                folder_error: false,
                edit: None,
                welcome: (!settings.welcomed).then(|| Welcome::new(cc.egui_ctx.input(|i| i.time))),
                settings,
                settings_open: false,
                settings_error: false,
                history_open: false,
                clear_asked: false,
                scrub: None,
            }))
        }),
    )
}

struct App {
    queue: Queue,
    folders: Vec<Folder>,
    /// Index of the selected folder.
    folder: usize,
    input: String,
    format: Format,
    /// Shown under the link box.
    link_error: bool,
    /// Shown under the folder list.
    folder_error: bool,
    /// The folder that is open in the Edit dialog.
    edit: Option<Edit>,
    /// The first-start scene, while it is shown.
    welcome: Option<Welcome>,
    settings: Settings,
    settings_open: bool,
    /// Shown at the bottom of the settings.
    settings_error: bool,
    history_open: bool,
    /// The first of the two clicks that clear the history.
    clear_asked: bool,
    /// Where the player's timeline is held, in seconds.
    scrub: Option<f32>,
    dropped: Arc<Mutex<drop::Dropped>>,
}

struct Edit {
    index: usize,
    name: String,
    path: String,
    error: Option<&'static str>,
    /// Puts the cursor in the name box once.
    started: bool,
}

/// What the user chose for a folder in the list.
#[derive(PartialEq)]
enum FolderAction {
    Select,
    Edit,
    Open,
    Remove,
}

/// What the user clicked in the list. Applied after drawing, when the queue is unlocked again.
enum Action {
    Listen(u64),
    Select(u64, bool),
    SelectGroup(u64, bool),
    Remove(u64),
    RetrySetup,
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let c = colours(ui);
        // First, so that everything drawn later is above it and keeps its own clicks.
        let welcoming = self.welcome.as_ref().is_some_and(|welcome| !welcome.leaving());
        // The welcome can be held anywhere, to shake it.
        move_window(ui, if welcoming { f32::INFINITY } else { TITLE });
        if welcoming {
            self.show_welcome(ui);
            return;
        }
        Panel::left("folders")
            .exact_size(220.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::new().fill(c.side).inner_margin(16))
            .show(ui, |ui| self.sidebar(ui, frame));
        Panel::top("add")
            .resizable(false)
            .frame(Frame::new().fill(c.bg).inner_margin(Margin { top: TITLE as i8, ..Margin::same(16) }))
            .show(ui, |ui| self.add_bar(ui));
        Panel::bottom("download")
            .resizable(false)
            .frame(Frame::new().fill(c.bg).inner_margin(16))
            .show(ui, |ui| self.download_bar(ui));
        CentralPanel::default()
            .frame(Frame::new().fill(c.bg).inner_margin(Margin::symmetric(16, 0)))
            .show(ui, |ui| self.list(ui));
        window_buttons(ui);
        self.edit_dialog(ui, frame);
        self.settings_dialog(ui);
        self.history_dialog(ui);
        self.player_dialog(ui);
        self.take_dropped(ui);
        self.show_welcome(ui);
        resize_window(ui);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.queue.close();
    }
}

impl App {
    fn show_welcome(&mut self, ui: &mut Ui) {
        let Some(welcome) = &mut self.welcome else { return };
        let over = welcome.show(ui);
        if !welcome.leaving() {
            ui.scope(|ui| {
                ui.set_style(ui.ctx().style_of(egui::Theme::Dark));
                window_buttons(ui);
            });
            resize_window(ui);
        } else if !self.settings.welcomed {
            self.settings.welcomed = true;
            self.settings_error = !self.settings.save();
        }
        if over {
            self.welcome = None;
        }
    }

    fn replay_welcome(&mut self, ui: &Ui) {
        self.queue.stop_listening();
        self.welcome = Some(Welcome::new(ui.input(|i| i.time)));
    }

    fn sidebar(&mut self, ui: &mut Ui, frame: &eframe::Frame) {
        ui.horizontal(|ui| {
            let logo = egui::Image::from_bytes("bytes://icon.png", ICON).fit_to_exact_size(vec2(32.0, 32.0));
            let logo = ui.add(logo.sense(Sense::click()));
            logo.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Show the welcome again"));
            focus_ring(ui, &logo, RADIUS_SMALL);
            if logo.on_hover_text("Show the welcome again").clicked() {
                self.replay_welcome(ui);
            }
            ui.add(Label::new(RichText::new("Djer").font(strong(XL))).selectable(false));
            let (button, _) = ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.allocate_exact_size(vec2(CONTROL_SMALL, CONTROL_SMALL), Sense::hover())).inner;
            self.history_open |= icon_button(ui, button, "History", true, paint_clock);
        });
        ui.add_space(8.0);

        // The button stays at the bottom, and the list takes what is left.
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            let row = vec2(ui.available_width(), CONTROL);
            let add = ui.allocate_ui_with_layout(row, Layout::right_to_left(Align::Center), |ui| {
                self.settings_open |= settings_button(ui);
                let add = ui.add(Button::new("+  Add folder").min_size(vec2(ui.available_width(), CONTROL)));
                focus_ring(ui, &add, RADIUS);
                add.clicked()
            });
            if add.inner
                && let Some(folder) = rfd::FileDialog::new().set_parent(frame).pick_folder()
            {
                self.add_folder(folder);
            }
            if self.folder_error {
                error_line(ui, "The folder list was not saved. Check that this disk has free space.");
            }
            ui.add_space(8.0);
            ui.with_layout(Layout::top_down(Align::Min), |ui| self.folder_list(ui));
        });
    }

    fn folder_list(&mut self, ui: &mut Ui) {
        if self.folders.is_empty() {
            let text = RichText::new("Add a folder to choose where your downloads are saved.").color(colours(ui).text_2);
            ui.label(text);
        }
        let mut chosen = None;
        ScrollArea::vertical().scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden).auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            if !self.folders.is_empty() {
                // One background that slides to the selected folder.
                let row = glide(ui, ui.scope_id().with("selected"), self.folder as f32, 0.3);
                let top = ui.cursor().min + vec2(0.0, row * (CONTROL + 4.0));
                let rect = Rect::from_min_size(top, vec2(ui.available_width(), CONTROL));
                ui.painter().rect_filled(rect, RADIUS, colours(ui).accent_soft);
            }
            for (index, folder) in self.folders.iter().enumerate() {
                if let Some(action) = folder_row(ui, folder, index == self.folder) {
                    chosen = Some((index, action));
                }
            }
        });
        let Some((index, action)) = chosen else { return };
        match action {
            FolderAction::Select => self.folder = index,
            FolderAction::Edit => {
                let Folder { name, path } = self.folders[index].clone();
                self.edit = Some(Edit { index, name, path: path.display().to_string(), error: None, started: false });
            }
            FolderAction::Open => tools::open_folder(&self.folders[index].path),
            FolderAction::Remove => {
                self.folders.remove(index);
                if index < self.folder || self.folder == self.folders.len() {
                    self.folder = self.folder.saturating_sub(1);
                }
                self.folder_error = !save_folders(&self.folders);
            }
        }
    }

    fn add_bar(&mut self, ui: &mut Ui) {
        let c = colours(ui);
        ui.allocate_ui_with_layout(vec2(ui.available_width(), CONTROL), Layout::right_to_left(Align::Center), |ui| {
            let typed = !self.input.trim().is_empty();
            let search = typed && !self.input.split_whitespace().any(|word| download::as_link(word).is_some());
            let text = if search { "Search" } else { "Add" };
            let add = ui.add_enabled(typed, Button::new(text).min_size(vec2(80.0, CONTROL)));
            focus_ring(ui, &add, RADIUS);
            let clicked = add.on_disabled_hover_text("Paste a link or type a song first").clicked();
            let formats = [
                (Format::Mp4, "MP4", "MP4 video"),
                (Format::Mp3, "MP3", "MP3 audio"),
                (Format::Wav, "WAV", "WAV audio, large files"),
                (Format::Flac, "FLAC", "FLAC audio"),
            ];
            dropdown(ui, "Format", 88.0, &mut self.format, &formats);
            let input = ui
                .scope(|ui| {
                    make_field(ui, self.link_error);
                    ui.add(
                        TextEdit::singleline(&mut self.input)
                            .id(Id::unique("link"))
                            .font(mono(MD))
                            .hint_text(RichText::new("Paste a link or search YouTube").font(normal(MD)).color(c.text_2))
                            .align(Align2::LEFT_CENTER)
                            .margin(Margin::symmetric(12, 0))
                            .min_size(vec2(0.0, CONTROL))
                            .desired_width(f32::INFINITY),
                    )
                })
                .inner;
            input.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, "Link or search words"));
            self.link_error &= typed;
            let enter = input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if clicked || enter {
                self.add_links();
                input.request_focus();
            }
        });
        if self.link_error {
            error_line(ui, "This part is not a link. Remove it, or search for it on its own.");
        }
    }

    fn download_bar(&mut self, ui: &mut Ui) {
        let c = colours(ui);
        ui.allocate_ui_with_layout(vec2(ui.available_width(), CONTROL), Layout::right_to_left(Align::Center), |ui| {
            let count = self.queue.lock().selected();
            let folder = self.folders.get(self.folder);
            ui.scope(|ui| {
                make_primary(ui);
                let button = Button::new(RichText::new("Download").font(strong(MD)).color(c.on_accent))
                    .min_size(vec2(0.0, CONTROL));
                let button = ui.add_enabled(count > 0 && folder.is_some(), button);
                focus_ring(ui, &button, RADIUS);
                let hint = if folder.is_none() { "Add a folder first" } else { "Add or find a video and tick it first" };
                if button.on_disabled_hover_text(hint).clicked()
                    && let Some(folder) = folder
                {
                    let Settings { height, cover, open_when_done, analyse, at_once, .. } = self.settings;
                    let options = Options { format: self.format, height, cover, open_when_done, analyse };
                    self.queue.start(options, &folder.path, at_once);
                }
            });
            let text = match (count, folder) {
                (0, _) | (_, None) => "No videos selected".to_owned(),
                (1, Some(folder)) => format!("1 video to {}", folder.name),
                (_, Some(folder)) => format!("{count} videos to {}", folder.name),
            };
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add(Label::new(RichText::new(text).color(c.text_2)).truncate());
            });
        });
    }

    fn edit_dialog(&mut self, ui: &Ui, frame: &eframe::Frame) {
        let rise = dialog_rise(ui, "edit folder", self.edit.is_some());
        let Some(edit) = &mut self.edit else { return };
        let mut save = false;
        let close = dialog(ui, "edit folder", "Edit folder", rise, |ui| {
            let mut cancel = false;
            let name = text_field(ui, "Name", &mut edit.name, normal(MD), false, 0.0);
            if !edit.started {
                name.request_focus();
                edit.started = true;
            }
            ui.add_space(8.0);
            let path = text_field(ui, "Path", &mut edit.path, mono(MD), edit.error.is_some(), 88.0);
            let browse = Rect::from_min_max(pos2(ui.max_rect().right() - 80.0, path.rect.top()), pos2(ui.max_rect().right(), path.rect.bottom()));
            let browse = ui.put(browse, Button::new("Browse").min_size(vec2(80.0, CONTROL)));
            focus_ring(ui, &browse, RADIUS);
            if browse.clicked()
                && let Some(folder) = rfd::FileDialog::new().set_parent(frame).set_directory(&edit.path).pick_folder()
            {
                edit.path = folder.display().to_string();
                edit.error = None;
            }
            if path.changed() {
                edit.error = None;
            }
            if let Some(error) = edit.error {
                error_line(ui, error);
            }
            ui.add_space(16.0);
            ui.allocate_ui_with_layout(vec2(ui.available_width(), CONTROL), Layout::right_to_left(Align::Center), |ui| {
                ui.scope(|ui| {
                    make_primary(ui);
                    let text = RichText::new("Save").font(strong(MD)).color(colours(ui).on_accent);
                    let button = ui.add(Button::new(text).min_size(vec2(0.0, CONTROL)));
                    focus_ring(ui, &button, RADIUS);
                    save = button.clicked();
                });
                make_ghost(ui);
                let button = ui.add(Button::new("Cancel").min_size(vec2(0.0, CONTROL)));
                focus_ring(ui, &button, RADIUS);
                cancel = button.clicked();
            });
            save |= (name.lost_focus() || path.lost_focus()) && ui.input(|i| i.key_pressed(Key::Enter));
            cancel
        });
        if save {
            match check_folder(&self.folders, edit) {
                Ok(folder) => {
                    self.folders[edit.index] = folder;
                    self.folder_error = !save_folders(&self.folders);
                    self.edit = None;
                }
                Err(error) => {
                    edit.error = Some(error);
                    ui.memory_mut(|memory| memory.request_focus(Id::unique(("field", "Path"))));
                }
            }
        } else if close {
            self.edit = None;
        }
    }

    fn settings_dialog(&mut self, ui: &Ui) {
        let rise = dialog_rise(ui, "settings", self.settings_open);
        if !self.settings_open {
            return;
        }
        let before = self.settings.clone();
        let settings = &mut self.settings;
        let mut replay = false;
        let close = dialog(ui, "settings", "Settings", rise, |ui| {
            setting(ui, "Appearance", |ui, name| {
                let looks = [(Look::System, "System", "Same as Windows"), (Look::Light, "Light", "Light"), (Look::Dark, "Dark", "Dark")];
                dropdown(ui, name, 128.0, &mut settings.look, &looks);
            });
            setting(ui, "Colour", |ui, _| accent_picker(ui, &mut settings.accent));
            setting(ui, "Animations", |ui, name| switch(ui, name, &mut settings.animations));
            setting(ui, "Highest MP4 quality", |ui, name| {
                let sizes = [(0, "Best", "Best there is"), (1080, "1080p", "1080p"), (720, "720p", "720p"), (480, "480p", "480p")];
                dropdown(ui, name, 128.0, &mut settings.height, &sizes);
            });
            setting(ui, "Cover picture on MP3 and FLAC", |ui, name| switch(ui, name, &mut settings.cover));
            setting(ui, "Find BPM and key", |ui, name| switch(ui, name, &mut settings.analyse));
            setting(ui, "Downloads at the same time", |ui, name| {
                dropdown(ui, name, 128.0, &mut settings.at_once, &[(1, "1", "1"), (2, "2", "2"), (3, "3", "3")]);
            });
            setting(ui, "Open the folder when finished", |ui, name| switch(ui, name, &mut settings.open_when_done));
            setting(ui, concat!("Version ", env!("CARGO_PKG_VERSION")), |ui, _| {
                let button = ui.add(Button::new("Replay the welcome").min_size(vec2(0.0, CONTROL)));
                focus_ring(ui, &button, RADIUS);
                replay = button.clicked();
            });
            if self.settings_error {
                error_line(ui, "The settings were not saved. Check that this disk has free space.");
            }
            false
        });
        if self.settings != before {
            theme::apply(ui.ctx(), &self.settings);
            self.settings_error = !self.settings.save();
        }
        self.settings_open = !close && !replay;
        if replay {
            self.replay_welcome(ui);
        }
    }

    fn history_dialog(&mut self, ui: &Ui) {
        let rise = dialog_rise(ui, "history", self.history_open);
        if !self.history_open {
            self.clear_asked = false;
            return;
        }
        let mut open = None;
        let mut clear = false;
        let state = self.queue.lock();
        let close = dialog(ui, "history", "History", rise, |ui| {
            if state.history.is_empty() {
                ui.label(RichText::new("Everything you download will be listed here.").color(colours(ui).text_2));
                return false;
            }
            let height = (ui.ctx().content_rect().height() - 260.0).min(ROW * state.history.len() as f32);
            ScrollArea::vertical().scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden).max_height(height).show_rows(
                ui,
                ROW,
                state.history.len(),
                |ui, rows| {
                    for index in rows {
                        // The newest one is at the top.
                        let entry = &state.history[state.history.len() - 1 - index];
                        ui.push_id(index, |ui| {
                            if history_row(ui, entry) {
                                open = entry.file.parent().map(PathBuf::from);
                            }
                        });
                    }
                },
            );
            ui.add_space(8.0);
            make_ghost(ui);
            let text = if self.clear_asked { "Click again to clear it. The files stay." } else { "Clear history" };
            let button = ui.add(Button::new(RichText::new(text).color(colours(ui).danger)).min_size(vec2(0.0, CONTROL)));
            focus_ring(ui, &button, RADIUS);
            clear = button.clicked();
            false
        });
        std::mem::drop(state);
        if let Some(folder) = open {
            tools::open_folder(&folder);
        }
        if clear && self.clear_asked && saved::clear_history() {
            self.queue.lock().history.clear();
        }
        self.clear_asked |= clear;
        self.history_open = !close;
    }

    /// The player. Closing it stops the sound.
    fn player_dialog(&mut self, ui: &Ui) {
        let (player, video) = {
            let mut state = self.queue.lock();
            let player = state.listening.clone();
            let video = player.as_ref().and_then(|player| state.video(player.id).cloned());
            (player, video)
        };
        let rise = dialog_rise(ui, "player", player.is_some());
        let (Some(player), Some(video)) = (player, video) else { return };
        let close = dialog(ui, "player", "Listen", rise, |ui| {
            player_content(ui, &self.queue, &player, &video, &mut self.scrub);
            false
        });
        if close {
            self.queue.stop_listening();
            self.scrub = None;
        } else if !player.paused {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        }
    }

    /// Adds a dropped folder, puts a dropped link in the box, and says so while it is above it.
    fn take_dropped(&mut self, ui: &Ui) {
        let mut dropped = self.dropped.lock().unwrap();
        let (hovering, folders, text) = (dropped.hovering, std::mem::take(&mut dropped.folders), std::mem::take(&mut dropped.text));
        std::mem::drop(dropped);
        for folder in folders {
            self.add_folder(folder);
        }
        if !text.trim().is_empty() {
            self.input = text.trim().to_owned();
            self.link_error = false;
        }
        let shown = glide(ui, Id::unique("drop"), if hovering { 1.0 } else { 0.0 }, 0.15);
        if shown > 0.0 {
            let c = colours(ui);
            let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, Id::unique("drop")));
            let window = ui.ctx().content_rect();
            painter.rect_filled(window, 0.0, c.bg.gamma_multiply(0.92 * shown));
            let line = Stroke::new(2.0, c.accent.gamma_multiply(shown));
            painter.rect_stroke(window.shrink(16.0), RADIUS, line, egui::StrokeKind::Inside);
            let colour = c.text.gamma_multiply(shown);
            painter.text(window.center(), Align2::CENTER_CENTER, "Drop a link or a folder", strong(XL), colour);
        }
    }

    fn add_folder(&mut self, path: PathBuf) {
        self.folder = self.folders.iter().position(|other| other.path == path).unwrap_or_else(|| {
            self.folders.push(Folder::new(path));
            self.folders.len() - 1
        });
        self.folder_error = !save_folders(&self.folders);
    }

    /// Adds every link and leaves the rest in the box to be corrected. Without any link, searches for the words.
    fn add_links(&mut self) {
        self.input = self.queue.add(&self.input);
        self.link_error = !self.input.is_empty();
    }

    fn list(&mut self, ui: &mut Ui) {
        let state = self.queue.lock();
        let mut action = None;

        if let Some(setup) = &state.setup {
            ui.add_space(16.0);
            if setup_notice(ui, setup) {
                action = Some(Action::RetrySetup);
            }
        }

        if state.groups.is_empty() {
            let top = (ui.available_height() / 2.0 - 32.0).max(16.0);
            ui.add_space(top);
            ui.vertical_centered(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.label(RichText::new("No videos yet").font(strong(LG)));
                ui.label(RichText::new("Paste a link or type a song above, or drop a link here.").color(colours(ui).text_2));
            });
        } else {
            ScrollArea::vertical().scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden).auto_shrink(false).show(
                ui,
                |ui| {
                    for group in &state.groups {
                        ui.add_space(if group.id == state.groups[0].id { 16.0 } else { 8.0 });
                        if !group.title.is_empty() || group.videos.is_empty() {
                            row(ui, group.id, |ui, rect| group_row(ui, rect, group, &mut action));
                        }
                        for video in &group.videos {
                            let in_playlist = !group.title.is_empty();
                            row(ui, video.id, |ui, rect| video_row(ui, rect, video, &self.folders, in_playlist, &mut action));
                        }
                    }
                    ui.add_space(8.0);
                },
            );
        }

        std::mem::drop(state);
        match action {
            Some(Action::Listen(id)) => self.queue.listen(id),
            Some(Action::Select(id, selected)) => self.queue.select(id, selected),
            Some(Action::SelectGroup(id, selected)) => self.queue.select_group(id, selected),
            Some(Action::Remove(id)) => self.queue.remove(id),
            Some(Action::RetrySetup) => self.queue.prepare_tools(),
            None => {}
        }
    }

}

/// The folder as edited, or what is wrong with its path.
fn check_folder(folders: &[Folder], edit: &Edit) -> Result<Folder, &'static str> {
    // Explorer's "Copy as path" adds quotes.
    let path = PathBuf::from(edit.path.trim().trim_matches('"'));
    if !path.is_absolute() || !path.is_dir() {
        return Err("This folder doesn't exist. Check the path, or choose one with Browse.");
    }
    if folders.iter().enumerate().any(|(index, other)| index != edit.index && other.path == path) {
        return Err("This folder is already in your list. Choose another one.");
    }
    let name = edit.name.split_whitespace().collect::<Vec<_>>().join(" ");
    Ok(if name.is_empty() { Folder::new(path) } else { Folder { path, name } })
}

/// How far a dialog has come up, from 0 to 1. Has to be called while it is closed too.
fn dialog_rise(ui: &Ui, id: &str, open: bool) -> f32 {
    let seconds = if open { time(ui, 0.25) } else { 0.0 };
    ui.ctx().animate_bool_with_time_and_easing(Id::unique((id, "rise")), open, seconds, egui::emath::easing::cubic_out)
}

/// Shows a dialog over the window. `content` returns true to close it. Returns true when it has to close.
fn dialog(ui: &Ui, id: &str, title: &str, rise: f32, content: impl FnOnce(&mut Ui) -> bool) -> bool {
    let id = Id::unique(id);
    let area = Modal::default_area(id).anchor(Align2::CENTER_CENTER, vec2(0.0, 24.0 * (1.0 - rise)));
    let modal = Modal::new(id).area(area).frame(Frame::popup(ui.style()).inner_margin(24)).show(ui.ctx(), |ui| {
        ui.set_width(400.0);
        ui.multiply_opacity(rise);
        let (heading, _) = ui.allocate_exact_size(vec2(ui.available_width(), CONTROL_SMALL), Sense::hover());
        ui.painter().text(heading.left_center(), Align2::LEFT_CENTER, title, strong(XL), colours(ui).text);
        ui.add_space(8.0);
        let close = content(ui);
        let cross = Rect::from_min_size(pos2(heading.right() - CONTROL_SMALL, heading.top()), vec2(CONTROL_SMALL, CONTROL_SMALL));
        icon_button(ui, cross, "Close", true, paint_cross) || close
    });
    modal.should_close() || modal.inner
}

/// A labelled text box, with `right` pixels kept free beside it.
fn text_field(ui: &mut Ui, label: &str, text: &mut String, font: egui::FontId, invalid: bool, right: f32) -> egui::Response {
    ui.label(RichText::new(label).font(medium(MD)));
    let field = ui
        .scope(|ui| {
            make_field(ui, invalid);
            ui.add(
                TextEdit::singleline(text)
                    .id(Id::unique(("field", label)))
                    .font(font)
                    .align(Align2::LEFT_CENTER)
                    .margin(Margin::symmetric(12, 0))
                    .min_size(vec2(0.0, CONTROL))
                    .desired_width(ui.available_width() - right),
            )
        })
        .inner;
    field.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, label));
    field
}

/// One row of the settings: its name on the left and its control on the right.
fn setting(ui: &mut Ui, name: &str, control: impl FnOnce(&mut Ui, &str)) {
    ui.allocate_ui_with_layout(vec2(ui.available_width(), CONTROL), Layout::right_to_left(Align::Center), |ui| {
        control(ui, name);
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.label(name));
    });
}

/// Each option is its value, its short name for the closed dropdown, and its name in the list.
fn dropdown<T: Copy + PartialEq>(ui: &mut Ui, name: &str, width: f32, value: &mut T, options: &[(T, &str, &str)]) {
    ui.scope(|ui| {
        make_field(ui, false);
        ui.spacing_mut().button_padding.x = 12.0;
        let shown = options.iter().find(|(option, ..)| option == value).map_or("", |(_, short, _)| short);
        let button = ComboBox::from_id_salt(name)
            .width(width)
            .selected_text(shown)
            .icon(|ui, rect, _, _| paint_chevron(ui, rect))
            .show_ui(ui, |ui| {
                // The chosen row is grey, like everything that is chosen.
                ui.visuals_mut().selection.stroke.color = colours(ui).text;
                let widgets = &mut ui.visuals_mut().widgets;
                widgets.inactive.bg_stroke = Stroke::NONE;
                widgets.hovered.bg_stroke = Stroke::NONE;
                widgets.active.bg_stroke = Stroke::NONE;
                for (option, _, long) in options {
                    ui.selectable_value(value, *option, *long);
                }
            })
            .response;
        button.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, name));
        focus_ring(ui, &button, RADIUS);
    });
}

fn switch(ui: &mut Ui, name: &str, on: &mut bool) {
    let c = colours(ui);
    let (rect, response) = ui.allocate_exact_size(vec2(40.0, 24.0), Sense::click());
    if response.clicked() {
        *on = !*on;
    }
    response.widget_info(|| WidgetInfo::selected(Role::Switch, true, *on, name));
    let slide = glide(ui, response.id.with("slide"), if *on { 1.0 } else { 0.0 }, 0.15);
    let off = colours(ui).switch_off;
    ui.painter().rect_filled(rect, 12.0, off.lerp_to_gamma(c.accent_bg, slide));
    let knob = pos2(egui::lerp(rect.left() + 12.0..=rect.right() - 12.0, slide), rect.center().y);
    ui.painter().circle_filled(knob, 9.0, Color32::WHITE.lerp_to_gamma(c.on_accent, slide));
    focus_ring(ui, &response, 12);
}

fn accent_picker(ui: &mut Ui, chosen: &mut usize) {
    // Drawn from the right, so the last one goes first.
    for (index, accent) in ACCENTS.iter().enumerate().rev() {
        let (rect, response) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::click());
        if response.clicked() {
            *chosen = index;
        }
        let selected = *chosen == index;
        response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, selected, accent.name));
        let size = glide(ui, response.id.with("size"), if selected { 14.0 } else { 10.0 }, 0.2);
        ui.painter().circle_filled(rect.center(), size, accent.fill);
        if selected {
            paint_tick(ui, rect.center(), Color32::WHITE);
        }
        focus_ring(ui, &response, 16);
        response.on_hover_text(accent.name);
    }
}

/// The window has no Windows title bar, so its top strip moves it. A double click fills the screen or goes back.
/// `height` is how much of the window, from its top, can be used to drag it.
fn move_window(ui: &Ui, height: f32) {
    let window = ui.ctx().content_rect();
    let strip = Rect::from_min_max(window.min, pos2(window.right(), window.bottom().min(window.top() + height))).shrink(RESIZE_EDGE);
    let strip = ui.interact(strip, Id::unique("move window"), Sense::DRAG | Sense::CLICK);
    if strip.double_clicked() {
        let maximized = ui.input(|i| i.viewport().maximized.unwrap_or(false));
        ui.ctx().send_viewport_cmd(ViewportCommand::Maximized(!maximized));
    } else if strip.drag_started_by(egui::PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
}

fn window_buttons(ui: &Ui) {
    let window = ui.ctx().content_rect();
    // The close button lines up with the remove buttons in the list.
    let close = Rect::from_min_size(pos2(window.right() - 16.0 - CONTROL_SMALL, window.top() + 8.0), vec2(CONTROL_SMALL, CONTROL_SMALL));
    if icon_button(ui, close.translate(vec2(-CONTROL_SMALL - 8.0, 0.0)), "Minimise", true, paint_minimise) {
        ui.ctx().send_viewport_cmd(ViewportCommand::Minimized(true));
    }
    if icon_button(ui, close, "Close Djer", true, paint_cross) {
        ui.ctx().send_viewport_cmd(ViewportCommand::Close);
    }
}

/// Windows resizes a window by its frame, which went with the title bar.
fn resize_window(ui: &Ui) {
    if ui.input(|i| i.viewport().maximized.unwrap_or(false)) {
        return;
    }
    let Some(pointer) = ui.input(|i| i.pointer.hover_pos()) else { return };
    let Some(direction) = resize_direction(ui.ctx().content_rect(), pointer) else { return };
    // Not while something else, such as text, is being dragged past the edge.
    if ui.input(|i| i.pointer.any_down() && !i.pointer.any_pressed()) {
        return;
    }
    ui.ctx().set_cursor_icon(match direction {
        ResizeDirection::North | ResizeDirection::South => CursorIcon::ResizeVertical,
        ResizeDirection::East | ResizeDirection::West => CursorIcon::ResizeHorizontal,
        ResizeDirection::NorthEast | ResizeDirection::SouthWest => CursorIcon::ResizeNeSw,
        ResizeDirection::NorthWest | ResizeDirection::SouthEast => CursorIcon::ResizeNwSe,
    });
    if ui.input(|i| i.pointer.primary_pressed()) {
        ui.ctx().send_viewport_cmd(ViewportCommand::BeginResize(direction));
    }
}

const RESIZE_EDGE: f32 = 6.0;

fn resize_direction(window: Rect, pointer: egui::Pos2) -> Option<ResizeDirection> {
    let (left, right) = (pointer.x < window.left() + RESIZE_EDGE, pointer.x > window.right() - RESIZE_EDGE);
    let (top, bottom) = (pointer.y < window.top() + RESIZE_EDGE, pointer.y > window.bottom() - RESIZE_EDGE);
    Some(match (top, bottom, left, right) {
        (true, _, true, _) => ResizeDirection::NorthWest,
        (true, _, _, true) => ResizeDirection::NorthEast,
        (_, true, true, _) => ResizeDirection::SouthWest,
        (_, true, _, true) => ResizeDirection::SouthEast,
        (true, ..) => ResizeDirection::North,
        (_, true, ..) => ResizeDirection::South,
        (_, _, true, _) => ResizeDirection::West,
        (_, _, _, true) => ResizeDirection::East,
        _ => return None,
    })
}

/// An icon and a wrapped message, for under the box it belongs to.
fn error_line(ui: &mut Ui, text: &str) {
    let danger = colours(ui).danger;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().interact_size.y = 0.0;
        let (icon, _) = ui.allocate_exact_size(vec2(16.0, 18.0), Sense::hover());
        paint_alert(ui, icon.center(), danger);
        ui.add(Label::new(RichText::new(text).font(medium(MD)).color(danger)).wrap());
    });
}

/// Returns true when the user clicked "Try again".
fn setup_notice(ui: &mut Ui, setup: &Result<&'static str, String>) -> bool {
    let c = colours(ui);
    let fill = if setup.is_ok() { c.inset } else { c.danger_soft };
    let frame = Frame::new().fill(fill).corner_radius(RADIUS).inner_margin(Margin::symmetric(16, 12));
    frame
        .show(ui, |ui| match setup {
            Ok(step) => {
                ui.horizontal(|ui| {
                    ui.spacing_mut().interact_size.y = 0.0;
                    if ui.style().animation_time > 0.0 {
                        ui.add(egui::Spinner::new().size(16.0).color(c.accent));
                    }
                    ui.label(*step);
                    ui.add_space(ui.available_width());
                });
                false
            }
            Err(error) => {
                ui.set_min_width(ui.available_width());
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().interact_size.y = 0.0;
                    let (icon, _) = ui.allocate_exact_size(vec2(16.0, 18.0), Sense::hover());
                    paint_alert(ui, icon.center(), c.danger);
                    let text = format!("Djer couldn't finish setting up. {}", plain_error(error));
                    ui.add(Label::new(text).wrap()).on_hover_text(error);
                });
                ui.horizontal(|ui| {
                    ui.add_space(24.0); // Lines the button up with the text above.
                    ui.spacing_mut().button_padding.x = 12.0;
                    ui.spacing_mut().interact_size.y = CONTROL_SMALL;
                    let again = ui.add(Button::new("Try again").corner_radius(RADIUS_SMALL));
                    focus_ring(ui, &again, RADIUS_SMALL);
                    again.clicked()
                })
                .inner
            }
        })
        .inner
}

/// Makes room for one list row, and draws it only when it is on screen or one step away for the keyboard.
fn row(ui: &mut Ui, id: u64, draw: impl FnOnce(&mut Ui, Rect)) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
    // Also for rows that are not drawn, so they don't fade in when scrolled to.
    let shown = appear(ui, Id::unique(("row", id)), 0.25);
    if ui.clip_rect().expand(2.0 * ROW).intersects(rect) {
        let rect = rect.translate(vec2(0.0, 8.0 * (1.0 - shown)));
        let mut ui = ui.new_child(UiBuilder::new().id_salt(id).max_rect(rect));
        ui.multiply_opacity(shown);
        draw(&mut ui, rect);
    }
}

fn folder_row(ui: &mut Ui, folder: &Folder, selected: bool) -> Option<FolderAction> {
    let c = colours(ui);
    let name = &folder.name;
    let (rect, row) = ui.allocate_exact_size(vec2(ui.available_width(), CONTROL), Sense::click());
    row.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, selected, name));
    let hovered = ui.rect_contains_pointer(rect);
    if hovered {
        ui.painter().rect_filled(rect, RADIUS, c.hover);
    }
    if row.has_focus() {
        ui.painter().rect_stroke(rect, RADIUS, Stroke::new(2.0, c.accent), egui::StrokeKind::Inside);
    }
    if row.gained_focus() {
        row.scroll_to_me(None);
    }

    let colour = if selected { c.text } else { c.text_2 };
    let icon = Rect::from_min_size(pos2(rect.left() + 12.0, rect.center().y - 6.0), vec2(18.0, 13.0));
    let id = ui.scope_id().with(("folder icon", &folder.path));
    // Opens a little too far and settles. Closes faster, without that.
    let (seconds, easing) = if selected { (0.35, egui::emath::easing::back_out as fn(f32) -> f32) } else { (0.2, egui::emath::easing::cubic_out as _) };
    let open = ui.ctx().animate_bool_with_time_and_easing(id, selected, time(ui, seconds), easing);
    let icon = icon.translate(vec2(0.0, 2.0 * open));
    paint_folder(ui, icon, open, if selected { c.accent } else { colour }, Some(c.text));

    let text = Rect::from_min_max(pos2(icon.right() + 8.0 + 4.0 * open, rect.top()), pos2(rect.right() - 40.0, rect.bottom()));
    let font = if selected { medium(MD) } else { normal(MD) };
    ui.new_child(UiBuilder::new().max_rect(text).layout(Layout::left_to_right(Align::Center)))
        .add(Label::new(RichText::new(name).font(font).color(colour)).truncate().selectable(false));

    let close = Rect::from_center_size(pos2(rect.right() - 20.0, rect.center().y), vec2(CONTROL_SMALL, CONTROL_SMALL));
    let forget = cross(ui, close, &format!("Remove {name} from this list"), hovered || row.has_focus());
    let mut action = None;
    if row.clicked() {
        action = Some(FolderAction::Select);
    }
    if forget {
        action = Some(FolderAction::Remove);
    }
    if row.has_focus() && ui.input(|i| i.key_pressed(Key::F2)) {
        action = Some(FolderAction::Edit);
    }
    row.context_menu(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.set_width(180.0);
        for (icon, label, colour, choice) in [
            (paint_pencil as Icon, "Edit", c.text, FolderAction::Edit),
            (paint_open_folder, "Open folder", c.text, FolderAction::Open),
            (paint_bin, "Remove from list", c.danger, FolderAction::Remove),
        ] {
            if menu_item(ui, icon, label, colour) {
                action = Some(choice);
                ui.close();
            }
        }
    });
    action
}

type Icon = fn(&Ui, egui::Pos2, Color32);

fn menu_item(ui: &mut Ui, icon: Icon, label: &str, colour: Color32) -> bool {
    let (rect, item) = ui.allocate_exact_size(vec2(ui.available_width(), CONTROL_SMALL), Sense::click());
    item.widget_info(|| WidgetInfo::labeled(Role::MenuItem, true, label));
    if item.hovered() {
        ui.painter().rect_filled(rect, RADIUS_SMALL, colours(ui).hover);
    }
    // Inside the item, because the menu cuts off anything outside it.
    if item.has_focus() {
        ui.painter().rect_stroke(rect, RADIUS_SMALL, Stroke::new(2.0, colours(ui).accent), egui::StrokeKind::Inside);
    }
    icon(ui, pos2(rect.left() + 16.0, rect.center().y), colour);
    ui.painter().text(pos2(rect.left() + 32.0, rect.center().y), Align2::LEFT_CENTER, label, normal(MD), colour);
    item.clicked()
}

/// The gear turns while the pointer is on it.
fn settings_button(ui: &mut Ui) -> bool {
    let button = ui.add(Button::new("").min_size(vec2(CONTROL, CONTROL)));
    button.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Settings"));
    let turn = glide(ui, ui.scope_id().with("gear"), if button.hovered() { 1.0 } else { 0.0 }, 0.35);
    paint_gear(ui, button.rect.center(), turn * std::f32::consts::FRAC_PI_2, colours(ui).text);
    focus_ring(ui, &button, RADIUS);
    button.on_hover_text("Settings").clicked()
}

fn cross(ui: &Ui, rect: Rect, label: &str, visible: bool) -> bool {
    icon_button(ui, rect, label, visible, paint_cross)
}

/// A small button with only an icon. It stays reachable by keyboard while it is not drawn.
fn icon_button(ui: &Ui, rect: Rect, label: &str, visible: bool, icon: Icon) -> bool {
    let c = colours(ui);
    let button = ui.interact(rect, ui.scope_id().with(("icon button", label)), Sense::click());
    button.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    if visible || button.has_focus() {
        if button.hovered() {
            ui.painter().rect_filled(rect, RADIUS_SMALL, c.hover);
        }
        icon(ui, rect.center(), c.text_2);
    }
    focus_ring(ui, &button, RADIUS_SMALL);
    button.on_hover_text(label).clicked()
}

/// `ticked` is None when only some of the videos are. Returns true when clicked.
fn checkbox(ui: &Ui, rect: Rect, ticked: Option<bool>, label: &str) -> bool {
    let centre = pos2(rect.left() + 10.0, rect.center().y);
    let area = Rect::from_center_size(centre, vec2(24.0, 24.0));
    let response = ui.interact(area, ui.scope_id().with("tick"), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, ticked == Some(true), label));
    let filled = glide(ui, response.id.with("filled"), if ticked == Some(false) { 0.0 } else { 1.0 }, 0.15);
    paint_checkbox(ui, centre, ticked, filled, response.hovered());
    focus_ring(ui, &response, RADIUS_SMALL);
    response.clicked()
}

/// `right` is the room kept free for the remove button (32) and, on videos, the time (64), with their gaps.
fn text_area(ui: &mut Ui, rect: Rect, left: f32, right: f32, top: f32) -> Ui {
    let area = Rect::from_min_max(pos2(left, rect.top() + top), pos2(rect.right() - right, rect.bottom()));
    let mut ui = ui.new_child(UiBuilder::new().max_rect(area).layout(Layout::top_down(Align::Min)));
    ui.spacing_mut().item_spacing.y = 4.0;
    ui.spacing_mut().interact_size.y = 0.0;
    ui
}

fn remove_button(ui: &Ui, rect: Rect, label: &str) -> bool {
    let centre = pos2(rect.right() - CONTROL_SMALL / 2.0, rect.center().y);
    cross(ui, Rect::from_center_size(centre, vec2(CONTROL_SMALL, CONTROL_SMALL)), label, true)
}

/// A state: its icon in colour, its words, and the full text on hover.
fn state_line(ui: &mut Ui, icon: Icon, icon_colour: Color32, text: &str, colour: Color32, full: &str) {
    ui.horizontal(|ui| {
        let (area, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
        icon(ui, area.center(), icon_colour);
        ui.add(Label::new(RichText::new(text).color(colour)).truncate().show_tooltip_when_elided(false)).on_hover_text(full);
    });
}

/// The heading of a playlist, or the single row of a link that is loading or failed.
fn group_row(ui: &mut Ui, rect: Rect, group: &Group, action: &mut Option<Action>) {
    let c = colours(ui);
    let selectable = group.videos.iter().filter(|video| video.can_select()).count();
    let selected = group.videos.iter().filter(|video| video.can_select() && video.selected).count();
    if selectable > 0 {
        let ticked = if selected > 0 && selected < selectable { None } else { Some(selected > 0) };
        if checkbox(ui, rect, ticked, if group.search { "Select every result" } else { "Select the whole playlist" }) {
            *action = Some(Action::SelectGroup(group.id, selected < selectable));
        }
    } else if group.loading && ui.style().animation_time > 0.0 {
        let area = Rect::from_center_size(pos2(rect.left() + 10.0, rect.center().y), vec2(16.0, 16.0));
        ui.put(area, egui::Spinner::new().size(16.0).color(c.accent));
    }
    {
        let title = match group.title.as_str() {
            "" if group.search => RichText::new(&group.link).font(medium(MD)),
            "" => RichText::new(&group.link).font(mono(MD)),
            title => RichText::new(title).font(strong(LG)),
        };
        let top = centred_top(ui, ROW, &[strong(LG), normal(MD)]);
        let ui = &mut text_area(ui, rect, rect.left() + 36.0, 48.0, top);
        ui.add(Label::new(title).truncate());
        match &group.error {
            Some(error) => state_line(ui, paint_alert, c.danger, &plain_error(error), c.danger, error),
            None if group.videos.is_empty() => {
                ui.label(RichText::new("Finding the videos").color(c.text_2));
            }
            None => {
                let saved = group.videos.iter().filter(|video| video.status == Status::Done).count();
                let saved = if saved > 0 { format!(", {saved} saved") } else { String::new() };
                ui.label(RichText::new(format!("{selected} of {selectable} selected{saved}")).color(c.text_2));
            }
        }
    }
    if remove_button(ui, rect, "Remove this link and its videos") {
        *action = Some(Action::Remove(group.id));
    }
}

fn video_row(
    ui: &mut Ui,
    rect: Rect,
    video: &Video,
    folders: &[Folder],
    in_playlist: bool,
    action: &mut Option<Action>,
) {
    let c = colours(ui);
    let rect = Rect::from_min_max(pos2(rect.left() + if in_playlist { 16.0 } else { 0.0 }, rect.top()), rect.max);
    if video.can_select() && checkbox(ui, rect, Some(video.selected), &format!("Select {}", video.title)) {
        *action = Some(Action::Select(video.id, !video.selected));
    }

    let picture = Rect::from_min_size(pos2(rect.left() + 36.0, rect.top()), vec2(100.0, ROW));
    ui.painter().rect_filled(picture, RADIUS_SMALL, c.interactive);
    if !video.thumbnail.is_empty() {
        egui::Image::new(&video.thumbnail).corner_radius(RADIUS_SMALL).show_loading_spinner(false).paint_at(ui, picture);
    }
    if listen_button(ui, picture.center(), &video.title) {
        *action = Some(Action::Listen(video.id));
    }

    {
        // A title without a status line below it is centred.
        let fonts = [medium(MD), normal(MD)];
        let top = centred_top(ui, ROW, if video.status == Status::Ready && video.saved.is_empty() { &fonts[..1] } else { &fonts });
        let ui = &mut text_area(ui, rect, picture.right() + 16.0, 120.0, top);
        let faded = video.can_select() && !video.selected;
        let title = RichText::new(&video.title).font(medium(MD)).color(if faded { c.text_2 } else { c.text });
        ui.add(Label::new(title).truncate());
        let folder = folders.iter().find(|folder| folder.path == video.folder);
        let folder = folder.map_or_else(|| disk_name(&video.folder), |folder| folder.name.clone());
        let target = format!("{} to {folder}", video.options.format.name());
        match &video.status {
            Status::Ready if video.saved.is_empty() => {}
            Status::Ready => state_line(ui, paint_alert, c.warn, &video.saved, c.warn, &video.saved),
            Status::Queued => {
                ui.add(Label::new(RichText::new(format!("Waiting, {target}")).color(c.text_2)).truncate());
            }
            Status::Running(percent) => {
                ui.add_space(4.0);
                let smooth = glide(ui, Id::unique(("progress", video.id)), *percent, 0.3);
                ui.add(ProgressBar::new(smooth / 100.0).desired_height(8.0).fill(c.accent_bg))
                    .on_hover_text(format!("{percent:.0}%, {target}"));
            }
            Status::Done => {
                let text = format!("Saved as {target}");
                state_line(ui, paint_tick, c.ok, &text, c.text_2, &video.folder.display().to_string());
            }
            Status::Failed(error) => state_line(ui, paint_alert, c.danger, &plain_error(error), c.danger, error),
        }
    }

    // Digits in the mono font keep their width while they change.
    let (side, font) = match video.status {
        Status::Running(0.0) => ("Starting".to_owned(), normal(XS)),
        Status::Running(percent) if percent >= 100.0 => ("Finishing".to_owned(), normal(XS)),
        Status::Running(percent) => (format!("{percent:.0}%"), mono(XS)),
        _ => (video.duration.clone(), mono(XS)),
    };
    // The tempo and key go below the time.
    let lines: Vec<&String> = [&side, &video.tempo, &video.key].into_iter().filter(|line| !line.is_empty()).collect();
    for (index, line) in lines.iter().enumerate() {
        let y = rect.center().y + 16.0 * (index as f32 - (lines.len() - 1) as f32 / 2.0);
        let colour = if index == 0 { c.text_2 } else { c.text };
        ui.painter().text(pos2(rect.right() - 40.0, y), Align2::RIGHT_CENTER, line, font.clone(), colour);
    }

    let label = if matches!(video.status, Status::Running(_)) { "Cancel" } else { "Remove" };
    if remove_button(ui, rect, &format!("{label} {}", video.title)) {
        *action = Some(Action::Remove(video.id));
    }
}

/// Opens the player.
fn listen_button(ui: &Ui, centre: egui::Pos2, title: &str) -> bool {
    let button = ui.interact(Rect::from_center_size(centre, vec2(32.0, 32.0)), ui.scope_id().with("listen"), Sense::click());
    button.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Listen to {title}")));
    let size = glide(ui, button.id.with("size"), if button.hovered() { 16.0 } else { 13.0 }, 0.15);
    ui.painter().circle_filled(centre, size, Color32::from_black_alpha(170));
    paint_play(ui, centre, Color32::WHITE);
    focus_ring(ui, &button, 16);
    button.on_hover_text("Listen").clicked()
}

/// How far the two buttons beside Play skip, in seconds.
const SKIP: f32 = 10.0;

/// The picture, the title, the timeline, and the buttons below it.
fn player_content(ui: &mut Ui, queue: &Queue, player: &Player, video: &Video, scrub: &mut Option<f32>) {
    let c = colours(ui);
    let width = ui.available_width();
    let (picture, _) = ui.allocate_exact_size(vec2(width, width * 9.0 / 16.0), Sense::hover());
    ui.painter().rect_filled(picture, RADIUS, c.interactive);
    if !video.thumbnail.is_empty() {
        egui::Image::new(&video.thumbnail).corner_radius(RADIUS).show_loading_spinner(false).paint_at(ui, picture);
    }
    ui.add_space(8.0);
    ui.add(Label::new(RichText::new(&video.title).font(medium(LG))).truncate());
    if let Some(error) = &player.error {
        error_line(ui, &plain_error(error));
        let again = ui.add(Button::new("Try again").min_size(vec2(0.0, CONTROL)));
        focus_ring(ui, &again, RADIUS);
        if again.clicked() {
            queue.listen(video.id);
        }
        return;
    }

    // Whole seconds within the length, because the slider reports any value that it has to round as a change by the user.
    let mut at = scrub.unwrap_or(player.at).min(player.length).floor();
    let line = ui.add_enabled_ui(player.loaded && player.length > 0.0, |ui| {
        ui.spacing_mut().slider_width = width;
        ui.spacing_mut().interact_size.y = 24.0;
        ui.visuals_mut().selection.bg_fill = c.accent_bg;
        ui.visuals_mut().widgets.inactive.bg_fill = c.interactive;
        let slider = egui::Slider::new(&mut at, 0.0..=player.length.max(1.0)).show_value(false).trailing_fill(true).step_by(1.0);
        let slider = slider.handle_shape(egui::style::HandleShape::Circle);
        let widgets = &mut ui.visuals_mut().widgets;
        for widget in [&mut widgets.inactive, &mut widgets.hovered, &mut widgets.active] {
            widget.fg_stroke = Stroke::NONE;
            widget.expansion = 0.0;
        }
        ui.add(slider)
    });
    let line = line.inner;
    // The slider draws its handle in the colour of the line, so an accent dot goes on top.
    let track = line.rect.x_range().shrink(line.rect.height() / 2.5);
    if player.loaded {
        let x = egui::lerp(track.min..=track.max, (at / player.length.max(1.0)).clamp(0.0, 1.0));
        ui.painter().circle_filled(pos2(x, line.rect.center().y), 8.0, c.accent_bg);
    }
    line.widget_info(|| WidgetInfo::slider(true, at as f64, "Place in the song"));
    focus_ring(ui, &line, RADIUS_SMALL);
    if line.dragged() {
        *scrub = Some(at); // Goes there when it is let go.
    } else if line.drag_stopped() || line.changed() {
        *scrub = None;
        queue.seek(at);
    }
    let (times, _) = ui.allocate_exact_size(vec2(width, 16.0), Sense::hover());
    let now = if player.loaded { clock(at) } else { "Loading".to_owned() };
    let end = if !player.loaded && player.percent > 0.0 { format!("{:.0}%", player.percent) } else if player.loaded { clock(player.length) } else { video.duration.clone() };
    ui.painter().text(times.left_center(), Align2::LEFT_CENTER, now, mono(XS), c.text_2);
    ui.painter().text(times.right_center(), Align2::RIGHT_CENTER, end, mono(XS), c.text_2);

    let (row, _) = ui.allocate_exact_size(vec2(width, 48.0), Sense::hover());
    let side = |x: f32| Rect::from_center_size(row.center() + vec2(x, 0.0), vec2(CONTROL, CONTROL));
    let play = ui.interact(Rect::from_center_size(row.center(), vec2(48.0, 48.0)), ui.scope_id().with("play"), Sense::click());
    let label = if player.paused { "Play" } else { "Pause" };
    play.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    let fill = if play.hovered() { c.accent_bg.blend(c.hover) } else { c.accent_bg };
    ui.painter().circle_filled(row.center(), 24.0, fill);
    if !player.loaded && time(ui, 1.0) > 0.0 {
        ui.put(Rect::from_center_size(row.center(), vec2(20.0, 20.0)), egui::Spinner::new().size(20.0).color(c.on_accent));
    } else if player.paused {
        paint_play(ui, row.center(), c.on_accent);
    } else {
        paint_pause(ui, row.center(), c.on_accent);
    }
    focus_ring(ui, &play, 24);
    if play.on_hover_text(label).clicked() {
        queue.pause_or_play();
    }
    if icon_button(ui, side(-64.0), "Back 10 seconds", true, paint_back) {
        queue.seek(player.at - SKIP);
    }
    if icon_button(ui, side(64.0), "Forward 10 seconds", true, paint_forward) {
        queue.seek(player.at + SKIP);
    }
}

/// "3:07", or "1:02:07" from an hour.
fn clock(seconds: f32) -> String {
    let seconds = seconds as u32;
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes}:{seconds:02}") }
}

/// One finished download. Returns true when its folder has to be shown.
fn history_row(ui: &mut Ui, entry: &Entry) -> bool {
    let c = colours(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
    let top = centred_top(ui, ROW, &[medium(MD), normal(MD)]);
    let area = &mut text_area(ui, rect, rect.left(), 48.0, top);
    area.add(Label::new(RichText::new(&entry.title).font(medium(MD))).truncate());
    let facts = [entry.format.clone(), entry.day(), entry.tempo.clone(), entry.key.clone()];
    let facts: Vec<String> = facts.into_iter().filter(|fact| !fact.is_empty()).collect();
    area.add(Label::new(RichText::new(facts.join(", ")).color(c.text_2)).truncate());
    let button = Rect::from_center_size(pos2(rect.right() - 16.0, rect.center().y), vec2(CONTROL_SMALL, CONTROL_SMALL));
    icon_button(ui, button, "Open folder", true, paint_open_folder)
}

#[cfg(test)]
mod tests {
    use super::{Edit, Folder, Rect, ResizeDirection, check_folder, plain_error, pos2, resize_direction};

    #[test]
    fn edited_folders_are_checked() {
        let (temp, windows) = (std::env::temp_dir(), std::path::PathBuf::from(r"C:\Windows"));
        let folders = [Folder::new(temp.clone()), Folder::new(windows.clone())];
        let check = |name: &str, path: String| {
            check_folder(&folders, &Edit { index: 1, name: name.into(), path, error: None, started: true })
        };
        // The name can change alone, and quotes from "Copy as path" are fine.
        assert_eq!(check(" My\tsongs ", r#""C:\Windows""#.into()), Ok(Folder { path: windows.clone(), name: "My songs".into() }));
        assert_eq!(check("", r"C:\Windows".into()), Ok(Folder::new(windows)));
        assert!(check("A", temp.display().to_string()).is_err());
        assert!(check("A", r"C:\no such folder".into()).is_err());
        assert!(check("A", "Windows".into()).is_err());
    }

    #[test]
    fn a_clock_shows_hours_only_when_needed() {
        assert_eq!([0.0, 187.9, 3727.0].map(super::clock), ["0:00", "3:07", "1:02:07"]);
    }

    #[test]
    fn only_the_window_edges_resize() {
        let window = Rect::from_min_max(pos2(0.0, 0.0), pos2(700.0, 420.0));
        let at = |x, y| resize_direction(window, pos2(x, y));
        assert_eq!(at(350.0, 200.0), None);
        assert_eq!(at(1.0, 1.0), Some(ResizeDirection::NorthWest));
        assert_eq!(at(699.0, 419.0), Some(ResizeDirection::SouthEast));
        assert_eq!(at(350.0, 1.0), Some(ResizeDirection::North));
        assert_eq!(at(699.0, 200.0), Some(ResizeDirection::East));
    }

    #[test]
    fn errors_are_plain_but_never_lost() {
        assert!(plain_error("[youtube] x: Sign in to confirm your age. This").contains("age-restricted"));
        assert_eq!(plain_error("something new"), "something new");
    }
}
