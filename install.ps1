# Oxibolt installer. No administrator rights: everything goes to your own user folder.
#   irm https://raw.githubusercontent.com/davidValades/oxibolt/main/install.ps1 | iex
# From a folder that already has the files:  .\install.ps1 -From C:\folder
param([string]$From = '', [ValidateSet('', 'yes', 'no')][string]$RustyFiles = '')
& {
    param($From, $RustyFiles)
    $ErrorActionPreference = 'Stop'; $ProgressPreference = 'SilentlyContinue'
    $es = (Get-UICulture).TwoLetterISOLanguageName -eq 'es'
    function T($en, $sp) { if ($es) { $sp } else { $en } }
    function Say($en, $sp) { Write-Host (T $en $sp) }
    $repo = 'davidValades/oxibolt'
    $rf = @{ Url = 'https://github.com/gelenmedya/rustyfiles/releases/download/v1.3.4/rustyfiles-win-Portable.zip'; Sum = 'DF9E23EC6139BCE9F3D00A5C3EC3BB52BEB0B404459F56F264F1D1EA6EA5076E' }
    if ([Environment]::OSVersion.Version.Build -lt 22000) { throw (T 'Oxibolt needs Windows 11.' 'Oxibolt necesita Windows 11.') }
    if ($env:PROCESSOR_ARCHITECTURE -ne 'AMD64') { throw (T 'Oxibolt is for 64-bit x86 processors.' 'Oxibolt es para procesadores x86 de 64 bits.') }
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor 3072

    $tmp = Join-Path $env:TEMP ('oxibolt-' + [guid]::NewGuid().ToString('N')); [void](New-Item $tmp -ItemType Directory)
    try {
        $files = 'oxibolt.exe', 'oxibolt-files.exe', 'oxibolt-licences.txt'
        if ($From) {
            foreach ($f in $files) { Copy-Item (Join-Path $From $f) $tmp }
        } else {
            Say 'Downloading Oxibolt...' 'Descargando Oxibolt...'
            $base = "https://github.com/$repo/releases/latest/download"
            Invoke-WebRequest "$base/SHA256SUMS.txt" -OutFile "$tmp\sums" -UseBasicParsing
            $sums = @{}; foreach ($l in Get-Content "$tmp\sums") { if ($l -match '^([0-9a-fA-F]{64}) [ *](\S+)$') { $sums[$Matches[2]] = $Matches[1] } }
            foreach ($f in $files) {
                Invoke-WebRequest "$base/$f" -OutFile "$tmp\$f" -UseBasicParsing
                if (-not $sums[$f] -or (Get-FileHash "$tmp\$f" -Algorithm SHA256).Hash -ne $sums[$f]) { throw (T "$f is not what was published. Nothing has been installed." "$f no es lo que se publicó. No se ha instalado nada.") }
            }
        }

        $there = Join-Path $env:LOCALAPPDATA 'Programs\Oxibolt\rustyfiles\current\rustyfiles.exe'
        if (-not $RustyFiles -and -not (Test-Path $there)) {
            Say "Oxibolt has a small file manager of its own. rustyfiles is a bigger one: tabs, previews, search and sending files between computers.`nIt is another project, takes about 115 MB of disk and 75 MB of memory." "Oxibolt ya trae un gestor de carpetas pequeño. rustyfiles es uno más completo: pestañas, vistas previas, búsqueda y envío de archivos entre ordenadores.`nEs otro proyecto. Ocupa unos 115 MB de disco y 75 MB de memoria."
            $RustyFiles = if ((Read-Host (T 'Add rustyfiles? [y/N]' '¿Añadir rustyfiles? [s/N]')) -match '^[sySY]') { 'yes' } else { 'no' }
        }
        if ($RustyFiles -eq 'yes' -and -not (Test-Path $there)) {
            Say 'Downloading rustyfiles from its own GitHub...' 'Descargando rustyfiles desde su propio GitHub...'
            $zip = "$tmp\rf.zip"; Invoke-WebRequest $rf.Url -OutFile $zip -UseBasicParsing
            if ((Get-FileHash $zip -Algorithm SHA256).Hash -ne $rf.Sum) { throw (T 'rustyfiles is not what was expected. Nothing has been installed.' 'rustyfiles no es lo que se esperaba. No se ha instalado nada.') }
            Expand-Archive $zip "$tmp\rustyfiles"
            $d = "$tmp\rustyfiles\data"; [void](New-Item "$d\themes\Oxibolt" -ItemType Directory -Force)
            # Oxibolt's colours, and nothing that Oxibolt does already.
            [IO.File]::WriteAllText("$d\settings.toml", "auto_update = false`nbackdrop = `"solid`"`ntheme_folder = `"Oxibolt`"`nquick_search = false`ndock_enabled = false`ncatch_explorer_windows = false`n")
        }

        $p = Start-Process "$tmp\oxibolt.exe" '--install' -Wait -PassThru
        if ($p.ExitCode) { throw (T 'The installation did not finish.' 'La instalación no ha terminado.') }
        $exe = Join-Path $env:LOCALAPPDATA 'Programs\Oxibolt\oxibolt.exe'
        if (-not (Test-Path $exe)) { throw (T 'The installation did not finish.' 'La instalación no ha terminado.') }
        Write-Host ''
        Say 'Oxibolt is running. Explorer is still there, and Windows signs in as always.' 'Oxibolt está en marcha. Explorer sigue ahí, y Windows inicia sesión como siempre.'
        Say 'To sign in without Explorer (experimental): Settings > General in Oxibolt.' 'Para iniciar sesión sin Explorer (experimental): Ajustes > General en Oxibolt.'
        Say '  Back to Explorer for once: hold Shift while signing in.' '  Volver a Explorer una vez: mantén Mayús al iniciar sesión.'
        Say '  Remove everything: Windows Settings > Apps > Oxibolt.' '  Quitarlo todo: Configuración de Windows > Aplicaciones > Oxibolt.'
    } finally { Start-Sleep -Milliseconds 500; Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue }
} $From $RustyFiles
