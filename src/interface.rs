use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::Result;
use eframe::egui::{
    self, Align, Align2, Button, Color32, ComboBox, CornerRadius, FontId, Frame, Layout, Margin,
    ProgressBar, RichText, ScrollArea, Sense, Slider, Stroke, Ui, ViewportCommand, vec2,
};

use crate::bruit::{self, Analyse, Empreinte};
use crate::bureau::{self, Action, Bureau};
use crate::calibration::{Calibration, ETAPES, Resultat};
use crate::config::Config;
use crate::courbe::{self, Editeur};
use crate::driver;
use crate::dsp::{Reglages, db};
use crate::moteur::{self, Moteur, Niveaux, Peripherique};
use crate::son::{Canal, Son};

pub const FOND: Color32 = Color32::from_rgb(20, 22, 26);
pub const CARTE: Color32 = Color32::from_rgb(30, 33, 39);
pub const CREUX: Color32 = Color32::from_rgb(56, 61, 71);
pub const TEXTE: Color32 = Color32::from_rgb(232, 234, 237);
pub const DISCRET: Color32 = Color32::from_rgb(154, 160, 170);
pub const ACCENT: Color32 = Color32::from_rgb(240, 164, 58);
const VERT: Color32 = Color32::from_rgb(88, 192, 120);
const ROUGE: Color32 = Color32::from_rgb(232, 88, 80);
const PLANCHER: f32 = -60.0;
const PREPARATION: f32 = 0.7;
const ECOUTE_BRUIT: f32 = 5.0;

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Entree,
    Egaliseur,
    Sortie,
}

struct Apprentissage {
    debut: Instant,
    son: Vec<f32>,
}

pub struct Interface {
    config: Config,
    enregistree: Config,
    modifiee: Instant,
    cable: bool,
    installation: Option<JoinHandle<Result<()>>>,
    message_installation: Option<String>,
    micros: Vec<Peripherique>,
    moteur: Option<Moteur>,
    ecoute: bool,
    prochain_essai: Instant,
    erreur_micro: Option<String>,
    niveaux: Niveaux,
    page: Page,
    bureau: Option<Bureau>,
    demarrage: bool,
    cacher: bool,
    affichee: bool,
    quitter: bool,
    avis: bool,
    editeur: Editeur,
    calibration: Option<Calibration>,
    bilan: Option<Result<(Resultat, Reglages)>>,
    apprentissage: Option<Apprentissage>,
    analyse: Option<Result<Analyse>>,
    echantillon: Vec<f32>,
    message_wav: Option<String>,
    son: Option<Son>,
}

impl Interface {
    pub fn new(ctx: &egui::Context, reduit: bool) -> Self {
        style(ctx);
        let son = Son::new().ok();
        let config = Config::charger();
        let mut app = Self {
            enregistree: config.clone(),
            config,
            modifiee: Instant::now(),
            cable: moteur::cable_present(),
            installation: None,
            message_installation: None,
            micros: Vec::new(),
            moteur: None,
            ecoute: false,
            prochain_essai: Instant::now(),
            erreur_micro: None,
            niveaux: Niveaux {
                entree: PLANCHER,
                sortie: PLANCHER,
                reduction: 0.0,
                gate_ouvert: false,
                coupures: 0,
            },
            page: Page::Entree,
            bureau: Bureau::new(ctx)
                .inspect_err(|e| eprintln!("Icône : {e}"))
                .ok(),
            demarrage: bureau::demarrage_actif(),
            cacher: reduit,
            affichee: false,
            quitter: false,
            avis: false,
            editeur: Editeur::default(),
            calibration: None,
            bilan: None,
            apprentissage: None,
            analyse: None,
            echantillon: Vec::new(),
            message_wav: None,
            son,
        };
        if app.cable {
            app.relancer();
        }
        app
    }

    fn relancer(&mut self) {
        self.moteur = None;
        self.calibration = None;
        self.apprentissage = None;
        self.prochain_essai = Instant::now() + Duration::from_secs(2);
        match self.ouvrir() {
            Ok(moteur) => {
                self.moteur = Some(moteur);
                self.erreur_micro = None;
            }
            Err(e) => self.erreur_micro = Some(e.to_string()),
        }
    }

    fn calibrer(&mut self) {
        let Some(moteur) = &mut self.moteur else {
            return;
        };
        self.apprentissage = None;
        moteur.historique();
        moteur.regler(Reglages {
            muet: true,
            passe_haut: true,
            ..self.config.reglages
        });
        self.bilan = None;
        self.calibration = Some(Calibration::new());
    }

