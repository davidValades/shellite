# Shellite installer. No administrator rights: everything goes to your own user folder.
#   irm https://raw.githubusercontent.com/davidValades/shellite/main/install.ps1 | iex
# The Spanish letters are written as numbers so that every PowerShell reads this file alike.
# From a folder that already has the files:  .\install.ps1 -From C:\folder
param([string]$From = '', [ValidateSet('', 'yes', 'no')][string]$RustyFiles = '')
& {
    param($From, $RustyFiles)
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
    $rf = @{ Url = 'https://github.com/gelenmedya/rustyfiles/releases/download/v1.3.4/rustyfiles-win-Portable.zip'; Sum = 'DF9E23EC6139BCE9F3D00A5C3EC3BB52BEB0B404459F56F264F1D1EA6EA5076E' }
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

        $there = Join-Path $env:LOCALAPPDATA 'Programs\Shellite\rustyfiles\current\rustyfiles.exe'
        if (-not $RustyFiles -and -not (Test-Path $there)) {
            Say "Shellite has a small file manager of its own. rustyfiles is a bigger one: tabs, previews, search and sending files between computers.`nIt is another project, takes about 115 MB of disk and 75 MB of memory." "Shellite ya trae un gestor de carpetas peque\u00f1o. rustyfiles es uno m\u00e1s completo: pesta\u00f1as, vistas previas, b\u00fasqueda y env\u00edo de archivos entre ordenadores.`nEs otro proyecto. Ocupa unos 115 MB de disco y 75 MB de memoria."
            $RustyFiles = if ((Read-Host (T 'Add rustyfiles? [y/N]' '\u00bfA\u00f1adir rustyfiles? [s/N]')) -match '^[sySY]') { 'yes' } else { 'no' }
        }
        if ($RustyFiles -eq 'yes' -and -not (Test-Path $there)) {
            Say 'Downloading rustyfiles from its own GitHub...' 'Descargando rustyfiles desde su propio GitHub...'
            $zip = "$tmp\rf.zip"; Get-It $rf.Url $zip
            if ((Get-FileHash $zip -Algorithm SHA256).Hash -ne $rf.Sum) { throw (T 'rustyfiles is not what was expected. Nothing has been installed.' 'rustyfiles no es lo que se esperaba. No se ha instalado nada.') }
            Add-Type -AssemblyName System.IO.Compression.FileSystem; [IO.Compression.ZipFile]::ExtractToDirectory($zip, "$tmp\rustyfiles")
            $d = "$tmp\rustyfiles\data"; [void](New-Item "$d\themes\Shellite" -ItemType Directory -Force)
            # Shellite's colours, and nothing that Shellite does already.
            [IO.File]::WriteAllText("$d\settings.toml", "auto_update = false`nbackdrop = `"solid`"`ntheme_folder = `"Shellite`"`nquick_search = false`ndock_enabled = false`ncatch_explorer_windows = false`n")
        }

        # Not -Wait: that would also wait for the copy that has just been started.
        $p = Start-Process "$tmp\shellite.exe" '--install' -PassThru; [void]$p.Handle; $p.WaitForExit()
        if ($p.ExitCode) { throw (T 'The installation did not finish.' 'La instalaci\u00f3n no ha terminado.') }
        $exe = Join-Path $env:LOCALAPPDATA 'Programs\Shellite\shellite.exe'
        if (-not (Test-Path $exe)) { throw (T 'The installation did not finish.' 'La instalaci\u00f3n no ha terminado.') }
        Write-Host ''
        Say 'Shellite is running. Explorer is still there, and Windows signs in as always.' 'Shellite est\u00e1 en marcha. Explorer sigue ah\u00ed, y Windows inicia sesi\u00f3n como siempre.'
        Say 'To sign in without Explorer (experimental): Settings > General in Shellite.' 'Para iniciar sesi\u00f3n sin Explorer (experimental): Ajustes > General en Shellite.'
        Say '  Back to Explorer for once: hold Shift while signing in.' '  Volver a Explorer una vez: mant\u00e9n May\u00fas al iniciar sesi\u00f3n.'
        Say '  Remove everything: Windows Settings > Apps > Shellite.' '  Quitarlo todo: Configuraci\u00f3n de Windows > Aplicaciones > Shellite.'
    } finally { Start-Sleep -Milliseconds 500; Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue }
} $From $RustyFiles
