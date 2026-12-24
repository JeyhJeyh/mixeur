use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;

use anyhow::Result;
use eframe::egui;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};
use windows::Win32::System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForSingleObject};
use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};
use windows::core::{HSTRING, PCWSTR, w};

const CLE: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const NOM: PCWSTR = w!("Mixeur");
const SIGNAL: PCWSTR = w!("Local\\Mixeur-ouvrir");
pub const REDUIT: &str = "--reduit";

#[derive(Clone, Copy)]
pub enum Action {
    Ouvrir,
    Muet,
    Quitter,
}

pub fn deja_ouvert() -> bool {
    unsafe {
        let Ok(signal) = CreateEventW(None, false, false, SIGNAL) else {
            return false;
        };
        if GetLastError() != ERROR_ALREADY_EXISTS {
            return false;
        }
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let _ = SetEvent(signal);
        true
    }
}

pub fn demarrage_actif() -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, CLE, NOM, RRF_RT_REG_SZ, None, None, None) }.is_ok()
}

pub fn regler_demarrage(actif: bool) -> Result<()> {
    if !actif {
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, CLE, NOM) }.ok()?;
        return Ok(());
    }
    let exe = std::env::current_exe()?;
    let commande = HSTRING::from(format!("\"{}\" {REDUIT}", exe.display()));
    let taille = (commande.len() as u32 + 1) * 2;
    let texte = Some(commande.as_ptr().cast());
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, CLE, NOM, REG_SZ.0, texte, taille) }.ok()?;
    Ok(())
}

pub struct Bureau {
    icone: TrayIcon,
    menu_muet: CheckMenuItem,
    muet: bool,
    actions: Receiver<Action>,
}

impl Bureau {
    pub fn new(ctx: &egui::Context) -> Result<Self> {
        let (envoyer, actions) = channel();
        let signaler = move |envoyer: &Sender<Action>, ctx: &egui::Context, action| {
            let _ = envoyer.send(action);
            ctx.request_repaint();
        };

        let ouvrir = MenuItem::new("Ouvrir Mixeur", true, None);
        let menu_muet = CheckMenuItem::new("Couper le micro", true, false, None);
        let quitter = MenuItem::new("Quitter", true, None);
        let menu = Menu::with_items(&[
            &ouvrir,
            &menu_muet,
            &PredefinedMenuItem::separator(),
            &quitter,
        ])?;

        let choix = [
            (ouvrir.id().clone(), Action::Ouvrir),
            (menu_muet.id().clone(), Action::Muet),
            (quitter.id().clone(), Action::Quitter),
        ];
        let (envoi, contexte) = (envoyer.clone(), ctx.clone());
        MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| {
            if let Some((_, action)) = choix.iter().find(|(id, _)| *id == e.id) {
                signaler(&envoi, &contexte, *action);
            }
        })));
        let (envoi, contexte) = (envoyer.clone(), ctx.clone());
        TrayIconEvent::set_event_handler(Some(move |e| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = e
            {
                signaler(&envoi, &contexte, Action::Ouvrir);
            }
        }));

        let contexte = ctx.clone();
        thread::spawn(move || {
            let Ok(signal) = (unsafe { CreateEventW(None, false, false, SIGNAL) }) else {
                return;
            };
            while attendre(signal) {
                signaler(&envoyer, &contexte, Action::Ouvrir);
            }
        });

        let image = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icone.png"))?;
        let icone = TrayIconBuilder::new()
            .with_icon(Icon::from_rgba(image.rgba, image.width, image.height)?)
            .with_tooltip("Mixeur")
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()?;
        Ok(Self {
            icone,
            menu_muet,
            muet: false,
            actions,
        })
    }

    pub fn actions(&mut self) -> Vec<Action> {
        self.actions.try_iter().collect()
    }

    pub fn afficher(&mut self, muet: bool) {
        self.menu_muet.set_checked(muet);
        if muet != self.muet {
            self.muet = muet;
            let texte = if muet {
                "Mixeur : micro coupé"
            } else {
                "Mixeur"
            };
            let _ = self.icone.set_tooltip(Some(texte));
        }
    }
}

fn attendre(signal: HANDLE) -> bool {
    unsafe { WaitForSingleObject(signal, INFINITE) == WAIT_OBJECT_0 }
}
