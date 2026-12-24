use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

use anyhow::{Context, Result, ensure};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, Device, Stream, StreamConfig};
use rtrb::{Consumer, Producer, RingBuffer};

use crate::bruit::{Empreinte, Spectre};
use crate::calibration::MESURES_PAR_SECONDE;
use crate::debruit::FREQUENCE;
use crate::dsp::{Reglages, Voix, db};
use crate::pont::Pont;

#[derive(Default)]
struct Mesures {
    entree: AtomicU32,
    sortie: AtomicU32,
    reduction: AtomicU32,
    gate_ouvert: AtomicBool,
    perdu: AtomicBool,
    coupures: AtomicU32,
}

pub struct Niveaux {
    pub entree: f32,
    pub sortie: f32,
    pub reduction: f32,
    pub gate_ouvert: bool,
    pub coupures: u32,
}

pub struct Moteur {
    reglages: Producer<Reglages>,
    en_attente: Option<Reglages>,
    historique: Consumer<f32>,
    brut: Consumer<f32>,
    empreintes: Producer<Spectre>,
    fs: u32,
    mesures: Arc<Mesures>,
    _flux: Vec<Stream>,
}

impl Moteur {
    pub fn demarrer(
        micro: &Peripherique,
        ecoute: bool,
        r: Reglages,
        empreinte: Option<&Empreinte>,
    ) -> Result<Self> {
        let id = &micro.id;
        let micro = &micro.device;
        let mut sorties = vec![cable()?.context("CABLE Input introuvable")?];
        if ecoute {
            sorties.push(casque()?);
        }

        let config: StreamConfig = micro.default_input_config()?.config();
        let fs = config.sample_rate;
        let canaux = config.channels as usize;

        let mesures = Arc::new(Mesures::default());
        let (reglages, mut recus) = RingBuffer::<Reglages>::new(64);
        let (mut noter, historique) = RingBuffer::<f32>::new(1024);
        let (mut capter, brut) = RingBuffer::<f32>::new(fs as usize);
        let (empreintes, mut nouvelles) = RingBuffer::<Spectre>::new(2);
        let mut flux = Vec::new();
        let mut envois = Vec::new();
        for sortie in &sorties {
            let (ecrire, lire) = RingBuffer::<f32>::new(fs as usize / 2);
            flux.push(ouvrir_sortie(
                sortie,
                fs,
                Pont::new(lire, fs),
                mesures.clone(),
            )?);
            envois.push(ecrire);
        }

        let mut voix = Voix::new(fs as f32, r);
        if let Some(bruit) = empreinte.and_then(|e| e.pour(id, fs)) {
            voix.apprendre(bruit);
        }
        let periode = fs / MESURES_PAR_SECONDE;
        let (mut compte, mut crete) = (0, 0f32);
        let m = mesures.clone();
        let erreur = mesures.clone();
        let entree = micro.build_input_stream(
            config,
            move |data: &[f32], _| {
                while let Ok(r) = recus.pop() {
                    voix.regler(r);
                }
                while let Ok(bruit) = nouvelles.pop() {
                    voix.apprendre(bruit);
                }
                let (mut max_entree, mut max_sortie) = (0f32, 0f32);
                for trame in data.chunks_exact(canaux) {
                    let x = trame.iter().sum::<f32>() / canaux as f32;
                    let _ = capter.push(x);
                    let y = voix.traiter(x);
                    crete = crete.max(voix.enveloppe());
                    compte += 1;
                    if compte >= periode {
                        let _ = noter.push(db(crete));
                        (compte, crete) = (0, 0.0);
                    }
                    max_entree = max_entree.max(x.abs());
                    max_sortie = max_sortie.max(y.abs());
                    for envoi in &mut envois {
                        let _ = envoi.push(y);
                    }
                }
                monter(&m.entree, max_entree);
                monter(&m.sortie, max_sortie);
                m.reduction.store(voix.reduction().to_bits(), Relaxed);
                m.gate_ouvert.store(voix.gate_ouvert(), Relaxed);
            },
            move |e| signaler(&erreur, e),
            None,
        )?;

        for sortie in &flux {
            sortie.play()?;
        }
        entree.play()?;
        flux.push(entree);

        Ok(Self {
            reglages,
            en_attente: None,
            historique,
            brut,
            empreintes,
            fs,
            mesures,
            _flux: flux,
        })
    }

