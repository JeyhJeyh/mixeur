use std::env;
use std::fs;
use std::path::PathBuf;

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::bruit::Empreinte;
use crate::dsp::Reglages;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub micro: Option<String>,
    pub reglages: Reglages,
    pub empreinte: Option<Empreinte>,
    pub rester_actif: bool,
    pub prevenu: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            micro: None,
            reglages: Reglages::default(),
            empreinte: None,
            rester_actif: true,
            prevenu: false,
        }
    }
}

impl Config {
    pub fn charger() -> Self {
        let dossier = dossier();
        match fs::read_to_string(dossier.join("config.json")) {
            Ok(texte) => serde_json::from_str(&texte).unwrap_or_default(),
            Err(_) => Self {
                micro: fs::read_to_string(dossier.join("micro.txt")).ok(),
                ..Self::default()
            },
        }
    }

    pub fn enregistrer(&self) -> Result<()> {
        let dossier = dossier();
        fs::create_dir_all(&dossier)?;
        let provisoire = dossier.join("config.tmp");
        fs::write(&provisoire, serde_json::to_string_pretty(self)?)?;
        fs::rename(provisoire, dossier.join("config.json"))?;
        Ok(())
    }
}

fn dossier() -> PathBuf {
    env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(env::temp_dir)
        .join("mixeur")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aller_retour_json() {
        let mut c = Config {
            micro: Some("wasapi:abc".into()),
            ..Config::default()
        };
        c.reglages.aigu = 3.5;
        let texte = serde_json::to_string(&c).unwrap();
        assert!(serde_json::from_str::<Config>(&texte).unwrap() == c);
    }

    #[test]
    fn champs_manquants_par_defaut() {
        let c: Config = serde_json::from_str(r#"{"reglages":{"gate_seuil":-30}}"#).unwrap();
        assert_eq!(c.reglages.gate_seuil, -30.0);
        assert_eq!(c.reglages.comp_ratio, Reglages::default().comp_ratio);
    }
}
