use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Result, ensure};
use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};
use serde::{Deserialize, Serialize};

use crate::dsp::{Reglages, Voix, db};

const N: usize = 1024;
const PAS: usize = N / 4;
const BANDES: usize = N / 2 + 1;
const EXCES: f32 = 3.0;
const MEMOIRE: f32 = 0.97;
const PLANCHER: f32 = 0.01;
const VIDE: Complex<f32> = Complex { re: 0.0, im: 0.0 };

pub type Spectre = [f32; BANDES];

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Empreinte {
    pub micro: String,
    pub fs: u32,
    pub puissances: Vec<f32>,
}

impl Empreinte {
    pub fn pour(&self, micro: &str, fs: u32) -> Option<Spectre> {
        let correspond = self.micro == micro && self.fs == fs;
        let valide = self.puissances.iter().all(|p| p.is_finite() && *p >= 0.0);
        (correspond && valide)
            .then(|| self.puissances.as_slice().try_into().ok())
            .flatten()
    }
}

fn fenetre<const T: usize>() -> [f32; T] {
    std::array::from_fn(|i| (std::f32::consts::PI * i as f32 / T as f32).sin())
}

pub struct Nettoyeur {
    aller: Arc<dyn Fft<f32>>,
    retour: Arc<dyn Fft<f32>>,
    travail: Vec<Complex<f32>>,
    fenetre: [f32; N],
    trame: [Complex<f32>; N],
    entree: [f32; N],
    cumul: [f32; N],
    nouveau: [f32; PAS],
    sortie: [f32; PAS],
    position: usize,
    bruit: Option<Spectre>,
    propre: Spectre,
}

impl Nettoyeur {
    pub fn new() -> Self {
        let mut plan = FftPlanner::new();
        let aller = plan.plan_fft_forward(N);
        let retour = plan.plan_fft_inverse(N);
        let taille = aller
            .get_inplace_scratch_len()
            .max(retour.get_inplace_scratch_len());
        Self {
            aller,
            retour,
            travail: vec![VIDE; taille],
            fenetre: fenetre(),
            trame: [VIDE; N],
            entree: [0.0; N],
            cumul: [0.0; N],
            nouveau: [0.0; PAS],
            sortie: [0.0; PAS],
            position: 0,
            bruit: None,
            propre: [0.0; BANDES],
        }
    }

    pub fn apprendre(&mut self, bruit: Spectre) {
        self.bruit = Some(bruit);
    }

    pub fn pret(&self) -> bool {
        self.bruit.is_some()
    }

    pub fn traiter(&mut self, x: f32) -> f32 {
        let y = self.sortie[self.position];
        self.nouveau[self.position] = x;
        self.position += 1;
        if self.position == PAS {
            self.position = 0;
            self.traiter_trame();
        }
        y
    }

    fn traiter_trame(&mut self) {
        self.entree.copy_within(PAS.., 0);
        self.entree[N - PAS..].copy_from_slice(&self.nouveau);
        for ((t, x), f) in self.trame.iter_mut().zip(&self.entree).zip(&self.fenetre) {
            *t = Complex::new(x * f, 0.0);
        }
        self.aller
            .process_with_scratch(&mut self.trame, &mut self.travail);

        if let Some(bruit) = &self.bruit {
            for (k, moyenne) in bruit.iter().enumerate() {
                let puissance = self.trame[k].norm_sqr();
                let reference = moyenne * EXCES + 1e-12;
                let apres = puissance / reference;
                let avant =
                    MEMOIRE * self.propre[k] / reference + (1.0 - MEMOIRE) * (apres - 1.0).max(0.0);
                let gain = (avant / (1.0 + avant)).max(PLANCHER);
                self.propre[k] = gain * gain * puissance;
                self.trame[k] *= gain;
                if k > 0 && k < N / 2 {
                    self.trame[N - k] *= gain;
                }
            }
        }

        self.retour
            .process_with_scratch(&mut self.trame, &mut self.travail);
        for ((c, t), f) in self.cumul.iter_mut().zip(&self.trame).zip(&self.fenetre) {
            *c += t.re * f / (2 * N) as f32;
        }
        self.sortie.copy_from_slice(&self.cumul[..PAS]);
        self.cumul.copy_within(PAS.., 0);
        self.cumul[N - PAS..].fill(0.0);
    }
}

fn spectre_moyen<const T: usize>(son: &[f32]) -> Vec<f32> {
    let fft = FftPlanner::new().plan_fft_forward(T);
    let fenetre = fenetre::<T>();
    let mut somme = vec![0.0; T / 2 + 1];
    let mut nombre = 0;
    for bloc in son.windows(T).step_by(T / 4) {
        let mut trame: Vec<_> = bloc
            .iter()
            .zip(&fenetre)
            .map(|(x, f)| Complex::new(x * f, 0.0))
            .collect();
        fft.process(&mut trame);
        for (s, c) in somme.iter_mut().zip(&trame) {
            *s += c.norm_sqr();
        }
        nombre += 1;
    }
    for s in &mut somme {
        *s /= nombre.max(1) as f32;
    }
    somme
}