    fn appliquer(&mut self) {
        if let Some(moteur) = &mut self.moteur {
            moteur.regler(self.config.reglages);
        }
    }

    fn avancer_calibration(&mut self) {
        let (Some(calibration), Some(moteur)) = (&mut self.calibration, &mut self.moteur) else {
            return;
        };
        if !calibration.ajouter(&moteur.historique()) {
            return;
        }
        let avant = self.config.reglages;
        let resultat = self.calibration.take().map(|c| c.terminer(avant));
        if let Some(Ok(r)) = &resultat {
            self.config.reglages = r.reglages;
        }
        self.bilan = resultat.map(|r| r.map(|r| (r, avant)));
        self.appliquer();
    }

    fn ecouter_bruit(&mut self) {
        if let Some(moteur) = &mut self.moteur {
            moteur.brut();
            self.analyse = None;
            self.message_wav = None;
            self.apprentissage = Some(Apprentissage {
                debut: Instant::now(),
                son: Vec::new(),
            });
        }
    }

    fn avancer_apprentissage(&mut self) {
        let (Some(a), Some(moteur)) = (&mut self.apprentissage, &mut self.moteur) else {
            return;
        };
        let son = moteur.brut();
        let duree = a.debut.elapsed().as_secs_f32();
        if duree > PREPARATION {
            a.son.extend(son);
        }
        if duree < PREPARATION + ECOUTE_BRUIT {
            return;
        }
        let fs = moteur.frequence();
        self.echantillon = self.apprentissage.take().map_or(Vec::new(), |a| a.son);
        let analyse = bruit::analyser(&self.echantillon, fs, self.config.reglages);
        if let (Ok(a), Some(micro)) = (&analyse, &self.config.micro) {
            self.config.empreinte = Some(Empreinte {
                micro: micro.clone(),
                fs: fs as u32,
                puissances: a.spectre.to_vec(),
            });
            let r = &mut self.config.reglages;
            r.bruit = true;
            r.gate = true;
            r.gate_seuil = r.gate_seuil.max((a.reste + 6.0).ceil()).min(-10.0);
            moteur.apprendre(a.spectre);
            moteur.regler(self.config.reglages);
        }
        self.analyse = Some(analyse);
    }

    fn carte_bruit(&mut self, ui: &mut Ui) {
        let mut lancer = false;
        let mut enregistrer = false;
        let pret = self.moteur.is_some();
        let fs = self.moteur.as_ref().map_or(0, |m| m.frequence() as u32);
        let connue = self
            .config
            .empreinte
            .as_ref()
            .is_some_and(|e| Some(&e.micro) == self.config.micro.as_ref() && e.fs == fs);
        ui.add_enabled_ui(connue, |ui| {
            ui.checkbox(
                &mut self.config.reglages.bruit,
                RichText::new("Bruit de fond appris").size(15.0).strong(),
            );
        });
        if let Some(a) = &self.apprentissage {
            let avancee = a.debut.elapsed().as_secs_f32() / (PREPARATION + ECOUTE_BRUIT);
            ui.label(
                RichText::new("Ne parle pas, ne touche à rien")
                    .strong()
                    .color(ACCENT),
            );
            ui.add(
                ProgressBar::new(avancee.min(1.0))
                    .fill(ACCENT)
                    .desired_height(8.0),
            );
            return;
        }
        match &self.analyse {
            Some(Ok(a)) => {
                ui.label(RichText::new(format!("Bruit appris : {}", a.genre)).color(VERT));
                ui.label(format!(
                    "{:.0} dB avant, {:.0} dB au maximum après",
                    a.niveau, a.reste
                ));
                ui.label(RichText::new(a.conseil).color(DISCRET));
            }
            Some(Err(e)) => {
                ui.colored_label(ROUGE, e.to_string());
            }
            None if !connue => {
                ui.label(
                    RichText::new("L'app écoute ta pièce 5 secondes, puis retire ce bruit.")
                        .color(DISCRET),
                );
            }
            None => {}
        }
        ui.horizontal(|ui| {
            let texte = if connue {
                "Réapprendre"
            } else {
                "Apprendre le bruit"
            };
            lancer = ui.add_enabled(pret, Button::new(texte)).clicked();
            if !self.echantillon.is_empty() {
                enregistrer = ui
                    .button("Enregistrer l'échantillon")
                    .on_hover_text("Crée bruit.wav dans le dossier du projet")
                    .clicked();
            }
        });
        if let Some(message) = &self.message_wav {
            ui.label(RichText::new(message).color(DISCRET));
        }
        if lancer {
            self.ecouter_bruit();
        }
        if enregistrer {
            let resultat = std::env::current_dir()
                .map_err(Into::into)
                .and_then(|d| bruit::enregistrer_wav(&self.echantillon, fs, &d));
            self.message_wav = Some(match resultat {
                Ok(chemin) => format!("Créé : {}", chemin.display()),
                Err(e) => format!("Échec : {e}"),
            });
        }
    }

