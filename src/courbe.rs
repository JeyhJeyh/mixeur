use eframe::egui::{
    self, Align2, Color32, ComboBox, CornerRadius, DragValue, FontId, Key, PointerButton, Pos2,
    Rect, RichText, Sense, Shape, Stroke, Ui, pos2, vec2,
};

use crate::dsp::Reglages;
use crate::eq::{
    Coefs, FREQ_MAX, FREQ_MIN, Forme, GAIN_MAX, POINTS_MAX, Point, Points, Q_MAX, Q_MIN, ensemble,
};
use crate::interface::{ACCENT, CARTE, CREUX, DISCRET, FOND, TEXTE};

const ECHELLE: f32 = 18.0;
const F_GAUCHE: f32 = 16.0;
const F_DROITE: f32 = 22000.0;
const RAYON: f32 = 6.0;
const PRISE: f32 = 14.0;
const MARGE_GAUCHE: f32 = 34.0;

const BANDES: [(&str, f32); 6] = [
    ("Sub-basses", 60.0),
    ("Basses", 250.0),
    ("Bas-médiums", 500.0),
    ("Médiums", 2000.0),
    ("Hauts-médiums", 6000.0),
    ("Aigus", F_DROITE),
];

const COULEURS: [Color32; 8] = [
    Color32::from_rgb(240, 164, 58),
    Color32::from_rgb(92, 188, 236),
    Color32::from_rgb(126, 206, 112),
    Color32::from_rgb(236, 112, 132),
    Color32::from_rgb(176, 146, 246),
    Color32::from_rgb(82, 208, 184),
    Color32::from_rgb(232, 210, 92),
    Color32::from_rgb(238, 138, 212),
];

#[derive(Default)]
pub struct Editeur {
    choisi: Option<usize>,
    glisse: Option<usize>,
    efface: Option<Points>,
}

struct Repere {
    zone: Rect,
    fs: f32,
}

impl Repere {
    fn x(&self, freq: f32) -> f32 {
        let t = (freq / F_GAUCHE).ln() / (F_DROITE / F_GAUCHE).ln();
        self.zone.left() + t * self.zone.width()
    }

    fn freq(&self, x: f32) -> f32 {
        let t = (x - self.zone.left()) / self.zone.width();
        F_GAUCHE * (F_DROITE / F_GAUCHE).powf(t)
    }

    fn y(&self, db: f32) -> f32 {
        self.zone.center().y - db / ECHELLE * self.zone.height() / 2.0
    }

    fn db(&self, y: f32) -> f32 {
        (self.zone.center().y - y) / (self.zone.height() / 2.0) * ECHELLE
    }

    fn limite(&self) -> f32 {
        self.fs * 0.49
    }

    fn tracer(&self, coefs: &[Coefs]) -> Vec<Pos2> {
        let n = (self.zone.width() / 2.0) as usize;
        (0..=n)
            .map(|i| {
                let x = self.zone.left() + i as f32 / n as f32 * self.zone.width();
                let f = self.freq(x).min(self.limite());
                pos2(x, self.y(total(coefs, f, self.fs)))
            })
            .collect()
    }
}

fn total(coefs: &[Coefs], freq: f32, fs: f32) -> f32 {
    coefs.iter().map(|c| c.reponse(freq, fs)).sum()
}

fn coefs(r: &Reglages, fs: f32) -> Vec<Coefs> {
    ensemble(r.grave, r.medium, r.aigu)
        .iter()
        .chain(r.points.liste())
        .map(|p| Coefs::new(p, fs))
        .collect()
}

fn viser(r: &mut Reglages, i: usize, freq: f32, db: f32, fs: f32) {
    let points = r.points.liste_mut();
    points[i].freq = freq.clamp(FREQ_MIN, FREQ_MAX.min(fs * 0.49));
    let freq = points[i].freq;
    let actif = std::mem::replace(&mut points[i].actif, false);
    let autres = total(&coefs(r, fs), freq, fs);
    let p = &mut r.points.liste_mut()[i];
    p.actif = actif;
    p.viser(db - autres);
}

