use std::{cell::RefCell, collections::HashMap, path::PathBuf, rc::Rc};

use flume::{Receiver, Sender};
use model::{Mod, Version};

use crate::{
    config::{DownloadPath, InstallerConfig, Locale, PopupState},
    modentry::{ModEntry, ModEntryRef, ModEntryState},
    patch::{self, MessageType, StatusType},
};

#[derive(Default, Clone)]
pub struct DirectoryList {
    pub app_dir: Option<PathBuf>,
    pub game_dir: Option<PathBuf>,
    pub steam_dir: Option<PathBuf>,
    pub download_dir: Option<PathBuf>,
}

#[derive(Debug, Default)]
pub enum InstallerState {
    #[default]
    Init,
    Ready,
    Patching,
    Launching,
    Outdated,
    Error,
}

pub struct Installer {
    pub state: InstallerState,
    pub config: InstallerConfig,
    pub dirs: DirectoryList,
    pub mods: Vec<ModEntryRef>,
    pub log: Vec<MessageType>,

    pub force_ui_update: bool,
    pub pending_update_version: Option<String>,

    tx: Sender<StatusType>,
    rx: Receiver<StatusType>,
    id_map: HashMap<String, ModEntryRef>,
    digest_map: HashMap<String, (ModEntryRef, usize)>,
    id_path_map: HashMap<String, PathBuf>,
}

impl Default for Installer {
    fn default() -> Self {
        let (tx, rx) = flume::unbounded();

        Self {
            state: InstallerState::default(),
            config: InstallerConfig::default(),
            dirs: DirectoryList::default(),
            mods: Vec::default(),
            log: Vec::default(),

            force_ui_update: false,
            pending_update_version: None,

            tx,
            rx,
            id_map: HashMap::default(),
            digest_map: HashMap::default(),
            id_path_map: HashMap::default(),
        }
    }
}

impl Installer {
    pub fn init(&mut self) {
        self.state = InstallerState::Init;
        self.update_language();
        self.log.clear();
        self.log(MessageType::default(t!("status.starting")));
        self.get_directories();
    }