    fn carte_calibration(&mut self, ui: &mut Ui) {
        let mut annuler = false;
        if let Some(c) = &self.calibration {
            let (numero, etape) = c.etape();
            ui.label(
                RichText::new(format!("Étape {} sur {}", numero + 1, ETAPES.len())).color(DISCRET),
            );
            ui.label(RichText::new(etape.titre).size(22.0).strong().color(ACCENT));
            ui.label(etape.consigne);
            ui.add(
                ProgressBar::new(c.progression())
                    .fill(ACCENT)
                    .desired_height(8.0),
            );
            vumetre(ui, "Entrée", self.niveaux.entree, None);
            ui.label(
                RichText::new("Ton micro est coupé dans Discord pendant la mesure.").color(DISCRET),
            );
            annuler = ui.button("Annuler").clicked();
        }
        if annuler {
            self.calibration = None;
            self.appliquer();
        }
    }

    fn carte_bilan(&mut self, ui: &mut Ui) {
        let mut fermer = false;
        let mut retablir = None;
        match &self.bilan {
            Some(Ok((r, avant))) => {
                ui.label(
                    RichText::new("Calibration terminée")
                        .size(15.0)
                        .strong()
                        .color(VERT),
                );
                ui.label(format!(
                    "Bruit de fond : {:.0} dB, ta voix : {:.0} dB",
                    r.bruit, r.voix
                ));
                if let Some(conseil) = r.conseil {
                    ui.label(RichText::new(conseil).color(ACCENT));
                }
                ui.horizontal(|ui| {
                    fermer = ui.button("Garder").clicked();
                    if ui.button("Revenir aux anciens réglages").clicked() {
                        retablir = Some(*avant);
                    }
                });
            }
            Some(Err(e)) => {
                ui.colored_label(ROUGE, e.to_string());
                fermer = ui.button("Fermer").clicked();
            }
            None => {}
        }
        if let Some(avant) = retablir {
            self.config.reglages = avant;
            fermer = true;
        }
        if fermer {
            self.bilan = None;
        }
    }

    fn changer_ecoute(&mut self, ecoute: bool) {
        self.ecoute = ecoute;
        self.relancer();
        if self.moteur.is_none() && ecoute {
            let erreur = self.erreur_micro.take();
            self.ecoute = false;
            self.relancer();
            self.erreur_micro = self.erreur_micro.take().or(erreur);
        }
    }

    fn ouvrir(&mut self) -> Result<Moteur> {
        self.micros = moteur::micros()?;
        if self.config.micro.is_none() {
            self.config.micro = self.micros.first().map(|m| m.id.clone());
        }
        let micro = self
            .micros
            .iter()
            .find(|m| Some(&m.id) == self.config.micro.as_ref())
            .ok_or_else(|| {
                anyhow::anyhow!("Micro introuvable : rebranche-le ou choisis-en un autre")
            })?;
        Moteur::demarrer(
            micro,
            self.ecoute,
            self.config.reglages,
            self.config.empreinte.as_ref(),
        )
    }

    fn enregistrer(&mut self) {
        if self.config != self.enregistree && self.config.enregistrer().is_ok() {
            self.enregistree = self.config.clone();
        }
    }

