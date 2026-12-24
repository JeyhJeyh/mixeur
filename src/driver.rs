use std::env;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, ensure};
use zip::ZipArchive;

include!(concat!(env!("OUT_DIR"), "/pack.rs"));

const SETUP: &str = "VBCABLE_Setup_x64.exe";

pub fn inclus() -> bool {
    PACK.is_some()
}

pub fn installer() -> Result<()> {
    let pack = PACK.context("VB-CABLE n'est pas inclus dans cette version")?;
    let dossier = env::temp_dir().join(format!("mixeur-vbcable-{}", std::process::id()));
    let resultat = extraire(pack, &dossier).and_then(|setup| lancer(&setup));
    let _ = fs::remove_dir_all(&dossier);
    resultat
}

fn extraire(pack: &[u8], dossier: &Path) -> Result<PathBuf> {
    fs::create_dir(dossier)?;
    ZipArchive::new(Cursor::new(pack))?.extract(dossier)?;
    let setup = dossier.join(SETUP);
    ensure!(setup.is_file(), "{SETUP} introuvable dans le pack");
    Ok(setup)
}

fn lancer(setup: &Path) -> Result<()> {
    let chemin = setup.to_string_lossy().replace('\'', "''");
    let script = format!(
        "$ErrorActionPreference='Stop'; Start-Process -FilePath '{chemin}' -Verb RunAs -Wait"
    );
    let mut commande = Command::new("powershell");
    commande.args(["-NoProfile", "-Command", &script]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        commande.creation_flags(CREATE_NO_WINDOW);
    }
    let statut = commande.status()?;
    ensure!(statut.success(), "Installation refusée ou interrompue");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::{ZipWriter, write::SimpleFileOptions};

    fn pack(nom: &str) -> Vec<u8> {
        let mut z = ZipWriter::new(Cursor::new(Vec::new()));
        z.start_file(nom, SimpleFileOptions::default()).unwrap();
        z.write_all(b"test").unwrap();
        z.finish().unwrap().into_inner()
    }

    #[test]
    fn extrait_le_setup() {
        let d = env::temp_dir().join(format!("mixeur-test-ok-{}", std::process::id()));
        let setup = extraire(&pack(SETUP), &d).unwrap();
        assert_eq!(fs::read(setup).unwrap(), b"test");
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn refuse_un_pack_sans_setup() {
        let d = env::temp_dir().join(format!("mixeur-test-ko-{}", std::process::id()));
        assert!(extraire(&pack("autre.txt"), &d).is_err());
        fs::remove_dir_all(d).unwrap();
    }
}