    pub fn update(&mut self) {
        while let Ok(status) = self.rx.try_recv() {
            match status {
                StatusType::Message(msg) => self.log(msg),

                StatusType::Success(ctx) => match ctx {
                    patch::TaskContext::GetDirectories(ctx) => {
                        self.dirs = ctx.clone();

                        self.dirs.download_dir = match self.config.download_path {
                            DownloadPath::Default => ctx.app_dir,
                            DownloadPath::Game => ctx.game_dir,
                            DownloadPath::Custom(ref dir) => dir.clone(),
                        };

                        if matches!(self.config.popup_folder_select, PopupState::Disabled) {
                            self.get_manifest();
                        } else {
                            self.config.popup_folder_select.enable();
                        }
                    }

                    patch::TaskContext::GetManifest(ctx) => {
                        self.config.manifest = ctx.out_manifest;
                        self.build_mod_list();
                        self.build_id_digest_maps();

                        self.log(MessageType::success(t!(
                            "status.mods_loaded",
                            count = self.mods.len()
                        )));

                        if ctx.out_outdated {
                            self.state = InstallerState::Outdated;
                        } else {
                            self.pending_update_version = ctx.out_update;
                            self.get_patcher();
                        }
                    }

                    patch::TaskContext::GetPatcher(_) => {
                        self.get_existing_config();
                        self.get_installed_mods();
                    }

                    patch::TaskContext::GetInstalledMods(ctx) => {
                        let mut installed_count = 0;

                        for (mod_id, mod_path) in ctx.out_id_list.iter().zip(&ctx.out_path_list) {
                            if let Some((entry_ref, installed_version)) =
                                self.digest_map.get(&mod_id.digest)
                            {
                                let mut entry = entry_ref.borrow_mut();

                                entry.state = ModEntryState::Installed;
                                entry.selected_version = *installed_version;
                                entry.set_version(0);
                                installed_count += 1;

                                self.id_path_map
                                    .insert(entry.entry.id.clone(), mod_path.clone());

                                for dependency in self.get_dependencies(&entry) {
                                    dependency.borrow_mut().active_dependents += 1;
                                }
                            } else {
                                let entry = ModEntry {
                                    recognized: false,
                                    entry: Mod {
                                        id: mod_id.id.clone(),
                                        name: mod_id.id.clone(),
                                        author: t!("modentry.unknown").into(),
                                        versions: vec![Version {
                                            digest: mod_id.digest.clone(),
                                            ..Default::default()
                                        }],
                                        ..Default::default()
                                    },
                                    state: ModEntryState::Installed,
                                    selected_version: 0,
                                    ..Default::default()
                                };

                                let entry_ref = Rc::new(RefCell::new(entry));

                                self.id_path_map.insert(mod_id.id.clone(), mod_path.clone());
                                self.digest_map
                                    .insert(mod_id.digest.clone(), (entry_ref.clone(), 0));
                                self.mods.push(entry_ref);
                            }
                        }

                        self.log(MessageType::success(t!(
                            "status.mods_count",
                            count = installed_count
                        )));

                        let unrecognized_count = ctx.out_id_list.len() - installed_count;

                        if unrecognized_count > 0 {
                            self.log(MessageType::warning(t!(
                                "warning.mod_unrecognized",
                                count = unrecognized_count
                            )));
                        }

                        self.state = InstallerState::Ready;
                        self.log(MessageType::success(t!("status.ready")));
                    }

                    patch::TaskContext::GetExistingConfig(ctx) => {
                        if ctx.out_has_configs {
                            self.log(MessageType::default(t!("status.config_found")));
                            self.config.popup_existing_config.enable();
                        }
                    }

                    patch::TaskContext::CopyExistingConfig(_) => {
                        self.log(MessageType::success(t!("status.config_copied")));
                    }

                    patch::TaskContext::InstallMod(ctx) => {
                        if let Some(entry_ref) = self.get_entry_ref(&ctx.entry) {
                            let mut entry = entry_ref.borrow_mut();
                            entry.state = ModEntryState::Installed;
                            self.id_path_map
                                .insert(entry.entry.id.clone(), ctx.out_path);

                            self.log(MessageType::success(t!(
                                "status.mod_install",
                                name = ctx.entry.entry.id
                            )));
                        }
                    }

                    patch::TaskContext::UninstallMod(ctx) => {
                        if let Some(entry) = self.get_entry_ref(&ctx.entry) {
                            entry.borrow_mut().state = ModEntryState::Uninstalled;

                            if !entry.borrow().recognized
                                && let Some(idx) =
                                    self.mods.iter().position(|e| Rc::ptr_eq(e, &entry))
                            {
                                self.mods.remove(idx);
                            }

                            self.id_path_map.remove(&entry.borrow().entry.id);

                            self.log(MessageType::success(t!(
                                "status.mod_uninstall",
                                name = ctx.entry.entry.id
                            )));
                        }
                    }

                    patch::TaskContext::PatchGameFiles(_)
                    | patch::TaskContext::UnpatchGameFiles(_) => {
                        self.launch_game();
                    }

                    patch::TaskContext::LaunchGame(_) => {
                        self.state = InstallerState::Ready;
                    }
                },

                StatusType::Error(ctx) => match ctx {
                    patch::TaskContext::GetManifest(ctx) => {
                        if ctx.out_outdated {
                            self.state = InstallerState::Outdated;
                        } else if !self.config.manifest.mods.is_empty() {
                            self.log(MessageType::success(t!(
                                "status.mods_loaded",
                                count = self.mods.len()
                            )));

                            self.get_patcher();
                        } else {
                            self.state = InstallerState::Error;
                        }
                    }

                    patch::TaskContext::GetExistingConfig(_)
                    | patch::TaskContext::CopyExistingConfig(_) => {}

                    patch::TaskContext::InstallMod(ctx) => {
                        if let Some(entry) = self.get_entry_ref(&ctx.entry) {
                            entry.borrow_mut().state = ModEntryState::Uninstalled;
                        }
                    }

                    patch::TaskContext::UninstallMod(ctx) => {
                        if let Some(entry) = self.get_entry_ref(&ctx.entry) {
                            entry.borrow_mut().state = ModEntryState::Installed;
                        }
                    }

                    patch::TaskContext::PatchGameFiles(_)
                    | patch::TaskContext::UnpatchGameFiles(_) => {
                        self.launch_game();
                    }

                    patch::TaskContext::LaunchGame(_) => {
                        self.state = InstallerState::Ready;
                    }

                    _ => self.state = InstallerState::Error,
                },
            }

            self.force_ui_update = true;
        }
    }

    pub fn update_language(&mut self) {
        use rust_i18n::set_locale;
        use sys_locale::get_locale;

        let locale = match &self.config.locale {
            Locale::Automatic => &get_locale().unwrap_or_else(|| String::from("en")),
            Locale::Custom(id) => id,
        };

        set_locale(locale);
    }

    pub fn get_entry_ref(&self, entry: &ModEntry) -> Option<ModEntryRef> {
        Some(
            self.digest_map
                .get(&entry.entry.versions[entry.selected_version].digest)?
                .0
                .clone(),
        )
    }

    pub fn get_entry_path(&self, entry: &ModEntry) -> Option<&PathBuf> {
        self.id_path_map.get(&entry.entry.id)
    }

    pub fn get_dependencies(&self, entry: &ModEntry) -> Vec<ModEntryRef> {
        entry
            .entry
            .dependencies
            .iter()
            .filter_map(|id| self.id_map.get(id))
            .cloned()
            .collect()
    }

    pub fn log(&mut self, msg: MessageType) {
        eprintln!("{}", msg.colored_text());
        self.log.push(msg);
        self.force_ui_update = true;
    }