    fn ecran_installation(&mut self, ui: &mut Ui) {
        if self.installation.as_ref().is_some_and(|t| t.is_finished()) {
            let resultat = self.installation.take().map(|t| t.join());
            self.message_installation = Some(match resultat {
                Some(Ok(Ok(()))) => {
                    "Si VB-CABLE a confirmé l'installation, redémarre le PC puis relance Mixeur."
                        .into()
                }
                Some(Ok(Err(e))) => e.to_string(),
                _ => "L'installation a échoué.".into(),
            });
        }

        ui.add_space(ui.available_height() * 0.25);
        ui.vertical_centered(|ui| {
            ui.set_max_width(520.0);
            ui.label(RichText::new("Il manque le micro virtuel").size(24.0).strong());
            ui.add_space(8.0);
            ui.label(
                "Mixeur envoie ta voix traitée à Discord et à tes jeux par VB-CABLE, un driver de VB-Audio.",
            );
            ui.add_space(16.0);
            if !driver::inclus() {
                ui.colored_label(
                    ROUGE,
                    "VB-CABLE n'est pas inclus : mets son zip dans le dossier assets et recompile.",
                );
            } else if self.installation.is_some() {
                ui.spinner();
                ui.label("Accepte la demande de Windows, puis clique sur Install Driver.");
            } else if bouton_principal(ui, "Installer VB-CABLE").clicked() {
                self.message_installation = None;
                self.installation = Some(thread::spawn(driver::installer));
            }
            if let Some(message) = &self.message_installation {
                ui.add_space(12.0);
                ui.label(RichText::new(message).color(ACCENT));
            }
            ui.add_space(24.0);
            ui.label(
                RichText::new("VB-CABLE est un donationware, toute participation est la bienvenue.")
                    .color(DISCRET),
            );
            ui.hyperlink_to("www.vb-cable.com", "https://www.vb-cable.com");
        });
    }

    fn colonne_micro(&mut self, ui: &mut Ui) {
        carte(ui, |ui| {
            let mut choisi = self.config.micro.clone();
            let actuel = self
                .micros
                .iter()
                .find(|m| Some(&m.id) == choisi.as_ref())
                .map_or("Choisir un micro", |m| m.nom.as_str());
            let mut actualiser = false;
            ligne_droite(ui, |ui| {
                actualiser = ui.button("Actualiser").clicked();
                let largeur = ui.available_width();
                ComboBox::from_id_salt("micro")
                    .selected_text(actuel)
                    .width(largeur)
                    .truncate()
                    .show_ui(ui, |ui| {
                        for m in &self.micros {
                            ui.selectable_value(&mut choisi, Some(m.id.clone()), &m.nom);
                        }
                    });
            });
            if choisi != self.config.micro || actualiser {
                self.config.micro = choisi;
                self.relancer();
            }
            if let Some(erreur) = &self.erreur_micro {
                ui.colored_label(ROUGE, erreur);
            }

            let r = &mut self.config.reglages;
            ui.add_space(4.0);
            let seuil = r.gate.then_some(r.gate_seuil);
            vumetre(ui, "Entrée", self.niveaux.entree, seuil);
            vumetre(ui, "Vers Discord", self.niveaux.sortie, None);
            if self.niveaux.coupures > 0 {
                let texte = format!("Coupures audio : {}", self.niveaux.coupures);
                ui.label(RichText::new(texte).color(ACCENT));
            }
            ui.add_space(4.0);
            curseur(ui, "Volume", &mut r.volume, -30.0..=20.0, " dB", 1);
            let mut ecoute = self.ecoute;
            let mut calibrer = false;
            ui.horizontal(|ui| {
                let bouton = Button::new("M'écouter").selected(ecoute);
                ecoute ^= ui
                    .add(bouton)
                    .on_hover_text("Entends ta voix traitée dans la sortie par défaut de Windows")
                    .clicked();
                let bouton =
                    Button::new(RichText::new("Calibrer ma voix").color(FOND)).fill(ACCENT);
                calibrer = ui.add_enabled(self.moteur.is_some(), bouton).clicked();
            });
            if calibrer {
                self.calibrer();
            }
            if ecoute != self.ecoute {
                self.changer_ecoute(ecoute);
            }
        });

        carte(ui, |ui| self.carte_bruit(ui));

        let r = &mut self.config.reglages;
        let possible = self.moteur.as_ref().is_none_or(|m| m.debruit_possible());
        effet(
            ui,
            "Réduction de bruit par IA",
            &mut r.debruit,
            None,
            |ui| {
                curseur(ui, "Force", &mut r.debruit_force, 0.0..=100.0, " %", 0);
                if !possible {
                    ui.colored_label(
                        ACCENT,
                        "Règle ton micro sur 48000 Hz dans Windows pour l'activer.",
                    );
                }
            },
        );
    }

