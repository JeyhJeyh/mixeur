use crate::bruit::{Nettoyeur, Spectre};
use crate::debruit::{Debruiteur, FREQUENCE};
use crate::eq::{Banc, Coefs, Filtre, Forme, Point, Points, ensemble};
use serde::{Deserialize, Serialize};

const PLAFOND: f32 = 0.95;

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Reglages {
    pub muet: bool,
    pub volume: f32,
    pub bruit: bool,
    pub debruit: bool,
    pub debruit_force: f32,
    pub passe_haut: bool,
    pub passe_haut_hz: f32,
    pub gate: bool,
    pub gate_seuil: f32,
    pub gate_maintien: f32,
    pub eq: bool,
    pub grave: f32,
    pub medium: f32,
    pub aigu: f32,
    pub points: Points,
    pub comp: bool,
    pub comp_seuil: f32,
    pub comp_ratio: f32,
    pub comp_gain: f32,
}

impl Default for Reglages {
    fn default() -> Self {
        Self {
            muet: false,
            volume: 0.0,
            bruit: true,
            debruit: true,
            debruit_force: 90.0,
            passe_haut: true,
            passe_haut_hz: 80.0,
            gate: true,
            gate_seuil: -45.0,
            gate_maintien: 200.0,
            eq: true,
            grave: 0.0,
            medium: 0.0,
            aigu: 0.0,
            points: Points::default(),
            comp: true,
            comp_seuil: -20.0,
            comp_ratio: 3.0,
            comp_gain: 4.0,
        }
    }
}

pub fn db(x: f32) -> f32 {
    20.0 * x.max(1e-6).log10()
}