    pub fn build_id_digest_maps(&mut self) {
        self.id_map.clear();
        self.digest_map.clear();

        for entry_ref in &self.mods {
            let entry = &entry_ref.borrow().entry;
            self.id_map.insert(entry.id.clone(), entry_ref.clone());
            for (i, version) in entry.versions.iter().enumerate() {
                self.digest_map
                    .insert(version.digest.clone(), (entry_ref.clone(), i));
            }
        }
    }

    pub fn build_mod_list(&mut self) {
        self.mods.clear();

        for entry in &self.config.manifest.mods {
            self.mods.push(Rc::new(RefCell::new(ModEntry {
                entry: entry.clone(),
                selected_version: 0,
                recognized: true,
                ..Default::default()
            })));
        }
    }

    pub fn get_directories(&self) {
        patch::get_directories(DirectoryList::default(), self.tx.clone());
    }

    pub fn get_patcher(&self) {
        patch::get_patcher(self.dirs.clone(), self.tx.clone());
    }

    pub fn get_manifest(&mut self) {
        if !self.config.manifest.mods.is_empty() {
            self.build_mod_list();
            self.build_id_digest_maps();
        }

        patch::get_manifest(patch::GetManifestContext::default(), self.tx.clone());
    }

    pub fn get_installed_mods(&self) {
        patch::get_installed_mods(
            patch::GetInstalledModsContext {
                directories: self.dirs.clone(),
                out_id_list: Vec::new(),
                out_path_list: Vec::new(),
            },
            self.tx.clone(),
        );
    }

    pub fn install_mod(&self, entry: &mut ModEntry) {
        if matches!(
            entry.state,
            ModEntryState::Installed | ModEntryState::PendingInstall
        ) {
            return;
        }

        entry.state = ModEntryState::PendingInstall; // moved from GUI

        patch::install_mod(
            patch::InstallModContext {
                directories: self.dirs.clone(),
                entry: entry.clone(),
                out_path: PathBuf::new(),
            },
            self.tx.clone(),
        );

        for dependency in self.get_dependencies(entry) {
            dependency.borrow_mut().active_dependents += 1;
            let mut dep = dependency.borrow_mut();
            self.install_mod(&mut dep);
        }
    }

    pub fn uninstall_mod(&mut self, entry: &mut ModEntry, force: bool) {
        if !force && entry.active_dependents > 0 {
            self.log(MessageType::warning(t!(
                "warning.mod_required",
                count = entry.active_dependents
            )));
            return;
        }
        if matches!(
            entry.state,
            ModEntryState::Uninstalled | ModEntryState::PendingUninstall
        ) {
            return;
        }

        let Some(path) = self.get_entry_path(entry) else {
            self.log(MessageType::warning(t!("error.path_locate")));
            return;
        };

        if !matches!(entry.state, ModEntryState::PendingVersionChangeFrom(_)) {
            entry.state = ModEntryState::PendingUninstall;
        }

        patch::uninstall_mod(
            patch::UninstallModContext {
                directories: self.dirs.clone(),
                entry: entry.clone(),
                path: path.clone(),
            },
            self.tx.clone(),
        );

        for dependency in self.get_dependencies(entry) {
            let _remaining = {
                let mut dep = dependency.borrow_mut();
                dep.active_dependents = dep.active_dependents.saturating_sub(1);
                dep.active_dependents
            };
            // if remaining == 0 {
            //     let mut dep = dependency.borrow_mut();
            //     self.uninstall_mod(&mut dep);
            // }
        }
    }

    pub fn uninstall_all_mods(&mut self) {
        for i in 0..self.mods.len() {
            self.uninstall_mod(&mut self.mods[i].clone().borrow_mut(), true);
        }
    }

    pub fn update_mod(&mut self, entry: &mut ModEntry) {
        // self.uninstall_mod(entry, true);
        self.install_mod(entry);
    }

    pub fn get_existing_config(&self) {
        if self.dirs.download_dir == self.dirs.game_dir {
            return;
        }

        patch::get_existing_config(
            patch::GetExistingConfigContext {
                directories: self.dirs.clone(),
                out_has_configs: false,
            },
            self.tx.clone(),
        );
    }

    pub fn copy_existing_config(&self) {
        patch::copy_existing_config(self.dirs.clone(), self.tx.clone());
    }

    pub fn patch_game_files(&mut self) {
        self.state = InstallerState::Patching;

        patch::patch_game_files(
            patch::PatchGameFilesContext {
                directories: self.dirs.clone(),
                show_console: self.config.show_game_console,
            },
            self.tx.clone(),
        );
    }

    pub fn unpatch_game_files(&mut self) {
        self.state = InstallerState::Patching;

        patch::unpatch_game_files(self.dirs.clone(), self.tx.clone());
    }

    pub fn launch_game(&mut self) {
        self.state = InstallerState::Launching;

        patch::launch_game(self.dirs.clone(), self.tx.clone());
    }
}