pub struct Analyse {
    pub spectre: Spectre,
    pub niveau: f32,
    pub reste: f32,
    pub genre: &'static str,
    pub conseil: &'static str,
}

pub fn analyser(son: &[f32], fs: f32, r: Reglages) -> Result<Analyse> {
    ensure!(
        son.len() >= (fs * 3.0) as usize,
        "Le micro n'a pas envoyé assez de son. Recommence."
    );
    let mut niveaux: Vec<f32> = son
        .chunks_exact((fs * 0.1) as usize)
        .map(|b| db((b.iter().map(|x| x * x).sum::<f32>() / b.len() as f32).sqrt()))
        .collect();
    niveaux.sort_by(f32::total_cmp);
    let niveau = niveaux[niveaux.len() / 2];
    ensure!(
        niveau > -110.0,
        "Je n'entends aucun bruit : vérifie que le micro n'est pas coupé."
    );
    ensure!(
        niveaux[niveaux.len() * 95 / 100] - niveau < 10.0,
        "J'ai entendu autre chose que le bruit de fond. Recommence sans parler ni toucher au clavier."
    );

    let moyen = spectre_moyen::<N>(son);
    let spectre: Spectre = std::array::from_fn(|k| moyen[k]);

    let mut voix = Voix::new(fs, Reglages { bruit: true, ..r });
    voix.apprendre(spectre);
    let debut = (fs * 1.5) as usize;
    let mut reste = 0f32;
    for (i, x) in son.iter().enumerate() {
        voix.traiter(*x);
        if i > debut {
            reste = reste.max(voix.enveloppe());
        }
    }

    let (genre, conseil) = reconnaitre(son, fs);
    Ok(Analyse {
        spectre,
        niveau,
        reste: db(reste),
        genre,
        conseil,
    })
}

fn reconnaitre(son: &[f32], fs: f32) -> (&'static str, &'static str) {
    const T: usize = 8192;
    let largeur = fs / T as f32;
    let (mut total, mut secteur, mut aigu) = (0.0, 0.0, 0.0);
    for (k, p) in spectre_moyen::<T>(son).into_iter().enumerate() {
        let f = k as f32 * largeur;
        if f < 30.0 {
            continue;
        }
        total += p;
        if f < 1025.0 && (f - (f / 50.0).round() * 50.0).abs() <= largeur * 1.5 {
            secteur += p;
        }
        if f > 2000.0 {
            aigu += p;
        }
    }
    if secteur > total * 0.7 {
        (
            "ronflement électrique (50 Hz)",
            "Il vient souvent du port USB ou de l'alimentation : essaie un autre port, sans hub.",
        )
    } else if aigu > total * 0.4 {
        (
            "souffle",
            "Il vient souvent d'un gain trop fort : rapproche le micro et baisse son niveau dans Windows.",
        )
    } else {
        (
            "bruit grave",
            "Il vient souvent d'un ventilateur ou du bureau qui vibre : éloigne le micro du PC.",
        )
    }
}

