use std::path::PathBuf;

use eframe::egui::{
    self, CentralPanel, Color32, ComboBox, Frame, Id, Modal, OpenUrl, Panel, RichText, ScrollArea,
    Stroke, TextEdit, Ui,
};

use crate::{
    app::{Installer, InstallerState},
    config::{DownloadPath, FilterBy, Locale, PopupState, SortBy},
    modentry::{ModEntry, ModEntryRef, ModEntryState},
};

const GUIDE_URL: &str = "https://useredge.github.io/spinshare-wiki/modding/installation-guide/";
const UPDATE_URL: &str = "https://github.com/TakingFire/SRXDModManager/releases/latest";
const ISSUES_URL: &str = "https://github.com/TakingFire/SRXDModManager/issues/new";

pub struct Theme;

impl Theme {
    pub const BLUE: Color32 = Color32::from_rgb(90, 170, 255);
    pub const ORANGE: Color32 = Color32::from_rgb(255, 160, 80);
    pub const RED: Color32 = Color32::from_rgb(255, 40, 60);

    const OVERLAY: Color32 = Color32::from_gray(6);
}

#[derive(Default)]
pub struct Gui {
    pub installer: Installer,

    filtered_mods: Vec<ModEntryRef>,
    updatable_mods: Vec<ModEntryRef>,
    unrecognized_mods: Vec<ModEntryRef>,

    disclaimer_checkbox: bool,
    linux_guide_checkbox: bool,
    existing_config_checkbox: bool,
    custom_path_text: String,
    show_settings: bool,

    initialized: bool,
    show_debug: bool,
}

impl eframe::App for Gui {
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, "config", &self.installer.config);
    }

    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        ctx.input(|input| {
            self.show_debug = input.key_down(egui::Key::AltLeft);
        });

        if !self.initialized {
            if let Some(storage) = frame.storage_mut() {
                self.load(storage);
            }

            if self.installer.config.show_app_console {
                crate::show_console(true);
            }

            ctx.set_fonts(load_font());
            self.build_list();

            self.installer.config.popup_linux_guide.enable();
            self.installer.config.popup_disclaimer.enable();
            self.installer.config.popup_existing_config.dismiss();

            self.custom_path_text = match &self.installer.config.download_path {
                DownloadPath::Custom(Some(path)) => path.to_string_lossy().into(),
                _ => String::default(),
            };

            self.initialized = true;
            self.installer.init();
        }

        self.installer.update();

        if self.installer.force_ui_update {
            self.build_list();
            ctx.request_repaint();
            self.installer.force_ui_update = false;
        }

        if ctx.input(|i| i.viewport().visible().unwrap_or(true)) {
            ctx.request_repaint_after(std::time::Duration::from_millis(33));
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let config = &mut self.installer.config;

        match () {
            () if matches!(self.installer.state, InstallerState::Launching) => {
                self.draw_launching_popup(ui);
            }

            () if matches!(self.installer.state, InstallerState::Outdated) => {
                self.draw_outdated_warning(ui);
            }

            () if cfg!(not(target_os = "windows"))
                && matches!(config.popup_linux_guide, PopupState::Active) =>
            {
                self.draw_linux_guide(ui);
            }

            () if matches!(config.popup_disclaimer, PopupState::Active) => {
                self.draw_disclaimer(ui);
            }

            () if matches!(config.popup_folder_select, PopupState::Active) => {
                self.draw_folder_select(ui);
            }

            () if matches!(config.popup_existing_config, PopupState::Active) => {
                self.draw_config_popup(ui);
            }

            () => {}
        }

        if self.show_settings {
            self.draw_settings_menu(ui);
        }

        if matches!(self.installer.state, InstallerState::Error) {
            self.draw_error_bar(ui);
        }

        if self.installer.config.show_outdated_app
            && self.installer.pending_update_version.is_some()
        {
            self.draw_app_update_bar(ui);
        }

        self.draw_sidebar(ui);

        if self.installer.config.show_outdated_mods && !self.updatable_mods.is_empty() {
            self.draw_mod_update_bar(ui);
        }

        if self.installer.config.show_unrecognized_mods && !self.unrecognized_mods.is_empty() {
            self.draw_unrecognized_bar(ui);
        }

        self.draw_mod_list(ui);
    }
}

impl Gui {
    fn load(&mut self, storage: &dyn eframe::Storage) {
        if let Some(config) = eframe::get_value(storage, "config") {
            self.installer.config = config;
        }
    }

