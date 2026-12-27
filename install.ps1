# Shellite installer. No administrator rights: everything goes to your own user folder.
#   irm https://raw.githubusercontent.com/davidValades/shellite/main/install.ps1 | iex
# The Spanish letters are written as numbers so that every PowerShell reads this file alike.
# From a folder that already has the files:  .\install.ps1 -From C:\folder
# Also take the place of Explorer at once:   .\install.ps1 -ReplaceExplorer
param([string]$From = '', [switch]$ReplaceExplorer)
& {
    param($From, $ReplaceExplorer)
    $KeepExplorer = -not $ReplaceExplorer
    $ErrorActionPreference = 'Stop'; $ProgressPreference = 'SilentlyContinue'
    $es = (Get-UICulture).TwoLetterISOLanguageName -eq 'es'
    function T($en, $sp) { if ($es) { [regex]::Unescape($sp) } else { $en } }
    function Say($en, $sp) { Write-Host (T $en $sp) }
    $repo = 'davidValades/shellite'
    # The one that comes with Windows. Invoke-WebRequest takes minutes for what this does in seconds.
    function Get-It($url, $to) {
        & "$env:SystemRoot\System32\curl.exe" -fsSL --retry 2 --connect-timeout 20 -o $to $url
        if ($LASTEXITCODE -or -not (Test-Path $to)) { throw (T "Could not download $url" "No se pudo descargar $url") }
    }
    if ([Environment]::OSVersion.Version.Build -lt 22000) { throw (T 'Shellite needs Windows 11.' 'Shellite necesita Windows 11.') }
    if ($env:PROCESSOR_ARCHITECTURE -ne 'AMD64') { throw (T 'Shellite is for 64-bit x86 processors.' 'Shellite es para procesadores x86 de 64 bits.') }

    $tmp = Join-Path $env:TEMP ('shellite-' + [guid]::NewGuid().ToString('N')); [void](New-Item $tmp -ItemType Directory)
    try {
        $files = 'shellite.exe', 'shellite-files.exe', 'shellite-licences.txt'
        if ($From) {
            foreach ($f in $files) { Copy-Item (Join-Path $From $f) $tmp }
        } else {
            Say 'Downloading Shellite...' 'Descargando Shellite...'
            $base = "https://github.com/$repo/releases/latest/download"
            Get-It "$base/SHA256SUMS.txt" "$tmp\sums"
            $sums = @{}; foreach ($l in Get-Content "$tmp\sums") { if ($l -match '^([0-9a-fA-F]{64}) [ *](\S+)$') { $sums[$Matches[2]] = $Matches[1] } }
            foreach ($f in $files) {
                Get-It "$base/$f" "$tmp\$f"
                if (-not $sums[$f] -or (Get-FileHash "$tmp\$f" -Algorithm SHA256).Hash -ne $sums[$f]) { throw (T "$f is not what was published. Nothing has been installed." "$f no es lo que se public\u00f3. No se ha instalado nada.") }
            }
        }

        if (-not $KeepExplorer) {
            Say 'Shellite takes the place of Explorer now. Open folders, Settings and Store apps close; other programs stay.' 'Shellite ocupa ahora el sitio de Explorer. Se cierran las carpetas, Configuraci\u00f3n y las aplicaciones de la Tienda; los dem\u00e1s programas siguen.'
        }
        # Not -Wait: that would also wait for the copy that has just been started.
        $how = if ($KeepExplorer) { '--install' } else { '--install --desktop' }
        $p = Start-Process "$tmp\shellite.exe" $how -PassThru; [void]$p.Handle; $p.WaitForExit()
        $here = (Get-Process -Id $PID).SessionId
        # Something may have stopped the change halfway, an antivirus for example. Nobody is left without a desktop.
        if ($ReplaceExplorer -and -not (Get-CimInstance Win32_Process -Filter "Name = 'explorer.exe' or Name = 'shellite.exe'" | Where-Object SessionId -eq $here)) {
            Get-Process ShellAppRuntime -ErrorAction SilentlyContinue | Where-Object SessionId -eq $here | Stop-Process -Force -ErrorAction SilentlyContinue
            Start-Process "$env:SystemRoot\explorer.exe"
        }
        # Installed, but Explorer has stayed. Nothing here insists on it then.
        $stays = $p.ExitCode -eq 5
        if ($p.ExitCode -and -not $stays) { throw (T 'The installation did not finish.' 'La instalaci\u00f3n no ha terminado.') }
        $exe = Join-Path $env:LOCALAPPDATA 'Programs\Shellite\shellite.exe'
        if (-not (Test-Path $exe)) { throw (T 'The installation did not finish.' 'La instalaci\u00f3n no ha terminado.') }
        Write-Host ''
        function At-SignIn { "$((Get-ItemProperty 'HKCU:\Software\Microsoft\Windows NT\CurrentVersion\Winlogon' -Name Shell -ErrorAction SilentlyContinue).Shell)" -match 'shellite\.exe' }
        $now = [bool](Get-CimInstance Win32_Process -Filter "Name = 'shellite.exe'" | Where-Object { $_.SessionId -eq $here -and $_.CommandLine -match '--shell-run' })
        # 0.1.1 and earlier only know the switch for the next time.
        if (-not $KeepExplorer -and -not $stays -and -not $now -and -not (At-SignIn)) { $p = Start-Process $exe '--desktop on' -PassThru -WindowStyle Hidden; [void]$p.Handle; $p.WaitForExit() }
        if ($KeepExplorer) {
            Say 'Shellite is running. Explorer is still there, and Windows signs in as always.' 'Shellite est\u00e1 en marcha. Explorer sigue ah\u00ed, y Windows inicia sesi\u00f3n como siempre.'
            Say 'To sign in without Explorer (experimental): Settings > General in Shellite.' 'Para iniciar sesi\u00f3n sin Explorer (experimental): Ajustes > General en Shellite.'
        } elseif ($now -and -not $stays) {
            Say 'Done. Shellite is your desktop now, without Explorer and its taskbar.' 'Listo. Shellite ya es tu escritorio, sin Explorer ni su barra.'
        } elseif (-not $stays -and (At-SignIn)) {
            Say 'Almost done. Sign out and in again: from then on there is Shellite and no Explorer.' 'Casi listo. Cierra sesi\u00f3n y vuelve a entrar: desde entonces estar\u00e1 Shellite y no Explorer.'
        } else {
            Say 'Shellite is running, but Explorer could not be replaced. Try again: Settings > General in Shellite.' 'Shellite est\u00e1 en marcha, pero no ha podido sustituir a Explorer. Prueba en Ajustes > General de Shellite.'
        }
        if ($ReplaceExplorer) { Say '  Explorer for good: Settings > General > Sign in without Explorer, off.' '  Explorer para siempre: Ajustes > General > Iniciar sesi\u00f3n sin Explorer, apagado.' }
        Say 'It asks GitHub for new versions a few times a day; one click brings them. Settings > General turns that off.' 'Pregunta a GitHub por versiones nuevas unas veces al d\u00eda; llegan con un clic. Se apaga en Ajustes > General.'
        Say '  Back to Explorer for once: hold Shift while signing in.' '  Volver a Explorer una vez: mant\u00e9n May\u00fas al iniciar sesi\u00f3n.'
        Say '  Remove everything: Windows Settings > Apps > Shellite.' '  Quitarlo todo: Configuraci\u00f3n de Windows > Aplicaciones > Shellite.'
    } finally { Start-Sleep -Milliseconds 500; Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue }
} $From $ReplaceExplorer
