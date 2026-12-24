use rtrb::Consumer;

const MARGE: f32 = 0.02;
const CORRECTION_MAX: f32 = 0.003;
const FONDU: f32 = 0.003;

pub struct Pont {
    lire: Consumer<f32>,
    fs: f32,
    points: [f32; 4],
    phase: f32,
    actif: bool,
    moyenne: f32,
    correction: f32,
    gain: f32,
}

impl Pont {
    pub fn new(lire: Consumer<f32>, fs: u32) -> Self {
        Self {
            lire,
            fs: fs as f32,
            points: [0.0; 4],
            phase: 0.0,
            actif: false,
            moyenne: 0.0,
            correction: 0.0,
            gain: 0.0,
        }
    }

    pub fn preparer(&mut self, demande: usize) -> bool {
        let cible = demande as f32 + MARGE * self.fs;
        let disponible = self.lire.slots() as f32;
        let coupure = self.actif && disponible < demande as f32 * (1.0 + CORRECTION_MAX) + 4.0;
        if coupure {
            self.actif = false;
        }
        if !self.actif && !coupure && disponible >= cible {
            self.actif = true;
            self.moyenne = disponible;
            self.correction = 0.0;
        }
        if self.actif {
            if disponible > cible + 0.08 * self.fs {
                for _ in 0..(disponible - cible) as usize {
                    let _ = self.lire.pop();
                }
                self.moyenne = cible;
            }
            let lissage = (demande as f32 / self.fs).min(1.0);
            self.moyenne += (disponible.min(cible * 4.0) - self.moyenne) * lissage;
            let ecart = (self.moyenne - cible) / (MARGE * self.fs);
            self.correction = (ecart * 0.003).clamp(-CORRECTION_MAX, CORRECTION_MAX);
        }
        coupure
    }

    pub fn suivant(&mut self) -> f32 {
        let cible = if self.actif { 1.0 } else { 0.0 };
        let pas = 1.0 / (FONDU * self.fs);
        self.gain += (cible - self.gain).clamp(-pas, pas);
        if !self.actif && self.gain == 0.0 {
            return 0.0;
        }

        self.phase += 1.0 + self.correction;
        while self.phase >= 1.0 {
            let Ok(x) = self.lire.pop() else {
                self.phase = self.phase.fract();
                break;
            };
            self.phase -= 1.0;
            self.points = [self.points[1], self.points[2], self.points[3], x];
        }
        let [a, b, c, d] = self.points;
        let t = self.phase;
        let c1 = 0.5 * (c - a);
        let c2 = a - 2.5 * b + 2.0 * c - 0.5 * d;
        let c3 = 0.5 * (d - a) + 1.5 * (b - c);
        (((c3 * t + c2) * t + c1) * t + b) * self.gain
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rtrb::RingBuffer;
    use std::f32::consts::PI;

    fn simuler(derive: f64, retard_ms: f64) -> (usize, f32) {
        let fs = 48000.0;
        let (mut ecrire, lire) = RingBuffer::new(24000);
        let mut pont = Pont::new(lire, 48000);
        let mut graine = 7u32;
        let mut hasard = || {
            graine = graine.wrapping_mul(1664525).wrapping_add(1013904223);
            graine as f64 / u32::MAX as f64 * retard_ms
        };
        let (mut coupures, mut saut, mut n) = (0, 0f32, 0u64);
        let (mut p1, mut p2) = (0f32, 0f32);
        let mut prochain = hasard();
        for bloc in 0..30000u64 {
            let maintenant = bloc as f64 * 10.0 + 5.0 + hasard();
            while prochain <= maintenant {
                for _ in 0..480 {
                    let x = (2.0 * PI * 200.0 * (n % 48000) as f32 / fs).sin() * 0.5;
                    let _ = ecrire.push(x);
                    n += 1;
                }
                prochain = (n / 480) as f64 * 10.0 * (1.0 + derive) + hasard();
            }
            let coupure = pont.preparer(480);
            if bloc > 20 {
                coupures += coupure as usize;
            }
            for _ in 0..480 {
                let y = pont.suivant();
                if bloc > 20 {
                    saut = saut.max((y - 2.0 * p1 + p2).abs());
                }
                (p2, p1) = (p1, y);
            }
        }
        (coupures, saut)
    }

    #[test]
    fn aucun_trou_malgre_les_retards_et_les_horloges() {
        for derive in [-3e-4, 0.0, 3e-4] {
            for retard in [0.0, 3.0, 8.0] {
                let (coupures, saut) = simuler(derive, retard);
                assert_eq!(coupures, 0, "{derive} {retard}");
                assert!(saut < 0.0005, "{derive} {retard} : {saut}");
            }
        }
    }
}
