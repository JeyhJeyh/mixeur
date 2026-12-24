use nnnoiseless::DenoiseState;

const BLOC: usize = DenoiseState::FRAME_SIZE;
const ECHELLE: f32 = 32768.0;
pub const FREQUENCE: f32 = 48000.0;

pub struct Debruiteur {
    etat: Box<DenoiseState<'static>>,
    entree: [f32; BLOC],
    precedent: [f32; BLOC],
    sortie: [f32; BLOC],
    position: usize,
}

impl Debruiteur {
    pub fn new() -> Self {
        Self {
            etat: DenoiseState::new(),
            entree: [0.0; BLOC],
            precedent: [0.0; BLOC],
            sortie: [0.0; BLOC],
            position: 0,
        }
    }

    pub fn traiter(&mut self, x: f32, force: f32) -> f32 {
        let y = self.sortie[self.position];
        self.entree[self.position] = x * ECHELLE;
        self.position += 1;
        if self.position == BLOC {
            self.position = 0;
            self.etat.process_frame(&mut self.sortie, &self.entree);
            for (s, p) in self.sortie.iter_mut().zip(&self.precedent) {
                *s = (*s * force + p * (1.0 - force)) / ECHELLE;
            }
            self.precedent = self.entree;
        }
        y
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn voix() -> Option<Vec<f32>> {
        let octets = std::fs::read(std::env::var_os("VOIX_TEST")?).ok()?;
        Some(
            octets
                .chunks_exact(4)
                .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]) * 0.2)
                .collect(),
        )
    }

    fn souffle(n: usize) -> Vec<f32> {
        let mut graine = 3u32;
        let mut y = 0.0;
        (0..n)
            .map(|_| {
                graine = graine.wrapping_mul(1664525).wrapping_add(1013904223);
                y += 0.1 * ((graine as f32 / u32::MAX as f32 - 0.5) * 0.04 - y);
                y
            })
            .collect()
    }

    fn passer(son: &[f32], force: f32) -> Vec<f32> {
        let mut d = Debruiteur::new();
        son.iter().map(|x| d.traiter(*x, force)).collect()
    }

    fn energie(son: &[f32]) -> f32 {
        10.0 * (son.iter().map(|x| x * x).sum::<f32>() / son.len() as f32).log10()
    }

    #[test]
    fn enleve_le_souffle() {
        let bruit = souffle(192000);
        let sortie = passer(&bruit, 1.0);
        let gain = energie(&sortie[96000..]) - energie(&bruit[96000..]);
        println!("souffle : {gain} dB");
        assert!(gain < -25.0, "{gain}");
    }

    #[test]
    fn garde_la_voix_alignee() {
        let Some(voix) = voix() else { return };
        let bruit = souffle(voix.len());
        let melange: Vec<f32> = voix.iter().zip(&bruit).map(|(a, b)| a + b).collect();
        let sec = passer(&voix, 0.0);
        let traite = passer(&melange, 1.0);
        let produit: f32 = sec.iter().zip(&traite).map(|(a, b)| a * b).sum();
        let norme = |s: &[f32]| s.iter().map(|x| x * x).sum::<f32>().sqrt();
        let correlation = produit / (norme(&sec) * norme(&traite));
        let ecart = energie(&traite) - energie(&sec);
        println!("correlation {correlation}, niveau {ecart} dB");
        assert!(correlation > 0.95 && ecart.abs() < 1.5);
    }

    #[test]
    fn assez_rapide() {
        let bruit = souffle(480000);
        let debut = std::time::Instant::now();
        passer(&bruit, 1.0);
        println!("10 s traitées en {:?}", debut.elapsed());
        assert!(debut.elapsed().as_secs_f32() < 5.0);
    }
}
