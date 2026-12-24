use std::collections::HashMap;
use std::ptr::null;
use std::time::{Duration, Instant};

use anyhow::Result;
use cpal::traits::{DeviceTrait, HostTrait};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioMeterInformation};
use windows::Win32::Media::Audio::{
    AudioSessionStateExpired, IAudioSessionControl2, IAudioSessionManager2, IMMDevice,
    IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, eConsole, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::core::{HSTRING, Interface};

const RAFRAICHIR: Duration = Duration::from_secs(1);

#[derive(Clone, Default)]
pub struct Canal {
    pub nom: String,
    pub volume: f32,
    pub muet: bool,
    pub niveau: f32,
}

struct Session {
    volume: ISimpleAudioVolume,
    mesure: IAudioMeterInformation,
}

struct Sortie {
    id: String,
    volume: IAudioEndpointVolume,
    mesure: IAudioMeterInformation,
    gestion: IAudioSessionManager2,
    apps: Vec<(String, Vec<Session>)>,
}

pub struct Son {
    enumerateur: IMMDeviceEnumerator,
    pub sorties: Vec<(String, String)>,
    pub choix: Option<String>,
    sortie: Option<Sortie>,
    prochain: Instant,
}

impl Son {
    pub fn new() -> Result<Self> {
        let enumerateur = unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?
        };
        let mut son = Self {
            enumerateur,
            sorties: Vec::new(),
            choix: None,
            sortie: None,
            prochain: Instant::now(),
        };
        son.lister()?;
        Ok(son)
    }

    pub fn lister(&mut self) -> Result<()> {
        self.sorties = cpal::default_host()
            .output_devices()?
            .filter_map(|d| {
                let id = d.id().ok()?.id().to_string();
                Some((id, d.description().ok()?.name().to_string()))
            })
            .collect();
        self.prochain = Instant::now();
        Ok(())
    }

    pub fn choisir(&mut self, id: Option<String>) {
        self.choix = id;
        self.prochain = Instant::now();
    }

    pub fn nom_sortie(&self) -> &str {
        self.sortie
            .as_ref()
            .and_then(|s| self.sorties.iter().find(|(id, _)| *id == s.id))
            .map_or("Aucune sortie", |(_, nom)| nom)
    }

    pub fn lire(&mut self) -> Result<(Canal, Vec<Canal>)> {
        if Instant::now() >= self.prochain {
            self.prochain = Instant::now() + RAFRAICHIR;
            if let Err(e) = self.rafraichir() {
                self.sortie = None;
                return Err(e);
            }
        }
        let Some(sortie) = &self.sortie else {
            anyhow::bail!("Aucune sortie audio");
        };
        let general = unsafe {
            Canal {
                nom: "Volume général".into(),
                volume: sortie.volume.GetMasterVolumeLevelScalar()?,
                muet: sortie.volume.GetMute()?.as_bool(),
                niveau: sortie.mesure.GetPeakValue()?,
            }
        };
        let apps = sortie
            .apps
            .iter()
            .filter_map(|(nom, sessions)| lire_app(nom, sessions).ok())
            .collect();
        Ok((general, apps))
    }

    pub fn regler_general(&self, canal: &Canal) -> Result<()> {
        if let Some(sortie) = &self.sortie {
            unsafe {
                sortie
                    .volume
                    .SetMasterVolumeLevelScalar(canal.volume, null())?;
                sortie.volume.SetMute(canal.muet, null())?;
            }
        }
        Ok(())
    }

    pub fn regler_app(&self, canal: &Canal) -> Result<()> {
        let apps = self.sortie.iter().flat_map(|s| &s.apps);
        for (_, sessions) in apps.filter(|(nom, _)| *nom == canal.nom) {
            for session in sessions {
                unsafe {
                    session.volume.SetMasterVolume(canal.volume, null())?;
                    session.volume.SetMute(canal.muet, null())?;
                }
            }
        }
        Ok(())
    }

    fn rafraichir(&mut self) -> Result<()> {
        let device = unsafe {
            match &self.choix {
                Some(id) => self.enumerateur.GetDevice(&HSTRING::from(id.as_str()))?,
                None => self
                    .enumerateur
                    .GetDefaultAudioEndpoint(eRender, eConsole)?,
            }
        };
        let id = identifiant(&device)?;
        if self.sortie.as_ref().is_none_or(|s| s.id != id) {
            self.sortie = Some(unsafe {
                Sortie {
                    id,
                    volume: device.Activate(CLSCTX_ALL, None)?,
                    mesure: device.Activate(CLSCTX_ALL, None)?,
                    gestion: device.Activate(CLSCTX_ALL, None)?,
                    apps: Vec::new(),
                }
            });
        }
        if let Some(sortie) = &mut self.sortie {
            sortie.apps = lister_apps(&sortie.gestion)?;
        }
        Ok(())
    }
}

fn identifiant(device: &IMMDevice) -> Result<String> {
    unsafe {
        let brut = device.GetId()?;
        let id = brut.to_string();
        CoTaskMemFree(Some(brut.0 as *const _));
        Ok(id?)
    }
}

fn lire_app(nom: &str, sessions: &[Session]) -> Result<Canal> {
    let mut canal = Canal {
        nom: nom.into(),
        muet: true,
        ..Canal::default()
    };
    for session in sessions {
        unsafe {
            canal.volume = canal.volume.max(session.volume.GetMasterVolume()?);
            canal.muet &= session.volume.GetMute()?.as_bool();
            canal.niveau = canal.niveau.max(session.mesure.GetPeakValue()?);
        }
    }
    Ok(canal)
}

fn lister_apps(gestion: &IAudioSessionManager2) -> Result<Vec<(String, Vec<Session>)>> {
    let noms = processus()?;
    let mut apps: Vec<(String, Vec<Session>)> = Vec::new();
    unsafe {
        let liste = gestion.GetSessionEnumerator()?;
        for i in 0..liste.GetCount()? {
            let controle: IAudioSessionControl2 = liste.GetSession(i)?.cast()?;
            if controle.GetState()? == AudioSessionStateExpired {
                continue;
            }
            let pid = controle.GetProcessId().unwrap_or(0);
            if pid == std::process::id() {
                continue;
            }
            let nom = match pid {
                0 => "Sons système".to_string(),
                _ => match noms.get(&pid) {
                    Some(nom) => nom.clone(),
                    None => continue,
                },
            };
            let session = Session {
                volume: controle.cast()?,
                mesure: controle.cast()?,
            };
            match apps.iter_mut().find(|(n, _)| *n == nom) {
                Some((_, sessions)) => sessions.push(session),
                None => apps.push((nom, vec![session])),
            }
        }
    }
    apps.sort_by_key(|(nom, _)| nom.to_lowercase());
    Ok(apps)
}

fn processus() -> Result<HashMap<u32, String>> {
    let mut noms = HashMap::new();
    unsafe {
        let capture = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?;
        let mut p = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut suite = Process32FirstW(capture, &mut p);
        while suite.is_ok() {
            let fin = p.szExeFile.iter().position(|&c| c == 0).unwrap_or(0);
            let nom = String::from_utf16_lossy(&p.szExeFile[..fin]);
            noms.insert(p.th32ProcessID, joli(&nom));
            suite = Process32NextW(capture, &mut p);
        }
        CloseHandle(capture)?;
    }
    Ok(noms)
}

fn joli(exe: &str) -> String {
    let nom = exe.strip_suffix(".exe").unwrap_or(exe);
    let mut lettres = nom.chars();
    match lettres.next() {
        Some(c) => c.to_uppercase().chain(lettres).collect(),
        None => String::new(),
    }
}
