//! Menü Hilfe: nach einer neuen Version suchen, sofort oder bei jedem Start

use super::*;
use crate::update::{self, Check};

impl App {
    pub(super) fn update_start(&mut self, manual: bool) {
        match &mut self.update {
            Some(c) => c.manual |= manual,
            None => self.update = Some(Check::start(manual)),
        }
        if manual {
            self.message(t("Suche nach neuer Version …"), true);
        }
    }

    /// Aus dem Zeitgeber: Verlangtes als Fenster, beim Start nur eine Meldung
    pub(super) fn update_tick(&mut self) {
        let Some(c) = &mut self.update else { return };
        if !c.ready() {
            return;
        }
        if c.manual {
            // Nicht über einem anderen Dialog öffnen
            if self.w.frame.is_enabled() {
                self.w.frame.post_menu_command(ID_UPDATE_RESULT);
            }
        } else if let Some(Ok(Some(v))) = self.update.take().and_then(Check::into_answer) {
            self.message(&tf!("Neue Version {} verfügbar. Mehr dazu im Menü Hilfe.", v), true);
        }
    }

    pub(super) fn update_toggle(&mut self) {
        let on = !self.p.settings.update_check;
        self.p.settings.update_check = on;
        self.p.mark_dirty();
        self.m.update_check.check(on);
        self.message(if on { t("Suche nach neuer Version beim Start an") } else { t("Suche nach neuer Version beim Start aus") }, true);
    }
}

pub(super) fn show_result(rc: &AppRc, frame: Frame) {
    let Some(answer) = with(rc, |a| a.update.take()).flatten().and_then(Check::into_answer) else { return };
    match answer {
        Ok(Some(v)) => {
            let text = tf!("Version {} ist verfügbar, installiert ist Version {}.\n\nDie Download-Seite auf GitHub im Browser öffnen?", v, update::VERSION);
            if ask_yes_no(frame, &text, t("Neue Version")) && !launch_default_browser(&update::page(), BrowserLaunchFlags::Default) {
                message_box(frame, &tf!("Der Browser ließ sich nicht öffnen. Die Adresse:\n{}", update::page()), t("Neue Version"));
            }
        }
        Ok(None) => message_box(frame, &tf!("Version {} ist aktuell. Es gibt keine neuere.", update::VERSION), t("Neue Version")),
        Err(e) => message_box(frame, e, t("Neue Version")),
    }
}