    fn draw_outdated_warning(&mut self, ui: &Ui) {
        Modal::new(Id::new("ui_disclaimer")).show(ui, |ui| {
            ui.set_width(240.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(t!("popup.outdated.title")).size(18.0));
                ui.label(t!("popup.outdated.text"));
                ui.hyperlink_to(t!("popup.outdated.link"), UPDATE_URL)
                    .on_hover_text(UPDATE_URL);

                ui.add_space(8.0);
                ui.vertical_centered_justified(|ui| {
                    if ui.button(t!("popup.outdated.button")).clicked() {
                        self.installer.state = InstallerState::Init;
                        self.installer.get_patcher();
                    }
                });
            });
        });
    }

    fn draw_disclaimer(&mut self, ui: &Ui) {
        Modal::new(Id::new("ui_disclaimer")).show(ui, |ui| {
            ui.set_width(220.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(t!("popup.disclaimer.title")).size(18.0));
                ui.label(t!("popup.disclaimer.text"));

                ui.add_space(8.0);
                ui.checkbox(&mut self.disclaimer_checkbox, t!("button.disable_popup"));

                ui.vertical_centered_justified(|ui| {
                    if ui.button(t!("popup.disclaimer.button")).clicked() {
                        if self.disclaimer_checkbox {
                            self.installer.config.popup_disclaimer.disable();
                        } else {
                            self.installer.config.popup_disclaimer.dismiss();
                        }
                    }
                });
            });
        });
    }

    fn draw_linux_guide(&mut self, ui: &Ui) {
        Modal::new(Id::new("ui_linux_guide")).show(ui, |ui| {
            ui.set_width(240.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(t!("popup.linux.title")).size(18.0));
                ui.vertical_centered(|ui| {
                    ui.label(t!("popup.linux.text1"));
                    ui.hyperlink_to(t!("popup.linux.link"), GUIDE_URL)
                        .on_hover_text(GUIDE_URL);
                    ui.label(t!("popup.linux.text2"));
                });

                ui.add_space(8.0);
                ui.checkbox(&mut self.linux_guide_checkbox, t!("button.disable_popup"));

                ui.vertical_centered_justified(|ui| {
                    if ui.button(t!("popup.linux.button")).clicked() {
                        if self.linux_guide_checkbox {
                            self.installer.config.popup_linux_guide.disable();
                        } else {
                            self.installer.config.popup_linux_guide.dismiss();
                        }
                    }
                });
            });
        });
    }

    fn draw_folder_select(&mut self, ui: &Ui) {
        Modal::new(Id::new("ui_folder_select")).show(ui, |ui| {
            ui.set_width(260.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(t!("popup.folder_select.title")).size(18.0));
                ui.label(t!("popup.folder_select.text"));
                ui.add_space(8.0);

                let config = &mut self.installer.config;
                let dirs = &mut self.installer.dirs;
                let app_dir = dirs.app_dir.as_ref().unwrap();
                let game_dir = dirs.game_dir.as_ref().unwrap();

                let using_custom_path = matches!(config.download_path, DownloadPath::Custom(_));
                let path_is_valid = !matches!(config.download_path, DownloadPath::Custom(None));

                ui.horizontal(|ui| {
                    ui.add_space(20.0);
                    ui.vertical(|ui| {
                        ui.vertical(|ui| {
                            ui.radio_value(
                                &mut config.download_path,
                                DownloadPath::Default,
                                t!("popup.folder_select.btn_default"),
                            );
                            ui.label(RichText::new(app_dir.to_string_lossy()).size(12.0).weak());
                        });
                        ui.add_space(8.0);
                        ui.vertical(|ui| {
                            ui.radio_value(
                                &mut config.download_path,
                                DownloadPath::Game,
                                t!("popup.folder_select.btn_game"),
                            );
                            ui.label(RichText::new(game_dir.to_string_lossy()).size(12.0).weak());
                        });
                        ui.add_space(8.0);
                        ui.vertical(|ui| {
                            if ui
                                .radio(using_custom_path, t!("popup.folder_select.btn_custom"))
                                .clicked()
                            {
                                config.download_path = DownloadPath::Custom(
                                    PathBuf::from(self.custom_path_text.to_owned())
                                        .canonicalize()
                                        .ok(),
                                );
                            }

                            ui.add_enabled_ui(using_custom_path, |ui| {
                                ui.horizontal(|ui| {
                                    let response = ui.add(
                                        TextEdit::singleline(&mut self.custom_path_text)
                                            .cursor_at_end(true)
                                            .desired_width(160.0),
                                    );

                                    if response.lost_focus() {
                                        let path = PathBuf::from(self.custom_path_text.to_owned())
                                            .canonicalize()
                                            .ok();

                                        config.download_path = DownloadPath::Custom(path.clone());
                                    };

                                    if ui.button(t!("popup.folder_select.btn_browse")).clicked() {
                                        let path = rfd::FileDialog::new()
                                            .set_directory(dirs.download_dir.as_ref().unwrap())
                                            .pick_folder();
                                        config.download_path = DownloadPath::Custom(path.clone());
                                        if let Some(path) = path {
                                            self.custom_path_text = path.to_string_lossy().into();
                                        }
                                    }
                                });
                            });

                            if !path_is_valid {
                                ui.label(
                                    RichText::new(t!("popup.folder_select.invalid_path"))
                                        .color(Theme::ORANGE),
                                );
                            }
                        });
                    });
                });

                ui.add_space(8.0);
                ui.vertical_centered_justified(|ui| {
                    if !path_is_valid {
                        ui.disable();
                    }
                    if ui.button(t!("popup.folder_select.btn_done")).clicked() {
                        self.installer.config.popup_folder_select.disable();

                        if self.installer.dirs.download_dir == self.installer.dirs.game_dir {
                            self.installer.config.popup_existing_config.dismiss();
                        }

                        self.installer.init();
                    }
                });
            });
        });
    }

    fn draw_config_popup(&mut self, ui: &Ui) {
        Modal::new(Id::new("ui_config")).show(ui, |ui| {
            ui.set_width(230.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(t!("popup.existing_config.title")).size(18.0));
                ui.label(t!("popup.existing_config.text1"));
                ui.label(t!("popup.existing_config.text2"));

                ui.add_space(8.0);
                ui.checkbox(
                    &mut self.existing_config_checkbox,
                    t!("button.disable_popup"),
                );

                ui.columns(2, |cols| {
                    cols[0].vertical_centered_justified(|ui| {
                        if ui.button(t!("popup.existing_config.btn_cancel")).clicked() {
                            if self.existing_config_checkbox {
                                self.installer.config.popup_existing_config.disable();
                            } else {
                                self.installer.config.popup_existing_config.dismiss();
                            }
                        }
                    });

                    cols[1].vertical_centered_justified(|ui| {
                        if ui.button(t!("popup.existing_config.btn_copy")).clicked() {
                            self.installer.config.popup_existing_config.disable();
                            self.installer.copy_existing_config();
                        }
                    });
                });
            });
        });
    }

    fn draw_launching_popup(&mut self, ui: &Ui) {
        let modal = Modal::new(Id::new("ui_disclaimer")).show(ui, |ui| {
            ui.set_width(240.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(t!("popup.launching.title")).size(18.0));
                ui.add_space(8.0);
                ui.add(egui::Spinner::new().color(ui.visuals().text_color()));
                ui.add_space(8.0);
                ui.label(t!("popup.launching.text"));
            });
        });

        if modal.backdrop_response.clicked() {
            self.installer.state = InstallerState::Ready;
        }
    }

    fn get_popup_fill(ui: &Ui, color: Color32) -> egui::Frame {
        let style = egui::Frame::side_top_panel(ui.style());

        style.fill(style.fill.blend(color.gamma_multiply(0.0625)))
    }

    fn draw_error_bar(&mut self, ui: &mut Ui) {
        Panel::bottom("ui_error")
            .exact_size(28.0)
            .frame(Self::get_popup_fill(ui, Theme::RED))
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(RichText::new(t!("popup.error.text")).color(Theme::RED));
                    if ui.small_button(t!("popup.error.btn_retry")).clicked() {
                        self.installer.init();
                    }
                    if ui.small_button(t!("popup.error.btn_console")).clicked() {
                        self.installer.config.show_app_console = true;
                        crate::show_console(true);
                    }
                    if ui
                        .small_button(t!("popup.error.btn_report"))
                        .on_hover_text(ISSUES_URL)
                        .clicked()
                    {
                        ui.ctx().open_url(OpenUrl::new_tab(ISSUES_URL));
                    }
                });
            });
    }

    fn draw_mod_update_bar(&mut self, ui: &mut Ui) {
        Panel::top("ui_mod_update")
            .exact_size(28.0)
            .frame(Self::get_popup_fill(ui, Theme::BLUE))
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(
                        RichText::new(t!(
                            "popup.mod_update.text",
                            count = self.updatable_mods.len()
                        ))
                        .color(Theme::BLUE),
                    );
                    if ui.small_button(t!("popup.mod_update.btn_show")).clicked() {
                        self.installer.config.filter_by = FilterBy::Outdated;
                        self.installer.force_ui_update = true;
                    }
                    if ui.small_button(t!("popup.mod_update.btn_update")).clicked() {
                        for entry in &self.updatable_mods {
                            self.installer.update_mod(&mut entry.clone().borrow_mut());
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.take_available_width();
                        if ui.small_button("x").clicked() {
                            self.installer.config.show_outdated_mods = false;
                        }
                    });
                });
            });
    }

    fn draw_app_update_bar(&mut self, ui: &mut Ui) {
        Panel::bottom("ui_app_update")
            .exact_size(28.0)
            .frame(Self::get_popup_fill(ui, Theme::BLUE))
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(
                        RichText::new(t!(
                            "popup.app_update.text",
                            version = self
                                .installer
                                .pending_update_version
                                .clone()
                                .unwrap_or_default()
                        ))
                        .color(Theme::BLUE),
                    );
                    if ui
                        .small_button(t!("popup.app_update.btn_download"))
                        .on_hover_text(UPDATE_URL)
                        .clicked()
                    {
                        ui.open_url(OpenUrl::new_tab(UPDATE_URL));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.take_available_width();
                        if ui.small_button("x").clicked() {
                            self.installer.config.show_outdated_app = false;
                        }
                    });
                });
            });
    }

    fn draw_unrecognized_bar(&mut self, ui: &mut Ui) {
        Panel::top("ui_unrecognized")
            .exact_size(28.0)
            .frame(Self::get_popup_fill(ui, Theme::ORANGE))
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(
                        RichText::new(t!(
                            "popup.mod_unrecognized.text",
                            count = self.unrecognized_mods.len()
                        ))
                        .color(Theme::ORANGE),
                    );
                    if ui
                        .small_button(t!("popup.mod_unrecognized.btn_show"))
                        .clicked()
                    {
                        self.installer.config.filter_by = FilterBy::Unrecognized;
                        self.installer.force_ui_update = true;
                    }
                    if ui
                        .small_button(t!("popup.mod_unrecognized.btn_remove"))
                        .clicked()
                    {
                        for entry in &self.unrecognized_mods {
                            self.installer
                                .uninstall_mod(&mut entry.clone().borrow_mut(), true);
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.take_available_width();
                        if ui.small_button("x").clicked() {
                            self.installer.config.show_unrecognized_mods = false;
                        }
                    });
                });
            });
    }

    fn draw_sidebar(&mut self, ui: &mut Ui) {
        Panel::left("ui_sidebar")
            .exact_size(160.0)
            .resizable(false)
            .show(ui, |ui| {
                ui.style_mut().spacing.scroll = egui::style::ScrollStyle::thin();

                ui.add_space(6.0);
                ui.vertical_centered_justified(|ui| {
                    ScrollArea::vertical().show(ui, |ui| {
                        ui.add_enabled_ui(
                            matches!(self.installer.state, InstallerState::Ready),
                            |ui| {
                                if ui
                                    .button(RichText::new(t!("button.run_modded")).size(16.0))
                                    .clicked()
                                {
                                    self.installer.patch_game_files();
                                }
                                if ui
                                    .button(RichText::new(t!("button.run_vanilla")).size(16.0))
                                    .clicked()
                                {
                                    self.installer.unpatch_game_files();
                                }
                            },
                        );

                        ui.add_space(4.0);
                        ui.label(RichText::new(t!("label.categories")).size(16.0));
                        Frame::group(ui.style())
                            .fill(ui.visuals().window_fill + Theme::OVERLAY)
                            .show(ui, |ui| {
                                let config = &mut self.installer.config;

                                if ui
                                    .toggle_value(
                                        &mut config.categories.is_empty(),
                                        t!("label.category_all"),
                                    )
                                    .clicked()
                                {
                                    config.categories.clear();
                                    self.installer.force_ui_update = true;
                                }
                                for category in &config.manifest.categories {
                                    if ui
                                        .toggle_value(
                                            &mut config.categories.contains(category),
                                            category.clone(),
                                        )
                                        .clicked()
                                    {
                                        if config.categories.contains(category) {
                                            config.categories.remove(category);
                                        } else {
                                            config.categories.insert(category.to_owned());
                                        }
                                        self.installer.force_ui_update = true;
                                    }
                                }
                            });

                        ui.add_space(4.0);
                        ui.label(RichText::new(t!("label.output")).size(16.0));
                        Frame::group(ui.style())
                            .fill(ui.visuals().window_fill + Theme::OVERLAY)
                            .show(ui, |ui| {
                                ui.set_max_height(ui.available_height() - 26.0);
                                ui.take_available_space();
                                ui.vertical_centered(|ui| {
                                    // ui.set_height((ui.available_height() - 5.0).max(0.0));
                                    ScrollArea::vertical().stick_to_bottom(true).show(ui, |ui| {
                                        for msg in &self.installer.log {
                                            ui.label(msg.rich_text());
                                        }
                                    });
                                });
                            });

                        ui.add_space(2.0);
                        if ui.button(t!("button.open_settings")).clicked() {
                            self.show_settings = true;
                        }
                    });
                });
            });
    }

    fn draw_mod_list(&mut self, ui: &mut Ui) {
        let style = Frame::central_panel(ui.style());
        let padding = egui::Margin {
            bottom: 0,
            ..style.inner_margin
        };

        CentralPanel::default()
            .frame(style.inner_margin(padding))
            .show(ui, |ui| {
                ui.style_mut().spacing.scroll = egui::style::ScrollStyle::solid();

                ScrollArea::horizontal()
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        self.draw_filter_bar(ui);

                        ui.add_space(4.0);
                        ScrollArea::vertical()
                            .scroll_bar_visibility(
                                egui::scroll_area::ScrollBarVisibility::AlwaysVisible,
                            )
                            .show(ui, |ui| {
                                ui.take_available_space();
                                let column_width = 400.0;
                                let column_count =
                                    ((ui.available_width() / column_width) as usize).max(1);
                                let entries_per_column =
                                    self.filtered_mods.len().div_ceil(column_count);

                                ui.columns(column_count, |cols| {
                                    for (col, ui) in cols.iter_mut().enumerate() {
                                        for row in 0..entries_per_column {
                                            let entry = row + col * entries_per_column;
                                            if entry >= self.filtered_mods.len() {
                                                break;
                                            }

                                            self.draw_mod_entry(
                                                ui,
                                                &mut self.filtered_mods[entry].clone().borrow_mut(),
                                            );
                                        }
                                    }
                                });
                                ui.add_space(4.0);
                            });
                    });
            });
    }

    fn draw_filter_bar(&mut self, ui: &mut Ui) {
        let config = &mut self.installer.config;

        let filter_by_before = config.filter_by;
        let sort_by_before = config.sort_by;

        ui.take_available_space();
        ui.horizontal(|ui| {
            ui.selectable_value(
                &mut config.filter_by,
                FilterBy::All,
                t!("config.filter.all"),
            );
            ui.selectable_value(
                &mut config.filter_by,
                FilterBy::Installed,
                t!("config.filter.installed"),
            );
            ui.selectable_value(
                &mut config.filter_by,
                FilterBy::Uninstalled,
                t!("config.filter.uninstalled"),
            );
            if matches!(config.filter_by, FilterBy::Outdated) {
                ui.selectable_value(
                    &mut config.filter_by,
                    FilterBy::Outdated,
                    t!("config.filter.outdated"),
                );
            }
            if matches!(config.filter_by, FilterBy::Unrecognized) {
                ui.selectable_value(
                    &mut config.filter_by,
                    FilterBy::Unrecognized,
                    t!("config.filter.unrecognized"),
                );
            }

            ui.label(t!("label.sort"));
            let _ = ComboBox::from_id_salt("ui_sort")
                .width(80.0)
                .selected_text(match config.sort_by {
                    SortBy::Recent => t!("config.sort.recent"),
                    SortBy::Title => t!("config.sort.title"),
                    SortBy::Author => t!("config.sort.author"),
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut config.sort_by,
                        SortBy::Recent,
                        t!("config.sort.recent"),
                    );
                    ui.selectable_value(
                        &mut config.sort_by,
                        SortBy::Title,
                        t!("config.sort.title"),
                    );
                    ui.selectable_value(
                        &mut config.sort_by,
                        SortBy::Author,
                        t!("config.sort.author"),
                    );
                });
            if ui
                .add(TextEdit::singleline(&mut config.search).hint_text(t!("label.search")))
                .changed()
            {
                self.installer.force_ui_update = true;
            }
        });

        if config.filter_by != filter_by_before || config.sort_by != sort_by_before {
            self.installer.force_ui_update = true;
        }
    }

    fn draw_mod_entry(&mut self, ui: &mut Ui, entry: &mut ModEntry) {
        let accent_color = if !entry.recognized {
            Theme::ORANGE.gamma_multiply(0.25)
        } else if matches!(entry.state, ModEntryState::PendingVersionChangeFrom(_)) {
            let time = ui.input(|i| i.time) as f32;
            let pulse = (time * 1.5).sin().abs() * 0.25 + 0.25;
            Theme::BLUE.gamma_multiply(pulse)
        } else if matches!(entry.state, ModEntryState::Installed) {
            Theme::BLUE.gamma_multiply(0.25)
        } else {
            Color32::TRANSPARENT
        };

        let fill_color = ui.visuals().window_fill + Theme::OVERLAY;
        let border_color = ui.visuals().window_stroke.color;

        Frame::group(ui.style())
            .fill(fill_color.blend(accent_color.gamma_multiply(0.25)))
            .stroke(Stroke {
                color: border_color.blend(accent_color.gamma_multiply(0.75)),
                ..ui.visuals().window_stroke
            })
            .show(ui, |ui| {
                ui.take_available_width();
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            if entry.recognized {
                                ui.hyperlink_to(
                                    RichText::new(entry.entry.name.clone()).size(16.0),
                                    entry.entry.url.clone(),
                                )
                                .on_hover_text(entry.entry.url.clone());
                            } else {
                                if ui.link(entry.entry.name.clone()).clicked()
                                    && let Some(path) = self.installer.get_entry_path(entry)
                                {
                                    if path.is_file() {
                                        let _ = open::that(path.parent().unwrap_or(path));
                                    } else {
                                        let _ = open::that(path);
                                    }
                                }
                            }

                            ui.label(
                                RichText::new(t!(
                                    "modentry.author",
                                    name = entry.entry.author.clone()
                                ))
                                .weak(),
                            );
                        });

                        if entry.recognized {
                            ui.add_space(2.0);
                            ui.label(RichText::new(entry.entry.description.clone()));
                        }

                        if self.show_debug {
                            self.draw_mod_debug(ui, entry);
                        }
                    });

                    let button_width = 100.0;
                    ui.add_space(ui.available_width() - button_width);

                    ui.vertical_centered_justified(|ui| {
                        if matches!(entry.state, ModEntryState::PendingInstall)
                            || matches!(entry.state, ModEntryState::PendingUninstall)
                        {
                            ui.disable();
                        }
                        ui.set_width(button_width);
                        let button = ui.button(match entry.state {
                            ModEntryState::Uninstalled => t!("modentry.button.install"),
                            ModEntryState::PendingInstall => t!("modentry.button.downloading"),
                            ModEntryState::Installed => t!("modentry.button.uninstall"),
                            ModEntryState::PendingUninstall => t!("modentry.button.removing"),
                            ModEntryState::PendingVersionChangeFrom(_) => {
                                t!("modentry.button.update")
                            }
                        });

                        if button.clicked() {
                            match entry.state {
                                ModEntryState::Uninstalled => {
                                    self.installer.install_mod(entry);
                                    self.installer.force_ui_update = true;
                                }
                                ModEntryState::Installed => {
                                    self.installer.uninstall_mod(entry, false);
                                    self.installer.force_ui_update = true;
                                }
                                ModEntryState::PendingVersionChangeFrom(_) => {
                                    self.installer.update_mod(entry);
                                    self.installer.force_ui_update = true;
                                }
                                _ => {}
                            }
                        }

                        if !entry.recognized {
                            return;
                        }

                        ComboBox::from_id_salt(entry.entry.name.clone())
                                .selected_text(match entry.state {
                                    ModEntryState::PendingVersionChangeFrom(current_version) => {
                                        format!(
                                            "{} ({})",
                                            format_version(
                                                &entry.entry.versions[current_version].name,
                                            ),
                                            format_version(
                                                &entry.entry.versions[entry.selected_version].name,
                                            )
                                        )
                                    }
                                    _ => format_version(
                                        &entry.entry.versions[entry.selected_version].name,
                                    ),
                                })
                                .show_ui(ui, |ui| {
                                    for i in 0..entry.entry.versions.len() {
                                        let option = ui.selectable_label(
                                            i == entry.selected_version,
                                            entry.entry.versions[i].name.clone(),
                                        );

                                        if option.clicked() {
                                            entry.set_version(i);
                                        }
                                    }
                                });

                        if self.show_debug
                            && matches!(
                                entry.state,
                                ModEntryState::Installed
                                    | ModEntryState::PendingVersionChangeFrom(_)
                            )
                            && ui.button(t!("modentry.button.open_folder")).clicked()
                            && let Some(path) = self.installer.get_entry_path(entry)
                        {
                            let _ = open::that(path);
                        }
                    });
                });
            });
    }

    fn draw_mod_debug(&self, ui: &mut Ui, entry: &ModEntry) {
        ui.label(
            RichText::new(format!("Categories: {}", entry.entry.categories.join(", "))).weak(),
        );
        ui.label(
            RichText::new(format!(
                "Dependencies: {}",
                entry.entry.dependencies.join(", ")
            ))
            .weak(),
        );
        ui.label(RichText::new(format!("Dependent Count: {}", entry.active_dependents)).weak());
        ui.label(RichText::new(entry.entry.versions[entry.selected_version].digest.clone()).weak());
    }

    fn draw_settings_menu(&mut self, ui: &Ui) {
        Modal::new(Id::new("ui_disclaimer")).show(ui, |ui| {
            ui.set_max_width(300.0);
            // ui.set_width(300.0_f32.min(ui.content_rect().width() - 32.0));

            ui.vertical_centered_justified(|ui| {
                ui.label(RichText::new(t!("settings.title")).size(18.0));
                ui.add_space(8.0);

                self.draw_language_select(ui);

                if ui.button(t!("settings.btn_set_mods_folder")).clicked() {
                    self.installer.config.popup_folder_select.force_enable();
                }

                ui.add_space(8.0);

                ui.columns(2, |cols| {
                    cols[0].vertical_centered_justified(|ui| {
                        let dirs = &self.installer.dirs;

                        ui.add_enabled_ui(
                            matches!(self.installer.state, InstallerState::Ready),
                            |ui| {
                                if ui.button(t!("settings.btn_plugins_folder")).clicked() {
                                    let _ = open::that(
                                        dirs.download_dir.as_ref().unwrap().join("BepInEx/plugins"),
                                    );
                                }
                                if ui.button(t!("settings.btn_game_folder")).clicked() {
                                    let _ = open::that(dirs.game_dir.as_ref().unwrap());
                                }
                                if ui.button(t!("settings.btn_steam_folder")).clicked() {
                                    let _ = open::that(dirs.steam_dir.as_ref().unwrap());
                                }
                            },
                        );

                        ui.add_space(8.0);

                        ui.style_mut().visuals.widgets.inactive.weak_bg_fill =
                            Color32::TRANSPARENT.blend(Theme::RED.gamma_multiply(0.125));
                        ui.style_mut().visuals.widgets.hovered.weak_bg_fill =
                            Color32::TRANSPARENT.blend(Theme::RED.gamma_multiply(0.25));

                        if ui.button(t!("settings.btn_remove_mods")).clicked() {
                            self.installer.uninstall_all_mods();
                        }
                        if ui.button(t!("settings.btn_reset_app")).clicked() {
                            self.reset_app(ui);
                        }
                    });

                    cols[1].vertical(|ui| {
                        let config = &mut self.installer.config;

                        ui.checkbox(
                            &mut config.show_game_console,
                            t!("settings.show_game_console"),
                        );
                        ui.add_enabled_ui(cfg!(target_os = "windows"), |ui| {
                            if ui
                                .checkbox(
                                    &mut config.show_app_console,
                                    t!("settings.show_app_console"),
                                )
                                .changed()
                            {
                                crate::show_console(config.show_app_console);
                            }
                        });

                        ui.add_space(8.0);

                        ui.checkbox(
                            &mut config.show_unrecognized_mods,
                            t!("settings.show_unrecognized_mods"),
                        );
                        ui.checkbox(
                            &mut config.show_outdated_mods,
                            t!("settings.show_outdated_mods"),
                        );
                        ui.checkbox(
                            &mut config.show_outdated_app,
                            t!("settings.show_outdated_app"),
                        );
                    });
                });

                ui.add_space(8.0);
                if ui.button(t!("settings.btn_close")).clicked() {
                    self.show_settings = false;
                }
            });
        });
    }

    fn draw_language_select(&mut self, ui: &mut Ui) {
        let locales = phf::phf_ordered_map!(
            "en" => ("en", "English", "TakingFire"),
            "de" => ("de", "Deutsch", "Danicchi"),
            // "es" => ("es", "Español", ""),
            "fr" => ("fr", "Français", "blyenn, Raoul1808"),
            "it" => ("it", "Italiano", "mrCabez"),
            // "pt" => ("pt", "Português", ""),
            // "ru" => ("ru", "русский", ""),
            "fi" => ("fi", "Suomi", "quuqirjain"),
            // "ja" => ("ja", "日本語", ""),
            // "ko" => ("ko", "한국어", ""),
            // "zh" => ("zh", "中文 (简体)", ""),
        );

        ui.horizontal(|ui| {
            ui.label(t!("settings.language"));

            let mut changed = false;
            let _ = ComboBox::from_id_salt("ui_language")
                .width(ui.available_width())
                .selected_text(match &self.installer.config.locale {
                    Locale::Automatic => t!("settings.lang_automatic"),
                    Locale::Custom(id) => locales[id].1.into(),
                })
                .show_ui(ui, |ui| {
                    changed |= ui
                        .selectable_value(
                            &mut self.installer.config.locale,
                            Locale::Automatic,
                            t!("settings.lang_automatic"),
                        )
                        .clicked();
                    for locale in locales.values() {
                        changed |= ui
                            .selectable_value(
                                &mut self.installer.config.locale,
                                Locale::Custom(locale.0.into()),
                                (locale.1, egui::Atom::grow(), RichText::new(locale.2).weak()),
                            )
                            .clicked();
                    }
                });

            if changed {
                self.installer.update_language();
            }
        });
    }

    fn build_list(&mut self) {
        let config = &mut self.installer.config;

        self.updatable_mods = self
            .installer
            .mods
            .iter()
            .filter(|entry| {
                matches!(
                    entry.borrow().state,
                    ModEntryState::PendingVersionChangeFrom(_)
                )
            })
            .cloned()
            .collect();

        self.unrecognized_mods = self
            .installer
            .mods
            .iter()
            .filter(|entry| !entry.borrow().recognized)
            .cloned()
            .collect();

        self.filtered_mods = self
            .installer
            .mods
            .iter()
            .filter(|entry| {
                entry
                    .borrow()
                    .entry
                    .name
                    .to_ascii_lowercase()
                    .contains(config.search.to_ascii_lowercase().trim())
            })
            .filter(|entry| match config.filter_by {
                FilterBy::All => true,
                FilterBy::Installed => matches!(
                    entry.borrow().state,
                    ModEntryState::Installed
                        | ModEntryState::PendingUninstall
                        | ModEntryState::PendingVersionChangeFrom(_)
                ),
                FilterBy::Uninstalled => matches!(
                    entry.borrow().state,
                    ModEntryState::Uninstalled | ModEntryState::PendingInstall
                ),
                FilterBy::Outdated => matches!(
                    entry.borrow().state,
                    ModEntryState::PendingVersionChangeFrom(_)
                ),
                FilterBy::Unrecognized => !entry.borrow().recognized,
            })
            .filter(|entry| {
                config
                    .categories
                    .iter()
                    .all(|category| entry.borrow().entry.categories.contains(category))
            })
            .filter(|entry| !entry.borrow().entry.versions.is_empty())
            .cloned()
            .collect();

        self.filtered_mods.sort_by(|a, b| {
            let a = a.borrow();
            let b = b.borrow();
            match config.sort_by {
                SortBy::Recent => b.entry.versions[0]
                    .created_at
                    .cmp(&a.entry.versions[0].created_at),
                SortBy::Title => a.entry.name.cmp(&b.entry.name),
                SortBy::Author => a.entry.author.cmp(&b.entry.author),
            }
        });
    }

    fn reset_app(&mut self, ui: &Ui) {
        ui.memory_mut(|memory| {
            *memory = egui::Memory::default();
        });

        let mut installer = Installer::default();
        installer.init();

        *self = Self::default();
        self.installer = installer;
        self.initialized = true;
    }
}

fn format_version(version: &str) -> String {
    format!(
        "v{}",
        version
            .chars()
            .filter(|c| c.is_numeric() || matches!(c, '.' | ','))
            .collect::<String>()
    )
}

fn load_font() -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();

    fonts.font_data.insert(
        "ShareTech".to_owned(),
        std::sync::Arc::new(egui::FontData::from_static(include_bytes!(
            "./assets/ShareTech-Regular.ttf"
        ))),
    );

    fonts
        .families
        .get_mut(&egui::epaint::FontFamily::Proportional)
        .expect("Failed to access Fonts")
        .insert(0, "ShareTech".to_owned());

    fonts
}
