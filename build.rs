use std::{env, fs, path::Path};

fn main() {
    println!("cargo:rerun-if-changed=assets");
    let racine = env::var("CARGO_MANIFEST_DIR").unwrap();
    let pack = fs::read_dir(Path::new(&racine).join("assets"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|f| f.path())
        .find(|p| {
            let nom = p.file_name().unwrap().to_string_lossy().to_lowercase();
            nom.starts_with("vbcable_driver_pack") && nom.ends_with(".zip")
        });
    let code = match pack {
        Some(p) => format!("Some(include_bytes!({:?}))", p.to_str().unwrap()),
        None => {
            println!("cargo:warning=VB-CABLE absent du dossier assets, il ne sera pas inclus");
            "None".into()
        }
    };
    let sortie = Path::new(&env::var("OUT_DIR").unwrap()).join("pack.rs");
    fs::write(sortie, format!("const PACK: Option<&[u8]> = {code};")).unwrap();

    if env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows") {
        let mut ressources = winresource::WindowsResource::new();
        ressources.set_icon("assets/icone.ico");
        ressources.set("ProductName", "Mixeur");
        ressources.set("FileDescription", "Mixeur");
        if let Err(e) = ressources.compile() {
            println!("cargo:warning=Icône non intégrée : {e}");
        }
    }
}