    fn colonne_effets(&mut self, ui: &mut Ui) {
        let gate_ouvert = self.niveaux.gate_ouvert;
        let reduction = self.niveaux.reduction;
        let r = &mut self.config.reglages;

        effet(ui, "Filtre passe-haut", &mut r.passe_haut, None, |ui| {
            curseur(
                ui,
                "Coupe sous",
                &mut r.passe_haut_hz,
                40.0..=300.0,
                " Hz",
                0,
            );
        });
        let etat = if gate_ouvert { "ouvert" } else { "fermé" };
        effet(ui, "Noise gate", &mut r.gate, Some(etat.into()), |ui| {
            curseur(ui, "Seuil", &mut r.gate_seuil, -80.0..=-10.0, " dB", 0);
            curseur(
                ui,
                "Maintien",
                &mut r.gate_maintien,
                20.0..=1000.0,
                " ms",
                0,
            );
        });
        let fs = self.moteur.as_ref().map_or(48000.0, |m| m.frequence());
        let nombre = r.points.liste().len();
        let etat = format!("{nombre} point{}", if nombre > 1 { "s" } else { "" });
        let reglages = *r;
        let mut ouvrir = false;
        effet(ui, "Égaliseur", &mut r.eq, Some(etat), |ui| {
            ouvrir = courbe::apercu(ui, &reglages, fs).clicked();
            ouvrir |= ui.button("Modifier la courbe").clicked();
        });
        if ouvrir {
            self.page = Page::Egaliseur;
        }
        let etat = format!("-{reduction:.0} dB");
        effet(ui, "Compresseur", &mut r.comp, Some(etat), |ui| {
            curseur(ui, "Seuil", &mut r.comp_seuil, -50.0..=0.0, " dB", 0);
            curseur(ui, "Ratio", &mut r.comp_ratio, 1.0..=10.0, " : 1", 1);
            curseur(ui, "Gain", &mut r.comp_gain, 0.0..=20.0, " dB", 1);
        });

        if ui.button("Remettre les réglages d'origine").clicked() {
            *r = Reglages {
                eq: r.eq,
                grave: r.grave,
                medium: r.medium,
                aigu: r.aigu,
                points: r.points,
                ..Reglages::default()
            };
        }
    }

    fn page_entree(&mut self, ui: &mut Ui) {
        if self.calibration.is_some() {
            carte(ui, |ui| self.carte_calibration(ui));
            return;
        }
        if self.bilan.is_some() {
            carte(ui, |ui| self.carte_bilan(ui));
        }
        ui.columns(2, |colonnes| {
            self.colonne_micro(&mut colonnes[0]);
            self.colonne_effets(&mut colonnes[1]);
        });
    }