pub fn lineaire(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

fn coef(ms: f32, fs: f32) -> f32 {
    (-1.0 / (ms * 0.001 * fs)).exp()
}

pub struct Voix {
    fs: f32,
    r: Reglages,
    nettoyeur: Nettoyeur,
    debruiteur: Debruiteur,
    passe_haut: Filtre,
    eq: Banc,
    env: f32,
    env_descente: f32,
    gate: f32,
    gate_ouvre: f32,
    gate_ferme: f32,
    maintien: u32,
    maintien_max: u32,
    comp: f32,
    comp_attaque: f32,
    comp_relache: f32,
    volume: f32,
    volume_cible: f32,
    volume_lissage: f32,
}

impl Voix {
    pub fn new(fs: f32, r: Reglages) -> Self {
        let mut voix = Self {
            fs,
            r,
            nettoyeur: Nettoyeur::new(),
            debruiteur: Debruiteur::new(),
            passe_haut: Filtre::default(),
            eq: Banc::new(fs),
            env: 0.0,
            env_descente: coef(50.0, fs),
            gate: 0.0,
            gate_ouvre: coef(2.0, fs),
            gate_ferme: coef(80.0, fs),
            maintien: 0,
            maintien_max: 0,
            comp: 0.0,
            comp_attaque: coef(5.0, fs),
            comp_relache: coef(120.0, fs),
            volume: 0.0,
            volume_cible: 0.0,
            volume_lissage: coef(10.0, fs),
        };
        voix.regler(r);
        voix
    }

    pub fn regler(&mut self, r: Reglages) {
        self.r = r;
        let passe_haut = Point {
            forme: Forme::CoupeGrave,
            freq: r.passe_haut_hz,
            ..Point::default()
        };
        self.passe_haut.coefs = Coefs::new(&passe_haut, self.fs);
        let ensemble = ensemble(r.grave, r.medium, r.aigu);
        let points = ensemble.iter().chain(r.points.liste());
        self.eq
            .regler(points.take(if r.eq { usize::MAX } else { 0 }), self.fs);
        self.maintien_max = (r.gate_maintien * 0.001 * self.fs) as u32;
        self.volume_cible = if r.muet { 0.0 } else { lineaire(r.volume) };
    }

    pub fn apprendre(&mut self, bruit: Spectre) {
        self.nettoyeur.apprendre(bruit);
    }

    pub fn enveloppe(&self) -> f32 {
        self.env
    }

    pub fn gate_ouvert(&self) -> bool {
        !self.r.gate || self.maintien > 0
    }

    pub fn reduction(&self) -> f32 {
        if self.r.comp { self.comp } else { 0.0 }
    }

    pub fn traiter(&mut self, x: f32) -> f32 {
        let mut y = x;
        if self.r.bruit && self.nettoyeur.pret() {
            y = self.nettoyeur.traiter(y);
        }
        if self.r.debruit && self.fs == FREQUENCE {
            y = self.debruiteur.traiter(y, self.r.debruit_force / 100.0);
        }
        if self.r.passe_haut {
            y = self.passe_haut.traiter(y as f64) as f32;
        }

        self.env = y.abs().max(self.env * self.env_descente);
        let niveau = db(self.env);

        if niveau > self.r.gate_seuil {
            self.maintien = self.maintien_max.max(1);
        } else {
            self.maintien = self.maintien.saturating_sub(1);
        }
        let (cible, c) = if self.gate_ouvert() {
            (1.0, self.gate_ouvre)
        } else {
            (0.0, self.gate_ferme)
        };
        self.gate = cible + (self.gate - cible) * c;
        y *= self.gate;

        y = self.eq.traiter(y);

        if self.r.comp {
            let exces = (niveau - self.r.comp_seuil).max(0.0);
            let reduction = exces * (1.0 - 1.0 / self.r.comp_ratio);
            let c = if reduction > self.comp {
                self.comp_attaque
            } else {
                self.comp_relache
            };
            self.comp = reduction + (self.comp - reduction) * c;
            y *= lineaire(self.r.comp_gain - self.comp);
        }

        self.volume = self.volume_cible + (self.volume - self.volume_cible) * self.volume_lissage;
        (y * self.volume).clamp(-PLAFOND, PLAFOND)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::{FRAC_1_SQRT_2, PI};

    fn rms(r: Reglages, freq: f32, ampli: f32) -> f32 {
        let mut v = Voix::new(48000.0, r);
        let s: Vec<f32> = (0..96000)
            .map(|i| v.traiter(ampli * (2.0 * PI * freq * i as f32 / 48000.0).sin()))
            .collect();
        db((s[48000..].iter().map(|x| x * x).sum::<f32>() / 48000.0).sqrt())
    }

    fn neutre() -> Reglages {
        Reglages {
            debruit: false,
            passe_haut: false,
            gate: false,
            eq: false,
            comp: false,
            ..Reglages::default()
        }
    }

    #[test]
    fn neutre_ne_change_rien() {
        assert!((rms(neutre(), 1000.0, 0.5) - db(0.5 * FRAC_1_SQRT_2)).abs() < 0.05);
    }

    #[test]
    fn gate_coupe_le_bruit() {
        assert!(rms(Reglages::default(), 1000.0, lineaire(-55.0)) < -100.0);
    }

    #[test]
    fn compresseur_suit_le_ratio() {
        let r = Reglages {
            comp: true,
            comp_seuil: -40.0,
            comp_ratio: 4.0,
            comp_gain: 0.0,
            ..neutre()
        };
        let ecart = rms(r, 1000.0, 0.5) - rms(r, 1000.0, 0.05);
        assert!((ecart - 5.0).abs() < 1.0, "{ecart}");
    }

    #[test]
    fn passe_haut_attenue_les_graves() {
        let r = Reglages {
            passe_haut: true,
            ..neutre()
        };
        assert!(rms(r, 20.0, 0.5) < rms(r, 1000.0, 0.5) - 20.0);
    }

    #[test]
    fn eq_applique_le_gain_demande() {
        let base = Reglages {
            eq: true,
            ..neutre()
        };
        let plat = rms(base, 1000.0, 0.1);
        for (r, f) in [
            (Reglages { grave: 6.0, ..base }, 30.0),
            (
                Reglages {
                    medium: 6.0,
                    ..base
                },
                1500.0,
            ),
            (Reglages { aigu: 6.0, ..base }, 18000.0),
        ] {
            let gain = rms(r, f, 0.1) - plat;
            assert!((gain - 6.0).abs() < 0.5, "{f} Hz : {gain}");
        }
        let r = Reglages { aigu: 6.0, ..base };
        assert!((rms(r, 200.0, 0.1) - plat).abs() < 0.3);
        let r = Reglages { grave: 6.0, ..base };
        assert!((rms(r, 8000.0, 0.1) - plat).abs() < 0.3);
    }

    #[test]
    fn muet_coupe_tout() {
        let r = Reglages {
            muet: true,
            ..neutre()
        };
        assert!(rms(r, 1000.0, 0.5) < -100.0);
    }

    #[test]
    fn sortie_toujours_bornee() {
        let r = Reglages {
            volume: 20.0,
            grave: 12.0,
            aigu: 12.0,
            ..Reglages::default()
        };
        let mut v = Voix::new(48000.0, r);
        for i in 0..48000 {
            assert!(v.traiter((i as f32 * 0.1).sin()).abs() <= PLAFOND);
        }
    }
}
