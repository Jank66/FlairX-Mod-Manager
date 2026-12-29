//! StatusKeeper and backups.

use flairx_core::lang::Lang;
use flairx_core::queue::Summary;
use flairx_core::settings::Settings;
use flairx_core::{Engine, NoticeKind, status_keeper};
use rust_glass::prelude::*;

use crate::components::{self as c, block, setting, switch};
use crate::shell::Shell;

impl Shell {
    pub(super) fn status_tab(&mut self, ui: &mut Ui, s: &mut Settings, l: &Lang) {
        block(ui, "StatusKeeper", |ui| {
            let now = ui.ctx.time as u64 / 2;
            let ini = self.settings_page.ini.get(&self.engine, now, Engine::user_ini).cloned().flatten();
            ui.space(8.0);
            let state = ini.as_ref().map_or_else(|| l.get("status_keeper.d3dx_missing").to_owned(), |p| p.to_string_lossy().into_owned());
            c::status(ui, ini.is_some(), &state);
            let about = match (&ini, self.engine.last_sync()) {
                (None, _) => l.get("status_keeper.no_ini").to_owned(),
                (_, Some((time, what))) => format!("{time}  {what}"),
                _ => l.get("status_keeper.manual_sync_about").to_owned(),
            };
            setting(ui, l.get("status_keeper.manual_sync"), &about, |ui| {
                let Some(ini) = &ini else { return };
                if ui.add(Button::new(l.get("common.start")).icon(Icon::Refresh).prominent()).clicked() {
                    self.spawn(|e| e.sync_status(true));
                }
                if ui.icon_button(Icon::External).on_hover_text(ui, "d3dx_user.ini").clicked() {
                    self.open_path(ini);
                }
            });
            let on = &mut s.status_keeper_dynamic_sync_enabled;
            switch(ui, l.get("status_keeper.dynamic_sync"), l.get("status_keeper.sync_about"), on);
        });
        block(ui, l.get("status_keeper.backup"), |ui| {
            let Some(dir) = self.engine.mods_dir() else { return };
            let (stamp, d) = (self.settings_page.stamp(&self.engine), dir.clone());
            let have = self.settings_page.inis.get(&self.engine, stamp, move |_| status_keeper::count_backups(&d));
            let have = have.copied().unwrap_or_default();
            let about = l.format("status_keeper.ini_backups_have", &[&have.backups, &have.inis]);
            let done = |e: &Engine, s: Summary| {
                let text = e.lang().format("status_keeper.files_done", &[&s.ok]);
                match s.failed.first() {
                    Some(first) => e.notify(NoticeKind::Warning, format!("{text}\n{first} ({})", s.failed.len())),
                    None => e.notify(NoticeKind::Success, text),
                }
            };
            setting(ui, l.get("status_keeper.create_backup"), &about, |ui| {
                if ui.add(Button::new(l.get("common.create")).icon(Icon::Archive)).clicked() {
                    let d = dir.clone();
                    self.settings_page.work(&self.engine, move |e| done(e, status_keeper::create_backups(&d)));
                }
            });
            if have.backups == 0 {
                return;
            }
            let (title, about) =
                (l.get("status_keeper.restore_backup"), l.get("status_keeper.restore_backup_about"));
            setting(ui, title, about, |ui| {
                if ui.add(Button::new(l.get("common.restore")).icon(Icon::Backward)).clicked() {
                    let d = dir.clone();
                    self.confirm(title, about.into(), l.get("common.continue"), move |s| {
                        s.settings_page.work(&s.engine, move |e| done(e, status_keeper::restore_backups(&d)));
                    });
                }
                if ui.icon_button(Icon::Trash).clicked() {
                    let d = dir.clone();
                    let (title, text) =
                        (l.get("status_keeper.backup"), l.get("status_keeper.delete_backups_ask"));
                    self.confirm(title, text.into(), l.get("common.delete"), move |s| {
                        s.settings_page.work(&s.engine, move |e| done(e, Summary { ok: status_keeper::delete_backups(&d), ..Default::default() }));
                    });
                }
            });
        });
    }

    pub(super) fn backups_tab(&mut self, ui: &mut Ui, l: &Lang) {
        block(ui, l.get("backups.heading"), |ui| {
            setting(ui, l.get("backups.create"), l.get("backups.create_about"), |ui| {
                if ui.add(Button::new(l.get("common.create")).icon(Icon::Archive).prominent()).clicked() {
                    self.engine.backup_create();
                }
            });
        });
        let stamp = self.settings_page.stamp(&self.engine);
        let have = self.settings_page.backups.get(&self.engine, stamp, Engine::backup_info).cloned().unwrap_or_default();
        block(ui, l.get("backups.available"), |ui| {
            if have.iter().all(|b| b.count == 0) {
                setting(ui, l.get("backups.no_backups"), "", |_| {});
            }
            for (i, b) in have.iter().enumerate().filter(|(_, b)| b.count > 0) {
                let n = i + 1;
                let when = b.newest.map(|t| chrono::DateTime::<chrono::Local>::from(t).format("%Y-%m-%d %H:%M").to_string());
                let about = when.map_or("–".into(), |w| l.format("backups.info", &[&w, &b.count]));
                setting(ui, l.get(&format!("backups.place_{n}")), &about, |ui| {
                    if ui.add(Button::new(l.get("common.restore")).icon(Icon::Backward)).clicked() {
                        let text = l.format("backups.restore_ask", &[&n]);
                        self.confirm(l.get("backups.restore_title"), text, l.get("common.continue"), move |s| {
                            s.engine.backup_restore(n);
                        });
                    }
                    if ui.icon_button(Icon::Trash).clicked() {
                        let text = l.format("backups.delete_ask", &[&n]);
                        self.confirm(l.get("backups.delete_title"), text, l.get("common.delete"), move |s| {
                            s.settings_page.work(&s.engine, move |e| e.report(e.backup_delete(n)));
                        });
                    }
                });
            }
        });
    }
}