    fn entete(&mut self, ui: &mut Ui) {
        let entree = self.page != Page::Sortie;
        ui.horizontal(|ui| {
            if onglet(ui, "Entrée", "ton micro", entree).clicked() && !entree {
                self.page = Page::Entree;
            }
            if onglet(ui, "Sortie", "ce que tu entends", !entree).clicked() {
                self.page = Page::Sortie;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let muet = &mut self.config.reglages.muet;
                let (texte, fond) = if *muet {
                    ("Micro coupé", ROUGE.gamma_multiply(0.7))
                } else {
                    ("Couper le micro", CREUX)
                };
                let bouton = Button::new(texte).fill(fond).min_size(vec2(130.0, 30.0));
                let libre = self.calibration.is_none();
                *muet ^= ui.add_enabled(libre, bouton).clicked();
                ui.menu_button("Options", |ui| self.options(ui));
            });
        });
        ui.separator();
        if entree && self.calibration.is_none() {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.page, Page::Entree, "Réglages");
                ui.selectable_value(&mut self.page, Page::Egaliseur, "Égaliseur");
            });
        }
        ui.add_space(4.0);
    }

    fn options(&mut self, ui: &mut Ui) {
        ui.set_min_width(300.0);
        let mut demarrage = self.demarrage;
        if ui
            .checkbox(&mut demarrage, "Lancer Mixeur au démarrage de Windows")
            .changed()
        {
            let _ = bureau::regler_demarrage(demarrage);
            self.demarrage = bureau::demarrage_actif();
        }
        ui.checkbox(
            &mut self.config.rester_actif,
            "Rester actif quand je ferme la fenêtre",
        );
        ui.separator();
        if ui.button("Quitter Mixeur").clicked() {
            self.quitter = true;
        }
        ui.label(
            RichText::new(concat!("Version ", env!("CARGO_PKG_VERSION")))
                .size(12.0)
                .color(DISCRET),
        );
    }

    fn gerer_bureau(&mut self, ctx: &egui::Context) {
        let libre = self.calibration.is_none();
        let muet = self.config.reglages.muet;
        if let Some(bureau) = &mut self.bureau {
            for action in bureau.actions() {
                match action {
                    Action::Ouvrir => {
                        self.cacher = false;
                        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                        ctx.send_viewport_cmd(ViewportCommand::Focus);
                    }
                    Action::Muet if libre => self.config.reglages.muet ^= true,
                    Action::Muet => {}
                    Action::Quitter => self.quitter = true,
                }
            }
            bureau.afficher(self.config.reglages.muet);
        }
        if muet != self.config.reglages.muet {
            self.appliquer();
        }
        if self.cacher && self.bureau.is_some() && self.affichee {
            self.cacher = false;
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        }
        if self.quitter {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }

    fn gerer_fermeture(&mut self, ui: &Ui) {
        let demande = ui.input(|i| i.viewport().close_requested());
        let garder = self.config.rester_actif && self.cable && self.bureau.is_some();
        if demande && garder && !self.quitter {
            ui.send_viewport_cmd(ViewportCommand::CancelClose);
            if self.config.prevenu {
                self.cacher = true;
            } else {
                self.avis = true;
            }
        }
        if !self.avis {
            return;
        }
        egui::Modal::new(egui::Id::unique("avis")).show(ui, |ui| {
            ui.set_width(380.0);
            ui.label(RichText::new("Mixeur reste actif").size(20.0).strong());
            ui.label("Ton micro continue de passer par l'app. Tu la retrouves près de l'horloge de Windows : un clic sur son icône rouvre la fenêtre, un clic droit permet de quitter.");
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if bouton_principal(ui, "D'accord").clicked() {
                    self.config.prevenu = true;
                    self.avis = false;
                    self.cacher = true;
                }
                if ui.button("Quitter Mixeur").clicked() {
                    self.quitter = true;
                }
            });
        });
    }

    fn page_egaliseur(&mut self, ui: &mut Ui) {
        let fs = self.moteur.as_ref().map_or(48000.0, |m| m.frequence());
        let mut ecoute = self.ecoute;
        ui.horizontal(|ui| {
            ui.checkbox(
                &mut self.config.reglages.eq,
                RichText::new("Égaliseur du micro").size(18.0).strong(),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ecoute ^= ui.add(Button::new("M'écouter").selected(ecoute)).clicked();
            });
        });
        let hauteur = (ui.available_height() - 150.0).clamp(220.0, 620.0);
        let r = &mut self.config.reglages;
        self.editeur.montrer(ui, r, fs, hauteur);
        ui.add_space(6.0);
        ui.columns(3, |c| {
            curseur(&mut c[0], "Basses", &mut r.grave, -12.0..=12.0, " dB", 1);
            curseur(&mut c[1], "Voix", &mut r.medium, -12.0..=12.0, " dB", 1);
            curseur(&mut c[2], "Aigus", &mut r.aigu, -12.0..=12.0, " dB", 1);
        });
        if ecoute != self.ecoute {
            self.changer_ecoute(ecoute);
        }
    }

    fn page_sortie(&mut self, ui: &mut Ui) {
        let Some(son) = &mut self.son else {
            ui.colored_label(ROUGE, "Impossible d'accéder au son de Windows");
            return;
        };
        let lecture = son.lire();

        carte(ui, |ui| {
            let mut choisi = son.choix.clone();
            let actuel = match &choisi {
                None => format!("Par défaut : {}", son.nom_sortie()),
                Some(_) => son.nom_sortie().to_string(),
            };
            let mut actualiser = false;
            ligne_droite(ui, |ui| {
                actualiser = ui.button("Actualiser").clicked();
                let largeur = ui.available_width();
                ComboBox::from_id_salt("sortie")
                    .selected_text(actuel)
                    .width(largeur)
                    .truncate()
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut choisi, None, "Sortie par défaut de Windows");
                        for (id, nom) in &son.sorties {
                            ui.selectable_value(&mut choisi, Some(id.clone()), nom);
                        }
                    });
            });
            if actualiser {
                let _ = son.lister();
            }
            if choisi != son.choix {
                son.choisir(choisi);
            }
            match &lecture {
                Ok((general, _)) => {
                    if let Some(c) = tranche(ui, general) {
                        let _ = son.regler_general(&c);
                    }
                }
                Err(e) => {
                    ui.colored_label(ROUGE, e.to_string());
                }
            }
        });

        ui.add_space(4.0);
        ui.label(RichText::new("Applications").size(15.0).strong());
        let Ok((_, apps)) = &lecture else { return };
        if apps.is_empty() {
            ui.label(
                RichText::new("Aucune application ne joue de son sur cette sortie.").color(DISCRET),
            );
        }
        ui.columns(2, |colonnes| {
            for (i, app) in apps.iter().enumerate() {
                carte(&mut colonnes[i % 2], |ui| {
                    if let Some(c) = tranche(ui, app) {
                        let _ = son.regler_app(&c);
                    }
                });
            }
        });
    }
}

