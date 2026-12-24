use std::time::{Duration, Instant};

use anyhow::{Result, ensure};

use crate::dsp::Reglages;

pub const MESURES_PAR_SECONDE: u32 = 100;
const REACTION: Duration = Duration::from_millis(700);
const CIBLE: f32 = -14.0;
const PLAFOND_FORT: f32 = -4.0;

pub struct Etape {
    pub titre: &'static str,
    pub consigne: &'static str,
    duree: Duration,
}

pub const ETAPES: [Etape; 3] = [
    Etape {
        titre: "Ne parle pas",
        consigne: "Laisse tourner les bruits habituels : ventilateur, PC, rue.",
        duree: Duration::from_secs(4),
    },
    Etape {
        titre: "Parle normalement",
        consigne: "Par exemple : raconte ta journée, comme si tu étais avec des amis sur Discord.",
        duree: Duration::from_secs(9),
    },
    Etape {
        titre: "Parle fort",
        consigne: "Comme en pleine action : « Il est derrière toi, attention, à gauche ! »",
        duree: Duration::from_secs(5),
    },
];

pub struct Calibration {
    etape: usize,
    debut: Instant,
    mesures: [Vec<f32>; 3],
}

impl Calibration {
    pub fn new() -> Self {
        Self {
            etape: 0,
            debut: Instant::now(),
            mesures: Default::default(),
        }
    }

    pub fn etape(&self) -> (usize, &'static Etape) {
        (self.etape, &ETAPES[self.etape])
    }

    pub fn progression(&self) -> f32 {
        let duree = ETAPES[self.etape].duree.as_secs_f32();
        (self.debut.elapsed().as_secs_f32() / duree).min(1.0)
    }

    pub fn ajouter(&mut self, niveaux: &[f32]) -> bool {
        if self.debut.elapsed() > REACTION {
            self.mesures[self.etape].extend_from_slice(niveaux);
        }
        if self.debut.elapsed() < ETAPES[self.etape].duree {
            return false;
        }
        if self.etape + 1 == ETAPES.len() {
            return true;
        }
        self.etape += 1;
        self.debut = Instant::now();
        false
    }

    pub fn terminer(self, r: Reglages) -> Result<Resultat> {
        let [silence, normal, fort] = self.mesures;
        calculer(silence, normal, fort, r)
    }
}

pub struct Resultat {
    pub reglages: Reglages,
    pub bruit: f32,
    pub voix: f32,
    pub conseil: Option<&'static str>,
}

fn centile(triees: &[f32], p: f32) -> f32 {
    triees[((triees.len() - 1) as f32 * p) as usize]
}