pub fn apercu(ui: &mut Ui, r: &Reglages, fs: f32) -> egui::Response {
    let taille = vec2(ui.available_width(), 74.0);
    let (zone, reponse) = ui.allocate_exact_size(taille, Sense::click());
    let repere = Repere { zone, fs };
    let p = ui.painter_at(zone);
    p.rect_filled(zone, 5.0, FOND);
    p.hline(zone.x_range(), repere.y(0.0), Stroke::new(1.0, CREUX));
    let couleur = if r.eq { TEXTE } else { DISCRET };
    p.add(Shape::line(
        repere.tracer(&coefs(r, fs)),
        Stroke::new(1.5, couleur),
    ));
    reponse.on_hover_cursor(egui::CursorIcon::PointingHand)
}

impl Editeur {
    pub fn montrer(&mut self, ui: &mut Ui, r: &mut Reglages, fs: f32, hauteur: f32) {
        let (tout, _) = ui.allocate_exact_size(vec2(ui.available_width(), hauteur), Sense::hover());
        let zone = Rect::from_min_max(
            tout.min + vec2(MARGE_GAUCHE, 26.0),
            tout.max - vec2(0.0, 20.0),
        );
        let repere = Repere { zone, fs };
        grille(ui, &repere);
        let reponse = ui.interact(zone, ui.scope_id().with("courbe"), Sense::click_and_drag());
        self.souris(ui, &reponse, &repere, r);
        self.dessiner(ui, &reponse, &repere, r);
        ui.add_space(4.0);
        self.details(ui, r, fs);
    }

    fn souris(&mut self, ui: &Ui, reponse: &egui::Response, repere: &Repere, r: &mut Reglages) {
        if self.choisi.is_some_and(|i| i >= r.points.liste().len()) {
            self.choisi = None;
            self.glisse = None;
        }
        let coefs = coefs(r, repere.fs);
        let places = places(repere, &coefs, r);
        let proche = |souris: Pos2| {
            places
                .iter()
                .map(|p| p.distance(souris))
                .enumerate()
                .filter(|(_, d)| *d <= PRISE)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(i, _)| i)
        };
        let sur_ligne = |souris: Pos2| {
            let freq = repere.freq(souris.x).min(repere.limite());
            let y = repere.y(total(&coefs, freq, repere.fs));
            (y.clamp(repere.zone.top(), repere.zone.bottom()) - souris.y).abs() <= PRISE
        };

        if reponse.drag_started_by(PointerButton::Primary)
            && let Some(depart) = ui.input(|i| i.pointer.press_origin())
        {
            self.glisse = proche(depart).or_else(|| {
                sur_ligne(depart)
                    .then(|| self.creer(r, repere, depart))
                    .flatten()
            });
            self.choisi = self.glisse.or(self.choisi);
        }
        if let (Some(i), Some(souris)) = (self.glisse, reponse.interact_pointer_pos())
            && reponse.dragged_by(PointerButton::Primary)
        {
            viser(r, i, repere.freq(souris.x), repere.db(souris.y), repere.fs);
        }
        if reponse.drag_stopped() {
            self.glisse = None;
        }

        let Some(souris) = reponse.interact_pointer_pos().or(reponse.hover_pos()) else {
            return;
        };
        if reponse.secondary_clicked() {
            if let Some(i) = proche(souris) {
                self.retirer(r, i);
            }
        } else if reponse.clicked() {
            if let Some(i) = proche(souris) {
                self.choisi = Some(i);
            } else if sur_ligne(souris) || reponse.double_clicked() {
                self.choisi = self.creer(r, repere, souris).or(self.choisi);
            } else {
                self.choisi = None;
            }
        }