impl eframe::App for Interface {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let reduite = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        ctx.request_repaint_after(Duration::from_millis(if reduite { 500 } else { 33 }));

        self.gerer_bureau(ctx);
        if !self.cable {
            return;
        }
        if let Some(moteur) = &mut self.moteur {
            let n = moteur.actualiser();
            self.niveaux = Niveaux {
                entree: n.entree.max(self.niveaux.entree - 1.5),
                sortie: n.sortie.max(self.niveaux.sortie - 1.5),
                ..n
            };
        } else {
            self.niveaux.entree = PLANCHER;
            self.niveaux.sortie = PLANCHER;
        }
        self.avancer_calibration();
        self.avancer_apprentissage();
        let arrete = self.moteur.as_ref().is_none_or(|m| m.perdu());
        if arrete && Instant::now() >= self.prochain_essai {
            self.relancer();
        }
        if self.modifiee.elapsed() > Duration::from_secs(1) {
            self.modifiee = Instant::now();
            self.enregistrer();
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.affichee = true;
        self.gerer_fermeture(ui);
        let avant = self.config.reglages;
        egui::CentralPanel::default()
            .frame(Frame::new().fill(FOND).inner_margin(Margin::same(16)))
            .show(ui, |ui| {
                if !self.cable {
                    self.ecran_installation(ui);
                    return;
                }
                self.entete(ui);
                let page = match self.page {
                    Page::Egaliseur if self.calibration.is_some() => Page::Entree,
                    page => page,
                };
                if page == Page::Egaliseur {
                    carte(ui, |ui| self.page_egaliseur(ui));
                    return;
                }
                ScrollArea::vertical()
                    .id_salt(page as u8)
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        if page == Page::Sortie {
                            self.page_sortie(ui);
                        } else {
                            self.page_entree(ui);
                        }
                    });
            });
        if avant != self.config.reglages
            && let Some(moteur) = &mut self.moteur
        {
            moteur.regler(self.config.reglages);
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.enregistrer();
    }
}

fn style(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = vec2(8.0, 6.0);
        s.spacing.scroll = egui::style::ScrollStyle::solid();
        s.spacing.button_padding = vec2(10.0, 5.0);
        s.spacing.interact_size.y = 24.0;
        let v = &mut s.visuals;
        v.override_text_color = Some(TEXTE);
        v.panel_fill = FOND;
        v.window_fill = CARTE;
        v.selection.bg_fill = ACCENT.gamma_multiply(0.45);
        v.selection.stroke = Stroke::new(1.0, TEXTE);
        v.slider_trailing_fill = true;
        v.hyperlink_color = ACCENT;
        for w in [
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.open,
        ] {
            w.corner_radius = CornerRadius::same(5);
            w.bg_fill = CREUX;
            w.weak_bg_fill = CREUX;
        }
        v.widgets.hovered.weak_bg_fill = Color32::from_rgb(72, 78, 90);
    });
}

fn onglet(ui: &mut Ui, nom: &str, detail: &str, choisi: bool) -> egui::Response {
    let (zone, reponse) = ui.allocate_exact_size(vec2(170.0, 48.0), Sense::click());
    let fond = match (choisi, reponse.hovered()) {
        (true, _) => ACCENT,
        (false, true) => CREUX,
        (false, false) => CARTE,
    };
    let (texte, second) = if choisi {
        (FOND, FOND)
    } else {
        (TEXTE, DISCRET)
    };
    let p = ui.painter();
    p.rect_filled(zone, 8.0, fond);
    p.text(
        zone.left_center() + vec2(14.0, -8.0),
        Align2::LEFT_CENTER,
        nom,
        FontId::proportional(17.0),
        texte,
    );
    p.text(
        zone.left_center() + vec2(14.0, 11.0),
        Align2::LEFT_CENTER,
        detail,
        FontId::proportional(12.0),
        second,
    );
    reponse.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn carte<R>(ui: &mut Ui, contenu: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::new()
        .fill(CARTE)
        .corner_radius(8)
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            contenu(ui)
        })
        .inner
}

fn ligne_droite(ui: &mut Ui, contenu: impl FnOnce(&mut Ui)) {
    let taille = vec2(ui.available_width(), ui.spacing().interact_size.y);
    ui.allocate_ui_with_layout(taille, Layout::right_to_left(Align::Center), contenu);
}