fn calculer(
    mut silence: Vec<f32>,
    mut normal: Vec<f32>,
    mut fort: Vec<f32>,
    avant: Reglages,
) -> Result<Resultat> {
    for mesures in [&mut silence, &mut normal, &mut fort] {
        ensure!(!mesures.is_empty(), "Le micro n'a rien envoyé.");
        mesures.sort_by(f32::total_cmp);
    }
    ensure!(
        centile(&normal, 0.95) > -75.0,
        "Je n'entends rien : vérifie que le micro n'est pas coupé."
    );

    let bruit = centile(&silence, 0.95);
    let limite = (bruit + 6.0).max(centile(&normal, 0.95) - 30.0);
    normal.retain(|n| *n > limite);
    ensure!(
        normal.len() >= MESURES_PAR_SECONDE as usize * 3 / 2,
        "Je ne t'ai pas assez entendu. Recommence en te taisant à la première étape, puis en parlant près du micro."
    );

    let voix = centile(&normal, 0.5);
    ensure!(
        voix - bruit > 12.0,
        "Ta voix se détache trop peu du bruit. Rapproche le micro ou réduis le bruit, puis recommence."
    );
    let voix_basse = centile(&normal, 0.1);
    let voix_forte = centile(&fort, 0.95).max(centile(&normal, 0.95));

    let seuil = (voix_basse - 6.0).min(voix - 18.0).max(bruit + 4.0);
    let ratio = ((voix_forte - voix) / 6.0).clamp(2.0, 6.0);
    let comp_seuil = (voix - 3.0).clamp(-50.0, 0.0);
    let comprimer = |n: f32| n - (n - comp_seuil).max(0.0) * (1.0 - 1.0 / ratio);
    let gain = (CIBLE - comprimer(voix)).min(PLAFOND_FORT - comprimer(voix_forte));
    let comp_gain = gain.clamp(0.0, 20.0);

    let conseil = if voix_forte > -1.0 {
        Some(
            "Ton micro sature quand tu parles fort : baisse son niveau dans Windows et recommence.",
        )
    } else if gain > 30.0 {
        Some("Ton micro est très faible : monte son niveau dans Windows et recommence.")
    } else if voix - bruit < 25.0 {
        Some("Il y a pas mal de bruit autour de toi : rapprocher le micro aiderait.")
    } else {
        None
    };

    Ok(Resultat {
        reglages: Reglages {
            muet: false,
            passe_haut: true,
            gate: true,
            gate_seuil: seuil.clamp(-80.0, -10.0).round(),
            gate_maintien: 250.0,
            comp: true,
            comp_seuil: comp_seuil.round(),
            comp_ratio: ratio,
            comp_gain,
            volume: (gain - comp_gain).clamp(-30.0, 20.0),
            ..avant
        },
        bruit,
        voix,
        conseil,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsp::{Voix, db, lineaire};
    use std::f32::consts::PI;

    const FS: usize = 48000;

    fn sans_debruit() -> Reglages {
        Reglages {
            debruit: false,
            ..Reglages::default()
        }
    }

    fn son(secondes: usize, voix_db: Option<f32>, bruit_db: f32) -> Vec<f32> {
        let mut graine = 1u32;
        (0..secondes * FS)
            .map(|i| {
                graine = graine.wrapping_mul(1664525).wrapping_add(1013904223);
                let bruit = (graine as f32 / u32::MAX as f32 * 2.0 - 1.0) * lineaire(bruit_db);
                let t = i as f32 / FS as f32;
                let parle = t % 1.5 < 1.1;
                let syllabe = 0.25 + 0.75 * (PI * 4.0 * t).sin().abs();
                let voix = voix_db.filter(|_| parle).map_or(0.0, |v| {
                    let onde = (2.0 * PI * 150.0 * t).sin() + 0.5 * (2.0 * PI * 900.0 * t).sin();
                    onde / 1.5 * lineaire(v) * syllabe
                });
                voix + bruit
            })
            .collect()
    }

    fn mesurer(son: &[f32]) -> Vec<f32> {
        let mut v = Voix::new(FS as f32, sans_debruit());
        son.chunks(FS / MESURES_PAR_SECONDE as usize)
            .map(|bloc| {
                bloc.iter()
                    .map(|x| {
                        v.traiter(*x);
                        db(v.enveloppe())
                    })
                    .fold(-120.0, f32::max)
            })
            .collect()
    }

    fn calibrer(voix: f32, bruit: f32) -> Result<Resultat> {
        calculer(
            mesurer(&son(4, None, bruit)),
            mesurer(&son(9, Some(voix), bruit)),
            mesurer(&son(5, Some((voix + 12.0).min(0.0)), bruit)),
            sans_debruit(),
        )
    }

    fn crete(r: Reglages, son: &[f32]) -> f32 {
        let mut v = Voix::new(FS as f32, r);
        let sortie: Vec<f32> = son.iter().map(|x| v.traiter(*x).abs()).collect();
        db(sortie[FS..].iter().copied().fold(0.0, f32::max))
    }

    #[test]
    fn meme_volume_quel_que_soit_le_micro() {
        for (voix, bruit) in [
            (-14.0, -60.0),
            (-28.0, -65.0),
            (-42.0, -80.0),
            (-20.0, -50.0),
        ] {
            let r = calibrer(voix, bruit).unwrap().reglages;
            let normal = crete(r, &son(5, Some(voix), bruit));
            assert!((-17.0..=-7.0).contains(&normal), "{voix} : {normal}");
            let fort = crete(r, &son(5, Some(voix + 12.0), bruit));
            assert!(
                fort < 0.0 && fort - normal < 11.0,
                "{voix} : {normal} {fort}"
            );
        }
    }

    #[test]
    fn gate_coupe_le_bruit_et_garde_la_voix() {
        for (voix, bruit) in [
            (-14.0, -60.0),
            (-28.0, -65.0),
            (-42.0, -80.0),
            (-20.0, -50.0),
        ] {
            let r = calibrer(voix, bruit).unwrap().reglages;
            assert!(crete(r, &son(3, None, bruit)) < -90.0, "{voix} {bruit}");

            let mut v = Voix::new(FS as f32, r);
            let entree = son(6, Some(voix), bruit);
            for (i, x) in entree.iter().enumerate() {
                v.traiter(*x);
                let t = i as f32 / FS as f32 % 1.5;
                if (0.05..1.1).contains(&t) {
                    assert!(v.gate_ouvert(), "{voix} : coupé à {t}");
                }
            }
        }
    }

    #[test]
    fn refuse_les_mauvaises_mesures() {
        let silence = || mesurer(&son(4, None, -60.0));
        let voix = || mesurer(&son(9, Some(-20.0), -60.0));
        let r = sans_debruit();
        assert!(calculer(silence(), silence(), silence(), r).is_err());
        assert!(calculer(voix(), voix(), voix(), r).is_err());
        assert!(calculer(vec![], voix(), voix(), r).is_err());
        assert!(calculer(vec![-120.0; 300], vec![-120.0; 800], vec![-120.0; 400], r).is_err());
    }

    #[test]
    fn garde_l_egaliseur() {
        let avant = Reglages {
            aigu: 4.0,
            passe_haut_hz: 120.0,
            ..sans_debruit()
        };
        let s = mesurer(&son(4, None, -60.0));
        let n = mesurer(&son(9, Some(-20.0), -60.0));
        let r = calculer(s, n.clone(), n, avant).unwrap().reglages;
        assert_eq!((r.aigu, r.passe_haut_hz), (4.0, 120.0));
    }
}