        if reponse.hovered() {
            let molette = ui.input(|i| i.smooth_scroll_delta().y);
            let vise = proche(souris).or(self.choisi);
            if molette != 0.0
                && let Some(i) = vise
            {
                let p = &mut r.points.liste_mut()[i];
                p.q *= (molette * 0.004).exp();
                p.borner();
            }
            let supprimer = ui.input(|i| i.key_pressed(Key::Delete));
            if supprimer && let Some(i) = self.choisi {
                self.retirer(r, i);
            }
        }
    }

    fn creer(&mut self, r: &mut Reglages, repere: &Repere, ou: Pos2) -> Option<usize> {
        let i = r.points.ajouter(Point::default())?;
        let freq = repere.freq(ou.x);
        viser(r, i, freq, repere.db(ou.y), repere.fs);
        self.efface = None;
        Some(i)
    }

    fn retirer(&mut self, r: &mut Reglages, i: usize) {
        self.efface = Some(r.points);
        r.points.retirer(i);
        self.choisi = None;
        self.glisse = None;
    }

    fn dessiner(&self, ui: &Ui, reponse: &egui::Response, repere: &Repere, r: &Reglages) {
        let peintre = ui.painter_at(repere.zone.expand(RAYON + 3.0));
        let courbe = ui.painter_at(repere.zone);
        let coefs = coefs(r, repere.fs);
        let places = places(repere, &coefs, r);
        let survole = reponse
            .hover_pos()
            .and_then(|s| places.iter().position(|p| p.distance(s) <= PRISE));

        if let Some(i) = self.choisi.filter(|i| *i < places.len()) {
            let seul = Coefs::new(&r.points.liste()[i], repere.fs);
            let couleur = COULEURS[i % COULEURS.len()];
            let zero = repere.y(0.0);
            for paire in repere.tracer(&[seul]).windows(2) {
                let bas = [pos2(paire[1].x, zero), pos2(paire[0].x, zero)];
                courbe.add(Shape::convex_polygon(
                    vec![paire[0], paire[1], bas[0], bas[1]],
                    couleur.gamma_multiply(0.18),
                    Stroke::NONE,
                ));
            }
            courbe.add(Shape::line(
                repere.tracer(&[seul]),
                Stroke::new(1.0, couleur.gamma_multiply(0.7)),
            ));
        }

        let blanc = if r.eq { Color32::WHITE } else { DISCRET };
        courbe.add(Shape::line(repere.tracer(&coefs), Stroke::new(2.0, blanc)));

        for (i, (place, p)) in places.iter().zip(r.points.liste()).enumerate() {
            let couleur = COULEURS[i % COULEURS.len()];
            if self.choisi == Some(i) || survole == Some(i) {
                peintre.circle_filled(*place, RAYON + 5.0, couleur.gamma_multiply(0.3));
            }
            if p.actif {
                peintre.circle(*place, RAYON, couleur, Stroke::new(1.5, FOND));
            } else {
                peintre.circle(*place, RAYON, FOND, Stroke::new(2.0, couleur));
            }
        }

        if let Some(i) = self.glisse.or(survole).filter(|i| *i < places.len()) {
            let p = &r.points.liste()[i];
            let texte = if p.forme.est_coupe() {
                format!("{}  Q {:.2}", hertz(p.freq), p.q)
            } else {
                format!("{}  {:+.1} dB", hertz(p.freq), p.gain)
            };
            let police = FontId::proportional(13.0);
            let galley = ui.painter().layout_no_wrap(texte, police, TEXTE);
            let haut = places[i].y - repere.zone.top() < 44.0;
            let decalage = if haut { 28.0 } else { -28.0 };
            let demi = galley.size().x / 2.0 + 8.0;
            let x = places[i]
                .x
                .clamp(repere.zone.left() + demi, repere.zone.right() - demi);
            let boite = Rect::from_center_size(
                pos2(x, places[i].y + decalage),
                galley.size() + vec2(16.0, 8.0),
            );
            peintre.rect_filled(boite, 5.0, CREUX);
            peintre.galley(boite.min + vec2(8.0, 4.0), galley, TEXTE);
        }
    }

    fn details(&mut self, ui: &mut Ui, r: &mut Reglages, fs: f32) {
        let nombre = r.points.liste().len();
        let mut supprimer = None;
        let mut vider = false;
        ui.horizontal(|ui| {
            ui.set_min_height(30.0);
            match self.choisi.filter(|i| *i < nombre) {
                Some(i) => {
                    let p = &mut r.points.liste_mut()[i];
                    let (pastille, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                    ui.painter().circle_filled(
                        pastille.center(),
                        RAYON,
                        COULEURS[i % COULEURS.len()],
                    );
                    ui.checkbox(&mut p.actif, "Actif");
                    ComboBox::from_id_salt("forme")
                        .selected_text(p.forme.nom())
                        .width(120.0)
                        .show_ui(ui, |ui| {
                            for forme in Forme::TOUTES {
                                ui.selectable_value(&mut p.forme, forme, forme.nom());
                            }
                        });
                    ui.label("Fréquence");
                    let vitesse = p.freq as f64 * 0.005;
                    ui.add(
                        DragValue::new(&mut p.freq)
                            .range(FREQ_MIN..=FREQ_MAX.min(fs * 0.49))
                            .speed(vitesse)
                            .fixed_decimals(0)
                            .suffix(" Hz"),
                    );
                    if !p.forme.est_coupe() {
                        ui.label("Gain");
                        ui.add(
                            DragValue::new(&mut p.gain)
                                .range(-GAIN_MAX..=GAIN_MAX)
                                .speed(0.05)
                                .fixed_decimals(1)
                                .suffix(" dB"),
                        );
                    }
                    ui.label("Largeur (Q)");
                    ui.add(
                        DragValue::new(&mut p.q)
                            .range(Q_MIN..=Q_MAX)
                            .speed(0.01)
                            .fixed_decimals(2),
                    );
                    if ui.button("Supprimer").clicked() {
                        supprimer = Some(i);
                    }
                }
                None if nombre == POINTS_MAX => {
                    ui.colored_label(ACCENT, format!("Maximum atteint : {POINTS_MAX} points"));
                }
                None => {
                    ui.label(
                        RichText::new("Clique sur la ligne blanche pour ajouter un point.")
                            .color(DISCRET),
                    );
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if nombre > 0 {
                    vider = ui.button("Tout effacer").clicked();
                }
                if let Some(avant) = self.efface
                    && ui.button("Annuler la suppression").clicked()
                {
                    r.points = avant;
                    self.efface = None;
                }
            });
        });
        if let Some(i) = supprimer {
            self.retirer(r, i);
        }
        if vider {
            self.efface = Some(r.points);
            r.points = Points::default();
            self.choisi = None;
        }
        ui.label(
            RichText::new(
                "Glisser : déplacer    Molette : largeur    Clic droit ou Suppr : supprimer",
            )
            .size(12.0)
            .color(DISCRET),
        );
    }
}