fn etiquette(ui: &mut Ui, nom: &str) {
    let (zone, _) = ui.allocate_exact_size(vec2(84.0, 20.0), Sense::hover());
    ui.painter().text(
        zone.left_center(),
        Align2::LEFT_CENTER,
        nom,
        FontId::proportional(13.0),
        TEXTE,
    );
}

fn effet(
    ui: &mut Ui,
    nom: &str,
    actif: &mut bool,
    etat: Option<String>,
    contenu: impl FnOnce(&mut Ui),
) {
    carte(ui, |ui| {
        ui.horizontal(|ui| {
            ui.checkbox(actif, RichText::new(nom).size(15.0).strong());
            if let Some(etat) = etat.filter(|_| *actif) {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(etat).color(DISCRET));
                });
            }
        });
        ui.add_enabled_ui(*actif, contenu);
    });
}

fn curseur(
    ui: &mut Ui,
    nom: &str,
    valeur: &mut f32,
    plage: std::ops::RangeInclusive<f32>,
    unite: &str,
    decimales: usize,
) {
    ui.horizontal(|ui| {
        etiquette(ui, nom);
        ui.spacing_mut().slider_width = (ui.available_width() - 84.0).max(60.0);
        ui.add(
            Slider::new(valeur, plage)
                .suffix(unite)
                .fixed_decimals(decimales),
        );
    });
}

fn bouton_muet(ui: &mut Ui, muet: &mut bool) -> bool {
    let (texte, fond) = if *muet {
        ("Muet", ROUGE.gamma_multiply(0.7))
    } else {
        ("Couper", CREUX)
    };
    let clic = ui
        .add(Button::new(texte).fill(fond).min_size(vec2(70.0, 24.0)))
        .clicked();
    *muet ^= clic;
    clic
}

fn bouton_principal(ui: &mut Ui, texte: &str) -> egui::Response {
    ui.add(
        Button::new(RichText::new(texte).size(16.0).strong().color(FOND))
            .fill(ACCENT)
            .min_size(vec2(200.0, 38.0)),
    )
}

fn barre(ui: &mut Ui, niveau: f32, repere: Option<f32>, largeur: f32) {
    let (zone, _) = ui.allocate_exact_size(vec2(largeur, 10.0), Sense::hover());
    let position = |db: f32| {
        let t = ((db - PLANCHER) / -PLANCHER).clamp(0.0, 1.0);
        zone.left() + t * zone.width()
    };
    let p = ui.painter();
    p.rect_filled(zone, 3.0, CREUX);
    for (debut, fin, couleur) in [
        (PLANCHER, -18.0, VERT),
        (-18.0, -6.0, ACCENT),
        (-6.0, 0.0, ROUGE),
    ] {
        if niveau > debut {
            let mut r = zone;
            r.min.x = position(debut);
            r.max.x = position(niveau.min(fin));
            p.rect_filled(r, 0.0, couleur);
        }
    }
    if let Some(repere) = repere {
        p.vline(
            position(repere),
            zone.y_range().expand(3.0),
            Stroke::new(2.0, TEXTE),
        );
    }
}

fn vumetre(ui: &mut Ui, nom: &str, niveau: f32, repere: Option<f32>) {
    ui.horizontal(|ui| {
        etiquette(ui, nom);
        let largeur = (ui.available_width() - 62.0).max(60.0);
        barre(ui, niveau, repere, largeur);
        let (zone, _) = ui.allocate_exact_size(vec2(54.0, 18.0), Sense::hover());
        let texte = if niveau <= PLANCHER {
            "silence".into()
        } else {
            format!("{niveau:.0} dB")
        };
        ui.painter().text(
            zone.right_center(),
            Align2::RIGHT_CENTER,
            texte,
            FontId::proportional(12.0),
            DISCRET,
        );
    });
}

fn tranche(ui: &mut Ui, canal: &Canal) -> Option<Canal> {
    let mut c = canal.clone();
    let mut change = false;
    ui.push_id(&canal.nom, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(&c.nom).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                change |= bouton_muet(ui, &mut c.muet);
            });
        });
        let largeur = ui.available_width();
        barre(ui, db(c.niveau), None, largeur);
        ui.spacing_mut().slider_width = (ui.available_width() - 68.0).max(60.0);
        let mut pourcent = c.volume * 100.0;
        let curseur = Slider::new(&mut pourcent, 0.0..=100.0)
            .suffix(" %")
            .fixed_decimals(0);
        if ui.add(curseur).changed() {
            c.volume = (pourcent / 100.0).clamp(0.0, 1.0);
            change = true;
        }
    });
    change.then_some(c)
}