pub fn enregistrer_wav(son: &[f32], fs: u32, dossier: &Path) -> Result<PathBuf> {
    let donnees = (son.len() * 4) as u32;
    let mut octets = Vec::with_capacity(44 + son.len() * 4);
    octets.extend(b"RIFF");
    octets.extend((36 + donnees).to_le_bytes());
    octets.extend(b"WAVEfmt ");
    octets.extend(16u32.to_le_bytes());
    octets.extend(3u16.to_le_bytes());
    octets.extend(1u16.to_le_bytes());
    octets.extend(fs.to_le_bytes());
    octets.extend((fs * 4).to_le_bytes());
    octets.extend(4u16.to_le_bytes());
    octets.extend(32u16.to_le_bytes());
    octets.extend(b"data");
    octets.extend(donnees.to_le_bytes());
    octets.extend(son.iter().flat_map(|x| x.to_le_bytes()));
    let chemin = dossier.join("bruit.wav");
    fs::write(&chemin, octets)?;
    Ok(chemin)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;

    const FS: f32 = 48000.0;

    fn hasard(n: usize, mut graine: u32) -> Vec<f32> {
        (0..n)
            .map(|_| {
                graine ^= graine << 13;
                graine ^= graine >> 17;
                graine ^= graine << 5;
                graine as f32 / u32::MAX as f32 * 2.0 - 1.0
            })
            .collect()
    }

    fn souffle(n: usize, graine: u32) -> Vec<f32> {
        hasard(n, graine).iter().map(|x| x * 0.006).collect()
    }

    fn ronflement(n: usize, graine: u32) -> Vec<f32> {
        let onde = |i: usize, f: f32| (2.0 * PI * (f * i as f32 / FS).fract()).sin();
        hasard(n, graine)
            .iter()
            .enumerate()
            .map(|(i, x)| {
                let h: f32 = [
                    (50.0, 1.0),
                    (100.0, 0.7),
                    (150.0, 0.6),
                    (250.0, 0.4),
                    (350.0, 0.3),
                ]
                .iter()
                .map(|(f, a)| a * onde(i, *f))
                .sum();
                h * 0.005 + x * 0.0005
            })
            .collect()
    }

    fn energie(son: &[f32]) -> f32 {
        10.0 * (son.iter().map(|x| x * x).sum::<f32>() / son.len() as f32).log10()
    }

    fn nettoyer(son: &[f32], bruit: Spectre) -> Vec<f32> {
        let mut n = Nettoyeur::new();
        n.apprendre(bruit);
        son.iter().map(|x| n.traiter(*x)).collect()
    }

    #[test]
    fn sans_bruit_ne_change_rien() {
        let son = souffle(48000, 5);
        let sortie = nettoyer(&son, [0.0; BANDES]);
        for (a, b) in son.iter().zip(&sortie[N..]).skip(N) {
            assert!((a - b).abs() < 1e-5);
        }
    }

    #[test]
    fn retire_le_bruit_appris_puis_silence_total() {
        for (nom, bruit) in [
            ("souffle", souffle as fn(usize, u32) -> Vec<f32>),
            ("ronflement", ronflement),
        ] {
            let appris = bruit(240000, 5);
            let a = analyser(&appris, FS, Reglages::default()).unwrap();
            let autre = bruit(240000, 77);
            let seul = nettoyer(&autre, a.spectre);
            let gain = energie(&seul[96000..]) - energie(&autre[96000..]);
            println!(
                "BRUIT {nom} : {gain:.1} dB, reste {:.1}, {}",
                a.reste, a.genre
            );
            assert!(gain < -20.0, "{nom} {gain}");
            assert!(a.genre.starts_with(nom), "{}", a.genre);

            let r = Reglages {
                bruit: true,
                gate_seuil: (a.reste + 6.0).max(-45.0),
                ..Reglages::default()
            };
            let mut voix = Voix::new(FS, r);
            voix.apprendre(a.spectre);
            let sortie: Vec<f32> = autre.iter().map(|x| voix.traiter(*x)).collect();
            assert!(energie(&sortie[144000..]) < -120.0);
        }
    }

    #[test]
    fn garde_la_voix() {
        let Some(chemin) = std::env::var_os("VOIX_TEST") else {
            return;
        };
        let voix: Vec<f32> = fs::read(chemin)
            .unwrap()
            .chunks_exact(4)
            .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]) * 0.4)
            .collect();
        for (nom, bruit) in [
            ("souffle", souffle as fn(usize, u32) -> Vec<f32>),
            ("ronflement", ronflement),
        ] {
            let b = bruit(voix.len(), 77);
            let melange: Vec<f32> = voix.iter().zip(&b).map(|(a, b)| a + b).collect();
            let spectre = analyser(&bruit(240000, 5), FS, Reglages::default())
                .unwrap()
                .spectre;
            let traite = nettoyer(&melange, spectre);
            let (sec, traite) = (&voix[..voix.len() - N], &traite[N..]);
            let ecart: Vec<f32> = sec.iter().zip(traite).map(|(a, b)| a - b).collect();
            let avant = energie(&voix) - energie(&b);
            let apres = energie(sec) - energie(&ecart);
            println!(
                "VOIX {nom} : rapport {avant:.1} -> {apres:.1} dB, niveau {:.2}",
                energie(traite) - energie(sec)
            );
            assert!((energie(traite) - energie(sec)).abs() < 1.0);
            assert!(apres > avant);
        }
    }

    #[test]
    fn refuse_un_bruit_qui_varie() {
        let mut son = souffle(240000, 5);
        for x in &mut son[100000..130000] {
            *x *= 20.0;
        }
        assert!(analyser(&son, FS, Reglages::default()).is_err());
        assert!(analyser(&[0.0; 240000], FS, Reglages::default()).is_err());
        assert!(analyser(&[], FS, Reglages::default()).is_err());
    }

    #[test]
    fn empreinte_liee_au_micro() {
        let e = Empreinte {
            micro: "a".into(),
            fs: 48000,
            puissances: vec![1.0; BANDES],
        };
        assert!(e.pour("a", 48000).is_some());
        assert!(e.pour("b", 48000).is_none());
        assert!(e.pour("a", 44100).is_none());
    }
}