fn places(repere: &Repere, coefs: &[Coefs], r: &Reglages) -> Vec<Pos2> {
    r.points
        .liste()
        .iter()
        .map(|p| {
            let freq = p.freq.min(repere.limite());
            let y = repere.y(total(coefs, freq, repere.fs));
            pos2(
                repere.x(freq),
                y.clamp(repere.zone.top(), repere.zone.bottom()),
            )
        })
        .collect()
}

fn hertz(f: f32) -> String {
    if f >= 1000.0 {
        format!("{:.1} kHz", f / 1000.0)
    } else {
        format!("{f:.0} Hz")
    }
}

fn grille(ui: &Ui, repere: &Repere) {
    let zone = repere.zone;
    let p = ui.painter();
    p.rect_filled(zone, 4.0, FOND);
    let police = FontId::proportional(11.0);

    let mut debut = F_GAUCHE;
    for (nom, fin) in BANDES {
        let boite = Rect::from_min_max(
            pos2(repere.x(debut) + 1.0, zone.top() - 26.0),
            pos2(repere.x(fin) - 1.0, zone.top() - 4.0),
        );
        p.rect_filled(boite, CornerRadius::same(3), CARTE.gamma_multiply(1.4));
        p.with_clip_rect(boite).text(
            boite.center(),
            Align2::CENTER_CENTER,
            nom,
            police.clone(),
            DISCRET,
        );
        debut = fin;
    }

    let fin = Stroke::new(1.0, CREUX.gamma_multiply(0.35));
    let fort = Stroke::new(1.0, CREUX.gamma_multiply(0.8));
    for decade in [10.0, 100.0, 1000.0, 10000.0] {
        for i in 1..10 {
            let f = decade * i as f32;
            if (F_GAUCHE..=F_DROITE).contains(&f) {
                let nomme = matches!(i, 1 | 2 | 5);
                p.vline(repere.x(f), zone.y_range(), if nomme { fort } else { fin });
                if nomme {
                    let texte = if f >= 1000.0 {
                        format!("{} kHz", f / 1000.0)
                    } else {
                        format!("{f} Hz")
                    };
                    p.text(
                        pos2(repere.x(f), zone.bottom() + 4.0),
                        Align2::CENTER_TOP,
                        texte,
                        police.clone(),
                        DISCRET,
                    );
                }
            }
        }
    }
    for db in [-12.0, -6.0, 0.0, 6.0, 12.0] {
        p.hline(
            zone.x_range(),
            repere.y(db),
            if db == 0.0 { fort } else { fin },
        );
        p.text(
            pos2(zone.left() - 6.0, repere.y(db)),
            Align2::RIGHT_CENTER,
            format!("{db:+.0}").replace("+0", "0"),
            police.clone(),
            DISCRET,
        );
    }
}