    pub fn regler(&mut self, r: Reglages) {
        self.en_attente = Some(r);
    }

    pub fn actualiser(&mut self) -> Niveaux {
        if let Some(r) = self.en_attente.take()
            && self.reglages.push(r).is_err()
        {
            self.en_attente = Some(r);
        }
        let m = &self.mesures;
        Niveaux {
            entree: db(f32::from_bits(m.entree.swap(0, Relaxed))),
            sortie: db(f32::from_bits(m.sortie.swap(0, Relaxed))),
            reduction: f32::from_bits(m.reduction.load(Relaxed)),
            gate_ouvert: m.gate_ouvert.load(Relaxed),
            coupures: m.coupures.load(Relaxed),
        }
    }

    pub fn historique(&mut self) -> Vec<f32> {
        std::iter::from_fn(|| self.historique.pop().ok()).collect()
    }

    pub fn brut(&mut self) -> Vec<f32> {
        std::iter::from_fn(|| self.brut.pop().ok()).collect()
    }

    pub fn apprendre(&mut self, bruit: Spectre) {
        let _ = self.empreintes.push(bruit);
    }

    pub fn frequence(&self) -> f32 {
        self.fs as f32
    }

    pub fn debruit_possible(&self) -> bool {
        self.fs as f32 == FREQUENCE
    }

    pub fn perdu(&self) -> bool {
        self.mesures.perdu.load(Relaxed)
    }
}

fn monter(valeur: &AtomicU32, x: f32) {
    valeur.fetch_max(x.to_bits(), Relaxed);
}

fn signaler(mesures: &Mesures, e: cpal::Error) {
    use cpal::ErrorKind::{DeviceNotAvailable, StreamInvalidated};
    if matches!(e.kind(), DeviceNotAvailable | StreamInvalidated) {
        mesures.perdu.store(true, Relaxed);
    }
}

fn ouvrir_sortie(
    device: &Device,
    fs: u32,
    mut pont: Pont,
    mesures: Arc<Mesures>,
) -> Result<Stream> {
    let compteur = mesures.clone();
    Ok(device.build_output_stream(
        StreamConfig {
            channels: 2,
            sample_rate: fs,
            buffer_size: BufferSize::Default,
        },
        move |data: &mut [f32], _| {
            if pont.preparer(data.len() / 2) {
                compteur.coupures.fetch_add(1, Relaxed);
            }
            for trame in data.chunks_exact_mut(2) {
                trame.fill(pont.suivant());
            }
        },
        move |e| signaler(&mesures, e),
        None,
    )?)
}

#[derive(Clone)]
pub struct Peripherique {
    pub id: String,
    pub nom: String,
    device: Device,
}

fn decrire(device: Device) -> Option<Peripherique> {
    Some(Peripherique {
        id: device.id().ok()?.to_string(),
        nom: device.description().ok()?.name().to_string(),
        device,
    })
}

fn est_virtuel(nom: &str) -> bool {
    nom.contains("CABLE") || nom.contains("Sonar")
}

pub fn micros() -> Result<Vec<Peripherique>> {
    let host = cpal::default_host();
    let defaut = host.default_input_device().and_then(decrire);
    let mut liste: Vec<_> = host
        .input_devices()?
        .filter_map(decrire)
        .filter(|p| !est_virtuel(&p.nom))
        .collect();
    liste.sort_by_key(|p| defaut.as_ref().is_none_or(|d| d.nom != p.nom));
    Ok(liste)
}

pub fn cable_present() -> bool {
    cable().is_ok_and(|c| c.is_some())
}

fn cable() -> Result<Option<Device>> {
    Ok(cpal::default_host()
        .output_devices()?
        .filter_map(decrire)
        .find(|p| p.nom.contains("CABLE Input"))
        .map(|p| p.device))
}

fn casque() -> Result<Device> {
    let sortie = cpal::default_host()
        .default_output_device()
        .and_then(decrire)
        .context("Aucune sortie audio")?;
    ensure!(
        !sortie.nom.contains("CABLE"),
        "La sortie par défaut de Windows est le câble virtuel : choisis ton casque dans les paramètres Son"
    );
    Ok(sortie.device)
}
