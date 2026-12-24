$ErrorActionPreference = "Stop"
$dossier = "$env:LOCALAPPDATA\Programs\Mixeur"
$exe = "$dossier\Mixeur.exe"
$menu = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Mixeur.lnk"
$run = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"

function Capturer {
    Add-Type -AssemblyName System.Windows.Forms, System.Drawing
    $ecran = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $image = New-Object System.Drawing.Bitmap $ecran.Width, $ecran.Height
    [System.Drawing.Graphics]::FromImage($image).CopyFromScreen(0, 0, 0, 0, $image.Size)
    $image.Save("$PWD\capture.png")
}

function Verifier($condition, $texte) {
    if (-not $condition) { Capturer; throw "ECHEC : $texte" }
    Write-Host "OK : $texte"
}

Add-Type @"
using System;
using System.Text;
using System.Collections.Generic;
using System.Runtime.InteropServices;
public static class Fenetres {
    delegate bool Rappel(IntPtr h, IntPtr p);
    [DllImport("user32.dll")] static extern bool EnumWindows(Rappel r, IntPtr p);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
    public static List<string> Lister(uint cible) {
        var liste = new List<string>();
        EnumWindows((h, p) => {
            uint pid;
            GetWindowThreadProcessId(h, out pid);
            if (pid == cible) {
                var titre = new StringBuilder(200);
                var classe = new StringBuilder(200);
                GetWindowText(h, titre, 200);
                GetClassName(h, classe, 200);
                liste.Add(titre + "|" + classe + "|" + IsWindowVisible(h));
            }
            return true;
        }, IntPtr.Zero);
        return liste;
    }
}
"@

function Fenetre($p) {
    $liste = [Fenetres]::Lister($p.Id)
    Write-Host ($liste -join "`n")
    [bool]($liste | Where-Object { $_ -like "Mixeur|*|True" })
}

$installer = Start-Process "sortie\Mixeur-Installation.exe" "/VERYSILENT /SUPPRESSMSGBOXES /TASKS=demarrage" -Wait -PassThru
Verifier ($installer.ExitCode -eq 0) "installation"
Verifier (Test-Path $exe) "programme installe"
Verifier (Test-Path $menu) "raccourci dans le menu Demarrer"
Verifier ((Get-ItemProperty $run).Mixeur -eq "`"$exe`" --reduit") "demarrage avec Windows"

gh release download --repo pal1000/mesa-dist-win --pattern "*release-msvc.7z" --output mesa.7z
if ($LASTEXITCODE -ne 0) { throw "ECHEC : telechargement de Mesa" }
7z x mesa.7z -omesa | Out-Null
Copy-Item mesa\x64\opengl32.dll, mesa\x64\libgallium_wgl.dll $dossier

$env:GALLIUM_DRIVER = "llvmpipe"
$env:RUST_BACKTRACE = "1"
$app = Start-Process $exe "--reduit" -PassThru -RedirectStandardError erreurs.txt
$null = $app.Handle
Start-Sleep 12
if ($app.HasExited) {
    Write-Host "Code de sortie : $($app.ExitCode)"
    Get-Content erreurs.txt
    Get-ChildItem mesa\x64 | Select-Object -ExpandProperty Name
}
Verifier (-not $app.HasExited) "l'app reste lancee"
Verifier (-not (Fenetre $app)) "fenetre cachee au demarrage"

$second = Start-Process $exe -PassThru
Verifier ($second.WaitForExit(10000)) "une seule app a la fois"
Start-Sleep 4
Verifier (Fenetre $app) "relancer l'app rouvre la fenetre"

Capturer

Start-Process "$dossier\unins000.exe" "/VERYSILENT /SUPPRESSMSGBOXES" -Wait
Start-Sleep 3
Verifier ($app.HasExited) "la desinstallation ferme l'app"
Verifier (-not (Test-Path $exe)) "programme supprime"
Verifier (-not (Test-Path $menu)) "raccourci supprime"
Verifier ($null -eq (Get-ItemProperty $run).Mixeur) "demarrage automatique supprime"
