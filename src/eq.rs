use std::f64::consts::PI;

use serde::{Deserialize, Serialize};

pub const POINTS_MAX: usize = 32;
pub const FREQ_MIN: f32 = 20.0;
pub const FREQ_MAX: f32 = 20000.0;
pub const GAIN_MAX: f32 = 15.0;
pub const Q_MIN: f32 = 0.1;
pub const Q_MAX: f32 = 12.0;
const TRANCHES: usize = POINTS_MAX + 3;
const TRANSITION: f32 = 0.03;

#[derive(Clone, Copy, Default, PartialEq, Debug, Serialize, Deserialize)]
pub enum Forme {
    #[default]
    Cloche,
    PlateauGrave,
    PlateauAigu,
    CoupeGrave,
    CoupeAigu,
}

impl Forme {
    pub const TOUTES: [Self; 5] = [
        Self::Cloche,
        Self::PlateauGrave,
        Self::PlateauAigu,
        Self::CoupeGrave,
        Self::CoupeAigu,
    ];

    pub fn nom(self) -> &'static str {
        match self {
            Self::Cloche => "Cloche",
            Self::PlateauGrave => "Plateau grave",
            Self::PlateauAigu => "Plateau aigu",
            Self::CoupeGrave => "Coupe-grave",
            Self::CoupeAigu => "Coupe-aigu",
        }
    }

    pub fn est_coupe(self) -> bool {
        matches!(self, Self::CoupeGrave | Self::CoupeAigu)
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Point {
    pub actif: bool,
    pub forme: Forme,
    pub freq: f32,
    pub gain: f32,
    pub q: f32,
}

impl Default for Point {
    fn default() -> Self {
        Self {
            actif: true,
            forme: Forme::Cloche,
            freq: 1000.0,
            gain: 0.0,
            q: 0.707,
        }
    }
}

impl Point {
    pub fn viser(&mut self, contribution: f32) {
        match self.forme {
            Forme::Cloche => self.gain = contribution,
            Forme::PlateauGrave | Forme::PlateauAigu => self.gain = contribution * 2.0,
            Forme::CoupeGrave | Forme::CoupeAigu => self.q = 10f32.powf(contribution / 20.0),
        }
        self.borner();
    }

    pub fn borner(&mut self) {
        let propre = |x: f32, defaut: f32| if x.is_finite() { x } else { defaut };
        self.freq = propre(self.freq, 1000.0).clamp(FREQ_MIN, FREQ_MAX);
        self.gain = propre(self.gain, 0.0).clamp(-GAIN_MAX, GAIN_MAX);
        self.q = propre(self.q, 0.707).clamp(Q_MIN, Q_MAX);
    }
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(from = "Vec<Point>", into = "Vec<Point>")]
pub struct Points {
    points: [Point; POINTS_MAX],
    nombre: usize,
}

impl Default for Points {
    fn default() -> Self {
        Self {
            points: [Point::default(); POINTS_MAX],
            nombre: 0,
        }
    }
}

impl From<Vec<Point>> for Points {
    fn from(liste: Vec<Point>) -> Self {
        let mut points = Self::default();
        for mut p in liste {
            p.borner();
            points.ajouter(p);
        }
        points
    }
}

impl From<Points> for Vec<Point> {
    fn from(p: Points) -> Self {
        p.liste().to_vec()
    }
}

impl Points {
    pub fn liste(&self) -> &[Point] {
        &self.points[..self.nombre]
    }

    pub fn liste_mut(&mut self) -> &mut [Point] {
        &mut self.points[..self.nombre]
    }

    pub fn ajouter(&mut self, p: Point) -> Option<usize> {
        let place = self.points.get_mut(self.nombre)?;
        *place = p;
        self.nombre += 1;
        Some(self.nombre - 1)
    }

    pub fn retirer(&mut self, i: usize) {
        if i < self.nombre {
            self.points[i..self.nombre].rotate_left(1);
            self.nombre -= 1;
            self.points[self.nombre] = Point::default();
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub struct Coefs {
    b: [f64; 3],
    a: [f64; 2],
}

impl Default for Coefs {
    fn default() -> Self {
        Self {
            b: [1.0, 0.0, 0.0],
            a: [0.0, 0.0],
        }
    }
}

impl Coefs {
    pub fn new(p: &Point, fs: f32) -> Self {
        if !p.actif {
            return Self::default();
        }
        let a = 10f64.powf(p.gain as f64 / 40.0);
        let f = p.freq.min(fs * 0.49) as f64;
        let (s, c) = (2.0 * PI * f / fs as f64).sin_cos();
        let alpha = s / (2.0 * p.q as f64);
        match p.forme {
            Forme::Cloche => Self::normaliser(
                [1.0 + alpha * a, -2.0 * c, 1.0 - alpha * a],
                [1.0 + alpha / a, -2.0 * c, 1.0 - alpha / a],
            ),
            Forme::PlateauGrave => Self::plateau(a, c, alpha, 1.0),
            Forme::PlateauAigu => Self::plateau(a, -c, alpha, -1.0),
            Forme::CoupeGrave => Self::normaliser(
                [(1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0],
                [1.0 + alpha, -2.0 * c, 1.0 - alpha],
            ),
            Forme::CoupeAigu => Self::normaliser(
                [(1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0],
                [1.0 + alpha, -2.0 * c, 1.0 - alpha],
            ),
        }
    }

    fn plateau(a: f64, c: f64, alpha: f64, signe: f64) -> Self {
        let k = 2.0 * a.sqrt() * alpha;
        let (plus, moins) = (a + 1.0, a - 1.0);
        Self::normaliser(
            [
                a * (plus - moins * c + k),
                signe * 2.0 * a * (moins - plus * c),
                a * (plus - moins * c - k),
            ],
            [
                plus + moins * c + k,
                signe * -2.0 * (moins + plus * c),
                plus + moins * c - k,
            ],
        )
    }

    fn normaliser(b: [f64; 3], a: [f64; 3]) -> Self {
        Self {
            b: b.map(|x| x / a[0]),
            a: [a[1] / a[0], a[2] / a[0]],
        }
    }

    pub fn reponse(&self, freq: f32, fs: f32) -> f32 {
        let w = 2.0 * PI * freq as f64 / fs as f64;
        let module = |c0: f64, c1: f64, c2: f64| {
            let re = c0 + c1 * w.cos() + c2 * (2.0 * w).cos();
            let im = c1 * w.sin() + c2 * (2.0 * w).sin();
            re * re + im * im
        };
        let haut = module(self.b[0], self.b[1], self.b[2]);
        let bas = module(1.0, self.a[0], self.a[1]);
        (10.0 * (haut / bas).max(1e-12).log10()) as f32
    }

    fn approcher(&mut self, cible: &Self, part: f64) {
        for (x, y) in self.b.iter_mut().zip(&cible.b) {
            *x += (y - *x) * part;
        }
        for (x, y) in self.a.iter_mut().zip(&cible.a) {
            *x += (y - *x) * part;
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct Filtre {
    pub coefs: Coefs,
    z: [f64; 2],
}

impl Filtre {
    pub fn traiter(&mut self, x: f64) -> f64 {
        let Coefs { b, a } = &self.coefs;
        let y = b[0] * x + self.z[0];
        self.z[0] = b[1] * x - a[0] * y + self.z[1];
        self.z[1] = b[2] * x - a[1] * y;
        y
    }
}

pub fn ensemble(basses: f32, voix: f32, aigus: f32) -> [Point; 3] {
    let point = |forme, freq, gain, q| Point {
        actif: true,
        forme,
        freq,
        gain,
        q,
    };
    [
        point(Forme::PlateauGrave, 150.0, basses, 0.707),
        point(Forme::Cloche, 1500.0, voix, 0.8),
        point(Forme::PlateauAigu, 6000.0, aigus, 0.707),
    ]
}

pub struct Banc {
    filtres: [Filtre; TRANCHES],
    cibles: [Coefs; TRANCHES],
    utiles: usize,
    utiles_cible: usize,
    restant: u32,
    duree: u32,
}

impl Banc {
    pub fn new(fs: f32) -> Self {
        Self {
            filtres: [Filtre::default(); TRANCHES],
            cibles: [Coefs::default(); TRANCHES],
            utiles: 0,
            utiles_cible: 0,
            restant: 0,
            duree: (TRANSITION * fs) as u32,
        }
    }

    pub fn regler<'a>(&mut self, points: impl Iterator<Item = &'a Point>, fs: f32) {
        let mut cibles = [Coefs::default(); TRANCHES];
        let mut nombre = 0;
        for (cible, p) in cibles.iter_mut().zip(points) {
            *cible = Coefs::new(p, fs);
            nombre += 1;
        }
        if cibles == self.cibles && nombre == self.utiles_cible {
            return;
        }
        self.cibles = cibles;
        self.utiles_cible = nombre;
        self.utiles = self.utiles.max(nombre);
        self.restant = self.duree;
    }

    pub fn traiter(&mut self, x: f32) -> f32 {
        if self.restant > 0 {
            let part = 1.0 / self.restant as f64;
            for (f, cible) in self.filtres[..self.utiles].iter_mut().zip(&self.cibles) {
                f.coefs.approcher(cible, part);
            }
            self.restant -= 1;
            if self.restant == 0 {
                for f in &mut self.filtres[self.utiles_cible..self.utiles] {
                    *f = Filtre::default();
                }
                self.utiles = self.utiles_cible;
            }
        }
        let y = self.filtres[..self.utiles]
            .iter_mut()
            .fold(x as f64, |y, f| f.traiter(y));
        y as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FS: f32 = 48000.0;

    fn mesurer(points: &[Point], freq: f32) -> f32 {
        let mut banc = Banc::new(FS);
        banc.regler(points.iter(), FS);
        let n = 96000;
        let mut energie = 0.0;
        for i in 0..n {
            let x = (2.0 * std::f32::consts::PI * (freq * i as f32 / FS).fract()).sin() * 0.1;
            let y = banc.traiter(x);
            if i >= n / 2 {
                energie += (y as f64).powi(2);
            }
        }
        (10.0 * (energie / (n / 2) as f64 / 0.005).log10()) as f32
    }

    #[test]
    fn la_courbe_affichee_est_celle_du_son() {
        for forme in Forme::TOUTES {
            for (freq, gain, q) in [
                (35.0, 7.0, 0.707),
                (900.0, -12.0, 4.0),
                (12000.0, 15.0, 0.3),
            ] {
                let p = Point {
                    forme,
                    freq,
                    gain,
                    q,
                    ..Point::default()
                };
                for f in [30.0, 100.0, 1000.0, 9000.0] {
                    let attendu = Coefs::new(&p, FS).reponse(f, FS);
                    let mesure = mesurer(&[p], f);
                    if attendu > -50.0 {
                        assert!(
                            (attendu - mesure).abs() < 0.2,
                            "{p:?} {f} : {attendu} {mesure}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn viser_place_le_point_a_la_hauteur_voulue() {
        for forme in Forme::TOUTES {
            for db in [-7.0, 0.0, 6.0] {
                let mut p = Point {
                    forme,
                    freq: 800.0,
                    ..Point::default()
                };
                p.viser(db);
                assert!((Coefs::new(&p, FS).reponse(800.0, FS) - db).abs() < 0.05);
            }
        }
    }

    #[test]
    fn bouger_ajouter_retirer_sans_clic() {
        let mut points = Points::default();
        let mut banc = Banc::new(FS);
        let mut graine = 9u32;
        let mut hasard = |max: usize| {
            graine = graine.wrapping_mul(1664525).wrapping_add(1013904223);
            (graine >> 8) as usize % max
        };
        let (mut p1, mut p2, mut saut) = (0f32, 0f32, 0f32);
        for i in 0..480000 {
            if i % 800 == 0 {
                match hasard(3) {
                    0 => {
                        points.ajouter(Point {
                            freq: 100.0 + hasard(8000) as f32,
                            gain: hasard(12) as f32 - 6.0,
                            ..Point::default()
                        });
                    }
                    1 if points.liste().len() > 4 => points.retirer(hasard(4)),
                    _ => {
                        if let Some(p) = points.liste_mut().first_mut() {
                            p.gain = hasard(24) as f32 - 12.0;
                        }
                    }
                }
                if points.liste().len() > 8 {
                    points.retirer(0);
                }
                banc.regler(points.liste().iter(), FS);
            }
            let x = (2.0 * std::f32::consts::PI * (i % 240) as f32 / 240.0).sin() * 0.05;
            let y = banc.traiter(x);
            assert!(y.is_finite() && y.abs() < 3.0);
            saut = saut.max((y - 2.0 * p1 + p2).abs() / 0.05);
            (p2, p1) = (p1, y);
        }
        println!("saut {saut}");
        assert!(saut < 0.6, "{saut}");
    }

    #[test]
    fn trente_deux_points_et_json() {
        let mut points = Points::default();
        for i in 0..40 {
            let p = Point {
                freq: 50.0 + i as f32 * 100.0,
                ..Point::default()
            };
            assert_eq!(points.ajouter(p).is_some(), i < POINTS_MAX);
        }
        points.retirer(3);
        assert_eq!(points.liste().len(), POINTS_MAX - 1);
        assert_eq!(points.liste()[3].freq, 450.0);
        let texte = serde_json::to_string(&points).unwrap();
        assert!(serde_json::from_str::<Points>(&texte).unwrap() == points);
    }
}
