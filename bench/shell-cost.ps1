# Cuanto cuesta en reposo el escritorio que este en marcha: Shellite o Explorer. Solo lee contadores de Windows.
# No necesita administrador, no abre ni cierra nada, no toca el registro y no activa trazas. Solo escribe su resultado.
#
#   .\bench\shell-cost.ps1                          mide (5 series de 60 s) y guarda un JSON
#   .\bench\shell-cost.ps1 -Compare uno.json otro.json   compara dos resultados
#   .\bench\shell-cost.ps1 -SelfTest                prueba el script con datos y procesos temporales
#
# Para comparar: misma maquina, mismo dia, mismos programas abiertos, ninguna carpeta abierta y sin tocar nada mientras mide.
[CmdletBinding(DefaultParameterSetName = 'Measure')]
param(
    [Parameter(ParameterSetName = 'Measure')][ValidateRange(1, 100)][int]$Rounds = 5,
    [Parameter(ParameterSetName = 'Measure')][ValidateRange(1, 3600)][int]$Seconds = 60,
    [Parameter(ParameterSetName = 'Measure')][ValidateRange(0, 3600)][int]$Settle = 60,
    [Parameter(ParameterSetName = 'Measure')][string]$Out = (Join-Path ([IO.Path]::GetTempPath()) 'shellite-shell-cost'),
    [Parameter(Mandatory, ParameterSetName = 'Compare')][ValidateCount(2, 2)][string[]]$Compare,
    [Parameter(Mandatory, ParameterSetName = 'SelfTest')][switch]$SelfTest
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 2

# Lo que cambia al elegir escritorio, lo de Windows que lo acompana y, aparte, quien dibuja la pantalla para todos.
$Shell = 'explorer', 'shellite', 'shellite-files', 'shellite-temperature', 'ShellAppRuntime'
$Companions = 'StartMenuExperienceHost', 'SearchHost', 'SearchApp', 'ShellExperienceHost', 'ShellHost', 'TextInputHost', 'Widgets', 'WidgetBoard', 'WidgetService', 'sihost'
$Measures = [ordered]@{
    privateWorkingSetMB = 'Memoria privada residente (MB)'; privateMB = 'Memoria privada (MB)'; cpu = 'CPU (% de un nucleo)'
    readKBs = 'Lecturas (KB/s)'; writeKBs = 'Escrituras (KB/s)'; gpu = 'GPU (% de un motor)'
    processes = 'Procesos'; threads = 'Hilos'; handles = 'Handles'
}

$Libraries = [ordered]@{ librariesMB = 'DLL residentes, cada una una vez (MB)'; ownLibrariesMB = 'De ellas, DLL que nadie mas usa (MB)'; libraryFiles = 'Archivos DLL y EXE'; ownLibraryFiles = 'De ellos, solo suyos' }

function Get-Median([double[]]$Values) {
    $v = @($Values | Sort-Object); $n = $v.Count
    if ($n -eq 0) { return $null }
    if ($n % 2) { return $v[($n - 1) / 2] }
    ($v[$n / 2 - 1] + $v[$n / 2]) / 2
}

function Read-Counters {
    $rows = @{}; $at = 0.0
    foreach ($p in Get-CimInstance Win32_PerfRawData_PerfProc_Process) {
        if ($p.IDProcess -eq 0) { continue }
        $at = [double]$p.Timestamp_Sys100NS
        $rows[[int]$p.IDProcess] = [pscustomobject]@{
            name = $p.Name -replace '#\d+$'; parent = [int]$p.CreatingProcessID; start = [double]$p.ElapsedTime; cpu = [double]$p.PercentProcessorTime
            read = [double]$p.IOReadBytesPersec; write = [double]$p.IOWriteBytesPersec; gpu = 0.0
            private = [double]$p.PrivateBytes; workingSet = [double]$p.WorkingSetPrivate; threads = [int]$p.ThreadCount; handles = [int]$p.HandleCount
        }
    }
    try {
        foreach ($g in Get-CimInstance Win32_PerfRawData_GPUPerformanceCounters_GPUEngine) {
            if ($g.Name -match '^pid_(\d+)_' -and $rows.ContainsKey([int]$Matches[1])) { $rows[[int]$Matches[1]].gpu += [double]$g.RunningTime }
        }
        $gpu = $true
    } catch { $gpu = $false }
    $c = Get-CimInstance Win32_PerfRawData_PerfOS_Processor -Filter "Name='_Total'"
    [pscustomobject]@{ at = $at; gpu = $gpu; idle = [double]$c.PercentProcessorTime; clock = [double]$c.Timestamp_Sys100NS; rows = $rows }
}

# Las DLL no estan en la memoria privada. Aqui cada pagina cuenta una vez por grupo, aunque la usen varios de sus procesos.
Add-Type @'
using System; using System.Collections.Generic; using System.Runtime.InteropServices; using System.Text;
public static class ShellCostPages {
  [StructLayout(LayoutKind.Sequential)] struct Region { public IntPtr at, start; public uint first, pad; public IntPtr size; public uint state, protect, type, pad2; }
  [DllImport("kernel32.dll")] static extern IntPtr OpenProcess(uint access, bool inherit, int id);
  [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
  [DllImport("kernel32.dll")] static extern IntPtr VirtualQueryEx(IntPtr h, IntPtr at, out Region r, IntPtr size);
  [DllImport("psapi.dll")] static extern bool QueryWorkingSet(IntPtr h, IntPtr buffer, int size);
  [DllImport("psapi.dll", CharSet = CharSet.Unicode)] static extern int GetMappedFileNameW(IntPtr h, IntPtr at, StringBuilder name, int size);
  // Los programas y DLL de un proceso, con sus paginas residentes que se pueden compartir. null: Windows no deja mirar.
  public static Dictionary<string, HashSet<long>> Read(int id, bool pages) {
    var h = OpenProcess(0x410, false, id);
    if (h == IntPtr.Zero) return null;
    try {
      var found = new Dictionary<string, HashSet<long>>();
      var resident = new HashSet<long>();
      if (pages) {
        const int Size = 32 << 20;
        var buffer = Marshal.AllocHGlobal(Size);
        try {
          if (!QueryWorkingSet(h, buffer, Size)) return null;
          for (long i = 1, n = Marshal.ReadInt64(buffer); i <= n; i++) { long e = Marshal.ReadInt64(new IntPtr(buffer.ToInt64() + i * 8)); if ((e & 0x100) != 0) resident.Add((long)((ulong)e >> 12)); }
        } finally { Marshal.FreeHGlobal(buffer); }
      }
      Region r; IntPtr start = IntPtr.Zero; HashSet<long> file = null;
      for (long at = 0; VirtualQueryEx(h, new IntPtr(at), out r, new IntPtr(Marshal.SizeOf(typeof(Region)))) != IntPtr.Zero && r.size.ToInt64() > 0; at = r.at.ToInt64() + r.size.ToInt64()) {
        if (r.type != 0x1000000) continue;
        if (file == null || r.start != start) {
          var name = new StringBuilder(1024);
          start = r.start; file = null;
          if (GetMappedFileNameW(h, r.at, name, name.Capacity) == 0) continue;
          var key = name.ToString().ToLowerInvariant();
          if (!found.TryGetValue(key, out file)) found[key] = file = new HashSet<long>();
        }
        if (pages) for (long p = r.at.ToInt64() >> 12, end = p + (r.size.ToInt64() >> 12); p < end; p++) if (resident.Contains(p)) file.Add(p - (start.ToInt64() >> 12));
      }
      return found.Count == 0 ? null : found;
    } finally { CloseHandle(h); }
  }
}
'@

function Merge-Libraries($Processes, [string[]]$Others) {
    $all = New-Object 'Collections.Generic.Dictionary[string,Collections.Generic.HashSet[long]]'
    foreach ($p in $Processes) { foreach ($k in $p.Keys) { if ($all.ContainsKey($k)) { $all[$k].UnionWith($p[$k]) } else { $all[$k] = New-Object 'Collections.Generic.HashSet[long]' (, $p[$k]) } } }
    $used = New-Object 'Collections.Generic.HashSet[string]'; foreach ($o in $Others) { [void]$used.Add($o) }
    $sum = 0; $own = 0; $ownFiles = 0
    foreach ($k in $all.Keys) { $sum += $all[$k].Count; if (!$used.Contains($k)) { $own += $all[$k].Count; $ownFiles++ } }
    [pscustomobject]@{ librariesMB = [math]::Round($sum / 256, 3); ownLibrariesMB = [math]::Round($own / 256, 3); libraryFiles = $all.Count; ownLibraryFiles = $ownFiles }
}

# unread: procesos del grupo que Windows no deja mirar. othersUnread: los demas, que podrian usar alguna DLL "solo suya".
function Get-Libraries([int[]]$Ids) {
    $unread = 0; $othersUnread = 0
    $mine = @(foreach ($id in $Ids) { $x = [ShellCostPages]::Read($id, $true); if ($x) { , $x } else { $unread++ } })
    $others = New-Object 'Collections.Generic.HashSet[string]'
    foreach ($p in Get-Process) {
        if ($Ids -contains $p.Id -or $p.Id -eq $PID -or $p.Id -eq 0) { continue }
        $x = [ShellCostPages]::Read($p.Id, $false)
        if ($x) { $others.UnionWith([string[]]@($x.Keys)) } else { $othersUnread++ }
    }
    $r = Merge-Libraries $mine @($others)
    $r | Add-Member unread $unread; $r | Add-Member othersUnread $othersUnread
    $r
}

# El grupo de un proceso. Las paginas web de Inicio, Busqueda y Widgets cuentan con quien las abrio.
function Get-Group($Rows, [int]$Id) {
    $p = $Rows[$Id]
    if ($Shell -contains $p.name) { return 'shell' }
    if ($Companions -contains $p.name) { return 'companions' }
    if ($p.name -eq 'dwm') { return 'dwm' }
    for ($i = 0; $i -lt 8 -and $p.name -eq 'msedgewebview2'; $i++) {
        $up = $Rows[$p.parent]
        # Un numero de proceso se reutiliza: un padre no puede ser mas joven que su hijo.
        if (!$up -or $up.start -gt $p.start) { return $null }
        if ($Companions -contains $up.name) { return 'companions' }
        $p = $up
    }
    $null
}

function Get-Round($A, $B) {
    $sec = ($B.at - $A.at) / 1e7
    if ($sec -le 0) { throw 'Los contadores no han avanzado.' }
    $all = foreach ($id in $B.rows.Keys) {
        $group = Get-Group $B.rows $id
        if (!$group) { continue }
        $b1 = $B.rows[$id]; $a1 = $A.rows[$id]
        $same = $a1 -and $a1.start -eq $b1.start -and $a1.name -eq $b1.name
        # Lo que nacio durante la serie se cuenta desde cero.
        $since = { param($what) $from = 0.0; if ($same) { $from = $a1.$what }; [math]::Max(0.0, $b1.$what - $from) }
        [pscustomobject]@{
            group = $group; name = $b1.name; born = !$same
            cpu = (& $since 'cpu') / 1e5 / $sec; gpu = (& $since 'gpu') / 1e5 / $sec
            readKBs = (& $since 'read') / 1KB / $sec; writeKBs = (& $since 'write') / 1KB / $sec
            privateMB = $b1.private / 1MB; privateWorkingSetMB = $b1.workingSet / 1MB; processes = 1; threads = $b1.threads; handles = $b1.handles
        }
    }
    $gone = @($A.rows.Keys | Where-Object { (Get-Group $A.rows $_) -and (!$B.rows.ContainsKey($_) -or $B.rows[$_].start -ne $A.rows[$_].start) }).Count
    $sum = { param($set) $r = [ordered]@{}; foreach ($m in $Measures.Keys) { $r[$m] = [math]::Round([double]($set | Measure-Object $m -Sum).Sum, 3) }; $r }
    $groups = [ordered]@{}; $programs = [ordered]@{}
    foreach ($g in 'shell', 'companions', 'dwm') { $s = @($all | Where-Object group -eq $g); if ($s.Count) { $groups[$g] = & $sum $s } }
    $s = @($all | Where-Object group -ne 'dwm'); if ($s.Count) { $groups.whole = & $sum $s }
    foreach ($n in @($all | Group-Object name | Sort-Object Name)) { $programs[$n.Name] = & $sum $n.Group }
    [ordered]@{
        seconds = [math]::Round($sec, 2); systemCpu = [math]::Round(100 - 100 * ($B.idle - $A.idle) / ($B.clock - $A.clock), 1)
        born = @($all | Where-Object born).Count; gone = $gone; groups = $groups; programs = $programs
    }
}

function Get-Names($Object) { if ($Object -is [Collections.IDictionary]) { @($Object.Keys) } else { @($Object.PSObject.Properties | ForEach-Object Name) } }

# Mediana, minimo y maximo de cada cifra. Una serie en la que falta un programa cuenta como cero.
function Get-Summary($Series, [string]$Part) {
    $r = [ordered]@{}
    foreach ($n in @($Series | ForEach-Object { Get-Names $_.$Part } | Select-Object -Unique)) {
        $r[$n] = [ordered]@{}
        foreach ($m in $Measures.Keys) {
            $v = @(foreach ($s in $Series) { if ((Get-Names $s.$Part) -contains $n) { [double]$s.$Part.$n.$m } else { 0.0 } })
            $r[$n][$m] = [ordered]@{ median = [math]::Round((Get-Median $v), 3); min = ($v | Measure-Object -Minimum).Minimum; max = ($v | Measure-Object -Maximum).Maximum }
        }
    }
    $r
}

function Get-Mode($Names) {
    $e = $Names -contains 'explorer'; $s = $Names -contains 'shellite'
    if ($e -and $s) { 'mixto' } elseif ($s) { 'shellite' } elseif ($e) { 'explorer' } else { 'ninguno' }
}

function Get-Comparison($One, $Two) {
    foreach ($g in 'whole', 'shell', 'companions', 'dwm') {
        foreach ($m in $Measures.Keys) {
            $v = @(foreach ($x in $One, $Two) { if ((Get-Names $x.summary.groups) -contains $g) { $x.summary.groups.$g.$m } else { [pscustomobject]@{ median = 0.0; min = 0.0; max = 0.0 } } })
            [pscustomobject]@{
                Grupo = $g; Medida = $Measures[$m]; Explorer = $v[0].median; Shellite = $v[1].median; Ahorro = [math]::Round($v[0].median - $v[1].median, 3)
                # Si los margenes se tocan, la diferencia puede ser ruido.
                Fiable = $v[0].min -gt $v[1].max -or $v[1].min -gt $v[0].max
            }
        }
        $l = @(foreach ($x in $One, $Two) { if ((Get-Names $x) -contains 'libraries' -and (Get-Names $x.libraries) -contains $g) { $x.libraries.$g } })
        if ($l.Count -eq 2) { foreach ($m in $Libraries.Keys) { [pscustomobject]@{ Grupo = $g; Medida = $Libraries[$m]; Explorer = $l[0].$m; Shellite = $l[1].$m; Ahorro = [math]::Round($l[0].$m - $l[1].$m, 3); Fiable = 'una lectura' } } }
    }
}

function Get-Doubts($One, $Two) {
    if ($One.machine -ne $Two.machine) { 'Son maquinas distintas.' }
    if ($One.windows -ne $Two.windows) { 'La version de Windows no es la misma.' }
    if ([math]::Abs(([datetime]$One.date - [datetime]$Two.date).TotalHours) -gt 12) { 'Hay mas de 12 horas entre las dos medidas.' }
    if (($One.screens -join ' ') -ne ($Two.screens -join ' ')) { 'Las pantallas no son las mismas.' }
    foreach ($x in $One, $Two) {
        $load = Get-Median @($x.rounds | ForEach-Object { $_.systemCpu })
        if ($load -gt 10) { "$($x.mode): el equipo estaba al $load % de CPU. No era reposo." }
        if (@($x.rounds | Where-Object input).Count) { "$($x.mode): hubo raton o teclado durante la medida." }
        if ($x.mode -eq 'mixto') { 'Una de las medidas tiene Explorer y Shellite a la vez: no es un escritorio solo.' }
    }
}

function Read-Result([string]$Path) { Get-Content -LiteralPath $Path -Raw -Encoding UTF8 | ConvertFrom-Json }

function Show-Comparison([string]$PathA, [string]$PathB) {
    $a = Read-Result $PathA; $b = Read-Result $PathB
    if ($a.mode -eq 'shellite') { $a, $b = $b, $a }
    if ($a.mode -eq $b.mode) { throw "Las dos medidas son del mismo escritorio ($($a.mode))." }
    if ($b.mode -ne 'shellite') { throw 'Falta una medida con Shellite solo.' }
    Get-Comparison $a $b | Format-Table Medida, Explorer, Shellite, Ahorro, Fiable -GroupBy Grupo -AutoSize | Out-String -Width 160 | Write-Output
    'whole: el escritorio entero con Inicio, Busqueda y Widgets. shell: solo lo que cambia. companions: lo que lo acompana.'
    'Ahorro negativo: gana Windows. Fiable = False: los margenes de las series se tocan.'
    foreach ($d in Get-Doubts $a $b) { "OJO: $d" }
}

function Test-Script {
    function Assert($Ok, [string]$What) { if (!$Ok) { throw "Ha fallado: $What" } }
    function Row($Name, $Parent, $Start, $Cpu, $Mb) { [pscustomobject]@{ name = $Name; parent = $Parent; start = [double]$Start; cpu = [double]$Cpu; gpu = 0.0; read = [double]$Cpu; write = 0.0; private = $Mb * 1MB; workingSet = $Mb * 1MB; threads = 2; handles = 10 } }
    function Snap($At, $Idle, $Rows) { [pscustomobject]@{ at = $At * 1e7; gpu = $true; idle = $Idle * 1e7; clock = $At * 1e7; rows = $Rows } }
    Assert ((Get-Median 3, 1, 2) -eq 2 -and (Get-Median 4, 1, 2, 3) -eq 2.5) 'mediana'

    $a = Snap 0 0 @{ 1 = (Row 'explorer' 0 1 0 100); 2 = (Row 'SearchHost' 0 1 0 50); 3 = (Row 'msedgewebview2' 2 2 0 30); 4 = (Row 'msedgewebview2' 9 2 0 500); 5 = (Row 'other' 0 1 0 900); 6 = (Row 'explorer' 0 1 5e7 10) }
    # 6 es otro proceso con el mismo numero. 7 dice ser hijo de Busqueda, pero nacio antes.
    $b = Snap 10 9 @{ 1 = (Row 'explorer' 0 1 1e7 100); 2 = (Row 'SearchHost' 0 1 0 50); 3 = (Row 'msedgewebview2' 2 2 2e6 30); 4 = (Row 'msedgewebview2' 9 2 9e7 500); 5 = (Row 'other' 0 1 9e7 900); 6 = (Row 'explorer' 0 5 1e6 10); 7 = (Row 'msedgewebview2' 2 0 0 70) }
    $r = Get-Round $a $b
    Assert ($r.groups.shell.cpu -eq 11 -and $r.groups.shell.processes -eq 2 -and $r.groups.shell.privateMB -eq 110) 'grupo del escritorio'
    Assert ($r.groups.companions.cpu -eq 2 -and $r.groups.companions.privateMB -eq 80) 'grupo de los acompanantes'
    Assert ($r.groups.whole.privateMB -eq 190 -and $r.groups.whole.cpu -eq 13) 'el escritorio entero'
    Assert ($r.systemCpu -eq 10 -and $r.born -eq 1 -and $r.gone -eq 1) 'carga y procesos nuevos'

    $make = { param($Mode, $Name, $Mb, $Cpu) $series = @(foreach ($i in 0..2) { $x = Get-Round (Snap 0 0 @{ 1 = (Row $Name 0 1 0 $Mb) }) (Snap 10 9.9 @{ 1 = (Row $Name 0 1 ($Cpu + $i * 1e4) $Mb) }); $x.input = $false; $x })
        [ordered]@{ mode = $Mode; date = '2026-01-01T10:00:00'; machine = 'x'; windows = '1'; screens = @('1x1'); rounds = $series; summary = [ordered]@{ groups = Get-Summary $series 'groups'; programs = Get-Summary $series 'programs' } } }
    # Dos procesos del grupo comparten una pagina de a.dll. b.dll tambien la usa otro programa.
    $pages = { param([hashtable]$Files) $d = New-Object 'Collections.Generic.Dictionary[string,Collections.Generic.HashSet[long]]'; foreach ($k in $Files.Keys) { $h = New-Object 'Collections.Generic.HashSet[long]'; foreach ($n in $Files[$k]) { [void]$h.Add($n) }; $d[$k] = $h }; $d }
    $l = Merge-Libraries @((& $pages @{ 'a.dll' = 1, 2; 'b.dll' = 1..256 }), (& $pages @{ 'a.dll' = 2, 3 })) @('b.dll', 'c.dll')
    Assert ($l.librariesMB -eq [math]::Round(259 / 256, 3) -and $l.ownLibrariesMB -eq [math]::Round(3 / 256, 3) -and $l.libraryFiles -eq 2 -and $l.ownLibraryFiles -eq 1) 'cada pagina de una DLL cuenta una vez'
    $dir = Join-Path ([IO.Path]::GetTempPath()) "shell-cost-test-$PID"
    [void](New-Item $dir -ItemType Directory)
    $child = $null
    try {
        (& $make 'explorer' 'explorer' 100 1e6) | ConvertTo-Json -Depth 8 | Set-Content "$dir\e.json" -Encoding UTF8
        (& $make 'shellite' 'shellite' 40 5e6) | ConvertTo-Json -Depth 8 | Set-Content "$dir\s.json" -Encoding UTF8
        $e = Read-Result "$dir\e.json"; $s = Read-Result "$dir\s.json"
        $rows = @(Get-Comparison $e $s | Where-Object Grupo -eq 'shell')
        $mem = $rows | Where-Object Medida -eq $Measures.privateMB; $cpu = $rows | Where-Object Medida -eq $Measures.cpu
        Assert ($mem.Ahorro -eq 60 -and $mem.Fiable) 'ahorro de memoria'
        Assert ($cpu.Ahorro -eq -4 -and $cpu.Fiable) 'la fila en la que gana Windows'
        Assert (@($rows | Where-Object Medida -eq $Measures.gpu)[0].Fiable -eq $false) 'un empate no es fiable'
        Assert (@(Get-Comparison $e $s | Where-Object Medida -eq $Libraries.librariesMB).Count -eq 0) 'una medida antigua no trae DLL'
        foreach ($x in @($e, 90), @($s, 50)) { $x[0] | Add-Member libraries ([pscustomobject]@{ shell = [pscustomobject]@{ librariesMB = $x[1]; ownLibrariesMB = 1; libraryFiles = 1; ownLibraryFiles = 1 } }) }
        Assert (@(Get-Comparison $e $s | Where-Object Medida -eq $Libraries.librariesMB)[0].Ahorro -eq 40) 'ahorro en DLL'
        Assert (@(Get-Doubts $e $s).Count -eq 0) 'sin dudas'
        $s.windows = '2'; $s.rounds[1].input = $true
        Assert (@(Get-Doubts $e $s).Count -eq 2) 'dudas'
        Assert ((Show-Comparison "$dir\s.json" "$dir\e.json" | Out-String) -match 'gana Windows') 'el orden de los archivos da igual'
        $refused = $false; try { Show-Comparison "$dir\e.json" "$dir\e.json" | Out-Null } catch { $refused = $true }
        Assert $refused 'dos medidas del mismo escritorio'

        # Contadores de verdad, con un proceso propio que gasta y escribe en la carpeta temporal.
        $exe = (Get-Process -Id $PID).Path
        $work = "`$b = New-Object byte[] 65536; `$t = [Diagnostics.Stopwatch]::StartNew(); while (`$t.Elapsed.TotalSeconds -lt 40) { [IO.File]::WriteAllBytes('$($dir -replace "'", "''")\w.bin', `$b) }"
        $child = Start-Process $exe -ArgumentList '-NoProfile', '-EncodedCommand', ([Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($work))) -WindowStyle Hidden -PassThru
        for ($i = 0; $i -lt 100 -and !(Test-Path "$dir\w.bin"); $i++) { Start-Sleep -Milliseconds 100 }
        $a = Read-Counters; Start-Sleep 3; $b = Read-Counters
        foreach ($x in $a, $b) { Assert $x.rows.ContainsKey($child.Id) 'ver el proceso de prueba'; $only = $x.rows[$child.Id]; $only.name = 'shellite'; $x.rows = @{ $child.Id = $only } }
        $r = (Get-Round $a $b).groups.shell
        $l = Get-Libraries @($child.Id)
        Assert ($l.librariesMB -gt 5 -and $l.ownLibrariesMB -lt $l.librariesMB -and $l.libraryFiles -gt 20 -and $l.unread -eq 0) "DLL reales: $($l | ConvertTo-Json -Compress)"
        Assert ($r.cpu -gt 5 -and $r.writeKBs -gt 64 -and $r.privateWorkingSetMB -gt 5 -and $r.threads -gt 1) "contadores reales: $($r | ConvertTo-Json -Compress)"
    } finally {
        if ($child -and !$child.HasExited) { $child.Kill(); $child.WaitForExit() }
        Remove-Item -LiteralPath $dir -Recurse -Force
    }
    'Pruebas superadas. No se ha guardado ninguna medida del escritorio.'
}

if ($SelfTest) { Test-Script; return }
if ($Compare) { Show-Comparison $Compare[0] $Compare[1]; return }

Add-Type @'
using System; using System.Runtime.InteropServices;
public static class ShellCostInput {
  [StructLayout(LayoutKind.Sequential)] struct Info { public uint size, time; }
  [DllImport("user32.dll")] static extern bool GetLastInputInfo(ref Info i);
  public static uint Last() { var i = new Info { size = 8 }; GetLastInputInfo(ref i); return i.time; }
}
'@
$os = Get-CimInstance Win32_OperatingSystem
$battery = @(Get-CimInstance Win32_Battery -ErrorAction SilentlyContinue)
"Espera $Settle s y mide $Rounds series de $Seconds s. No toques el raton ni el teclado."
Start-Sleep $Settle
$series = @(for ($i = 1; $i -le $Rounds; $i++) {
    $input0 = [ShellCostInput]::Last(); $a = Read-Counters
    Start-Sleep $Seconds
    $r = Get-Round $a (Read-Counters); $r.input = [ShellCostInput]::Last() -ne $input0
    $r
    Write-Host ("Serie {0} de {1}: escritorio {2:N2} % de un nucleo, equipo {3} %" -f $i, $Rounds, $r.groups.shell.cpu, $r.systemCpu)
})
$groups = Get-Summary $series 'groups'; $programs = Get-Summary $series 'programs'
$rows = (Read-Counters).rows; $ids = @{ shell = @(); companions = @(); dwm = @() }
foreach ($id in $rows.Keys) { $g = Get-Group $rows $id; if ($g) { $ids[$g] += $id } }
$libraries = [ordered]@{ whole = Get-Libraries ($ids.shell + $ids.companions); shell = Get-Libraries $ids.shell; companions = Get-Libraries $ids.companions }
$version = $null
$ours = Get-Process shellite -ErrorAction SilentlyContinue | Where-Object Path | Select-Object -First 1
if ($ours) { $version = $ours.MainModule.FileVersionInfo.FileVersion }
$result = [ordered]@{
    mode = Get-Mode (Get-Names $programs); date = Get-Date -Format s; windows = "$($os.Version)"; shellite = $version
    machine = "$(@(Get-CimInstance Win32_Processor)[0].Name.Trim()), $([math]::Round($os.TotalVisibleMemorySize / 1MB)) GB"
    screens = @(Get-CimInstance Win32_VideoController | Where-Object CurrentHorizontalResolution | ForEach-Object { "$($_.CurrentHorizontalResolution)x$($_.CurrentVerticalResolution)@$($_.CurrentRefreshRate)" })
    onBattery = $battery.Count -gt 0 -and $battery[0].BatteryStatus -eq 1; minutesSinceBoot = [math]::Round(((Get-Date) - $os.LastBootUpTime).TotalMinutes)
    rounds = $series; summary = [ordered]@{ groups = $groups; programs = $programs }; libraries = $libraries
}
[void](New-Item $Out -ItemType Directory -Force)
$file = Join-Path $Out ("{0}-{1}.json" -f $result.mode, (Get-Date -Format 'yyyyMMdd-HHmmss'))
$result | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $file -Encoding UTF8
foreach ($part in $groups, $programs) {
    $part.Keys | ForEach-Object { $x = $part[$_]; [pscustomobject]@{ Que = $_; ResidenteMB = $x.privateWorkingSetMB.median; PrivadaMB = $x.privateMB.median; CPU = $x.cpu.median; CPUmin = $x.cpu.min; CPUmax = $x.cpu.max; LeeKBs = $x.readKBs.median; EscribeKBs = $x.writeKBs.median; GPU = $x.gpu.median; Procesos = $x.processes.median } } | Format-Table -AutoSize | Out-String -Width 160
}
$libraries.Keys | ForEach-Object { $x = $libraries[$_]; [pscustomobject]@{ Que = $_; DllMB = $x.librariesMB; SoloSuyasMB = $x.ownLibrariesMB; Archivos = $x.libraryFiles; SoloSuyos = $x.ownLibraryFiles; SinAcceso = $x.unread; OtrosSinAcceso = $x.othersUnread } } | Format-Table -AutoSize | Out-String -Width 160
if ($result.mode -eq 'mixto') { 'OJO: Explorer y Shellite estan los dos en marcha.' }
"Guardado en $file"
