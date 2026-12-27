# Mide lo que nota una persona: cuanto tardan carpetas, programas y el menu Inicio, y que ocupa el escritorio en reposo.
# Usa las mismas ordenes con cualquier escritorio. No toques nada mientras mide.
param([string]$Modo = 'prueba', [string]$Salida = $PSScriptRoot, [int]$Veces = 12, [int]$Reposo = 40, [int]$Calma = 45, [switch]$Copia, [switch]$Entero, [switch]$SoloClase, [string]$Con = '')
$ErrorActionPreference = 'Stop'
Add-Type -ReferencedAssemblies System.Core @'
using System; using System.Collections.Generic; using System.Diagnostics; using System.Runtime.InteropServices; using System.Text; using System.Threading;
public static class B {
  delegate bool E(IntPtr h, IntPtr l);
  [StructLayout(LayoutKind.Sequential)] public struct R { public int l, t, r, b; }
  [DllImport("user32.dll")] static extern bool EnumWindows(E e, IntPtr l);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] static extern bool IsIconic(IntPtr h);
  [DllImport("user32.dll")] static extern bool IsWindow(IntPtr h);
  [DllImport("user32.dll")] static extern int GetWindowLongW(IntPtr h, int i);
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll")] static extern bool ShowWindowAsync(IntPtr h, int c);
  [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int w, int H, uint f);
  [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] static extern int GetSystemMetrics(int i);
  [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr c);
  [DllImport("user32.dll")] static extern void keybd_event(byte k, byte s, uint f, UIntPtr x);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, StringBuilder s, int n);
  [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr h, int a, out int v, int n);
  [DllImport("user32.dll")] static extern IntPtr GetDC(IntPtr h);
  [DllImport("gdi32.dll")] static extern IntPtr CreateCompatibleDC(IntPtr d);
  [DllImport("gdi32.dll")] static extern IntPtr SelectObject(IntPtr d, IntPtr o);
  [DllImport("gdi32.dll")] static extern bool BitBlt(IntPtr d, int x, int y, int w, int h, IntPtr s, int sx, int sy, uint op);
  [StructLayout(LayoutKind.Sequential)] struct BI { public int size, w, h; public short planes, bits; public int comp, img, xp, yp, used, imp; public int col; }
  [DllImport("gdi32.dll")] static extern IntPtr CreateDIBSection(IntPtr d, ref BI b, uint u, out IntPtr p, IntPtr s, uint o);
  static int W, H; static IntPtr screen, mem, bits; static int[] now, old;
  public static void Init() {
    SetProcessDpiAwarenessContext(new IntPtr(-4)); W = GetSystemMetrics(0); H = GetSystemMetrics(1);
    screen = GetDC(IntPtr.Zero); mem = CreateCompatibleDC(screen);
    var b = new BI { size = 40, w = W, h = -H, planes = 1, bits = 32 }; var d = CreateDIBSection(mem, ref b, 0, out bits, IntPtr.Zero, 0); SelectObject(mem, d);
    now = new int[W * H]; old = new int[W * H];
  }
  static string Class(IntPtr h) { var s = new StringBuilder(128); GetClassNameW(h, s, 128); return s.ToString(); }
  static HashSet<IntPtr> Shown() {
    var r = new HashSet<IntPtr>();
    EnumWindows((h, l) => { if (IsWindowVisible(h) && !IsIconic(h) && (GetWindowLongW(h, -20) & 0x80) == 0) { int k; DwmGetWindowAttribute(h, 14, out k, 4); R a; GetWindowRect(h, out a);
      if (k == 0 && a.r - a.l > 200 && a.b - a.t > 120) { var c = Class(h); if (c != "Progman" && c != "WorkerW") r.Add(h); } } return true; }, IntPtr.Zero);
    return r;
  }
  // La parte de la imagen que ha cambiado desde la anterior, de 0 a 1.
  static double Look(R a) {
    int x0 = Math.Max(0, a.l), y0 = Math.Max(0, a.t), x1 = Math.Min(W, a.r), y1 = Math.Min(H, a.b); if (x1 <= x0 || y1 <= y0) return 0;
    BitBlt(mem, x0, y0, x1 - x0, y1 - y0, screen, x0, y0, 0x00CC0020);
    int n = 0, c = 0;
    for (int y = y0; y < y1; y += 4) { Marshal.Copy(new IntPtr(bits.ToInt64() + (long)y * W * 4), now, 0, W);
      for (int x = x0; x < x1; x += 4) { int v = now[x] & 0xFFFFFF, i = y * W + x, o = old[i]; n++;
        if (Math.Abs((v & 255) - (o & 255)) + Math.Abs((v >> 8 & 255) - (o >> 8 & 255)) + Math.Abs((v >> 16) - (o >> 16)) > 24) c++; old[i] = v; } }
    return (double)c / n;
  }
  static double Settle(Stopwatch t, R a, double floor) {
    Look(a); double last = t.Elapsed.TotalMilliseconds, since = last;
    while (t.Elapsed.TotalMilliseconds - last < 700 && t.Elapsed.TotalMilliseconds - since < 6000) { double at = t.Elapsed.TotalMilliseconds; if (Look(a) > floor) last = at; Thread.Sleep(4); }
    return last;
  }
  // Milisegundos hasta la ventana y hasta que su imagen deja de cambiar. -1: no ha salido.
  public static double[] Open(string file, string args) { return Do(() => Process.Start(new ProcessStartInfo(file, args) { UseShellExecute = true })); }
  [DllImport("shell32.dll", CharSet = CharSet.Unicode)] static extern int SHParseDisplayName(string n, IntPtr b, out IntPtr p, uint a, out uint o);
  [DllImport("shell32.dll")] static extern int SHOpenFolderAndSelectItems(IntPtr p, uint n, IntPtr a, uint f);
  // "Mostrar en carpeta", como lo piden los navegadores.
  public static double[] Reveal(string file) { return Do(() => { IntPtr p; uint o; SHParseDisplayName(file, IntPtr.Zero, out p, 0, out o); SHOpenFolderAndSelectItems(p, 0, IntPtr.Zero, 0); }); }
  static double[] Do(Action what) {
    var before = Shown(); var t = new Stopwatch(); IntPtr w = IntPtr.Zero;
    var go = new Thread(() => { try { what(); } catch { } }); go.SetApartmentState(ApartmentState.STA);
    t.Start(); go.Start();
    while (w == IntPtr.Zero && t.Elapsed.TotalSeconds < 15) { foreach (var h in Shown()) if (!before.Contains(h)) { w = h; break; } if (w == IntPtr.Zero) Thread.Sleep(2); }
    if (w == IntPtr.Zero) return new double[] { -1, -1 };
    double first = t.Elapsed.TotalMilliseconds;
    SetWindowPos(w, new IntPtr(-1), 0, 0, 0, 0, 0x13);
    R a; GetWindowRect(w, out a); a.l += 8; a.r -= 8; a.b -= 8;
    double done = Settle(t, a, 0.002);
    PostMessageW(w, 0x10, IntPtr.Zero, IntPtr.Zero);
    for (int i = 0; i < 100 && Shown().Contains(w); i++) Thread.Sleep(30);
    Thread.Sleep(500); return new double[] { first, done };
  }
  static void Key(byte k, bool up) { keybd_event(k, 0, (uint)((up ? 2 : 0) | (k == 0x5B ? 1 : 0)), UIntPtr.Zero); }
  // Lo mismo con la tecla de Windows: hasta el primer cambio y hasta que el menu queda quieto.
  public static double[] Start() {
    var a = new R { l = 0, t = 0, r = W, b = H }; Look(a); Thread.Sleep(100); Look(a);
    Key(0x5B, false); Thread.Sleep(15); var t = Stopwatch.StartNew(); Key(0x5B, true);
    double first = -1; while (first < 0 && t.Elapsed.TotalSeconds < 5) if (Look(a) > 0.005) first = t.Elapsed.TotalMilliseconds;
    double done = first < 0 ? -1 : Settle(t, a, 0.002);
    Key(0x1B, false); Thread.Sleep(20); Key(0x1B, true); Thread.Sleep(1200); return new double[] { first, done };
  }
  [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowW(string c, string t);
  [DllImport("user32.dll")] static extern IntPtr GetShellWindow();
  public static bool Has(string c) { var h = FindWindowW(c, null); return h != IntPtr.Zero && IsWindowVisible(h); }
  public static IntPtr Desktop() { return GetShellWindow(); }
  // Lo que tarda la pantalla entera en quedarse quieta desde que empezo el reloj.
  public static double Quiet(Stopwatch t) { return Settle(t, new R { l = 0, t = 0, r = W, b = H }, 0.004); }
  public static void Combo(byte k) { Key(0x11, false); Thread.Sleep(30); Key(k, false); Thread.Sleep(30); Key(k, true); Thread.Sleep(30); Key(0x11, true); }
  public static IntPtr Window(string file) {
    var before = Shown(); Process.Start(With == "" ? new ProcessStartInfo(file) { UseShellExecute = true } : new ProcessStartInfo(With, "\"" + file + "\"")); IntPtr w = IntPtr.Zero;
    for (int i = 0; i < 1500 && w == IntPtr.Zero; i++) { foreach (var h in Shown()) if (!before.Contains(h)) w = h; Thread.Sleep(10); }
    Thread.Sleep(1200); if (GetForegroundWindow() != w) { Key(0x87, false); Key(0x87, true); SetForegroundWindow(w); Thread.Sleep(300); }
    return GetForegroundWindow() == w ? w : IntPtr.Zero;
  }
  public static void Close(IntPtr w) { PostMessageW(w, 0x10, IntPtr.Zero, IntPtr.Zero); Thread.Sleep(700); }
  // Pegar con el teclado, como una persona, lo que ya esta en el portapapeles. Milisegundos desde Ctrl+V hasta que el ultimo archivo esta entero y cerrado.
  public static string With = "";
  public static double Paste(string to, int files, long bytes) {
    var b = Window(to); if (b == IntPtr.Zero) return -3; var born = DateTime.UtcNow; Combo(0x56); var t = Stopwatch.StartNew(); double ms = -1;
    while (t.Elapsed.TotalSeconds < 40) {
      // Solo se mira la lista de la carpeta. Abrir el archivo para ver si ya esta frenaba la copia a la mitad, en todos.
      // La fecha del original se pone lo ultimo, al cerrar cada archivo.
      try { long n = 0; int c = 0; bool old = true; foreach (var f in new System.IO.DirectoryInfo(to).EnumerateFiles()) { n += f.Length; c++; old &= f.LastWriteTimeUtc < born; }
        if (c == files && n == bytes && old) { ms = t.Elapsed.TotalMilliseconds; break; } } catch (System.IO.IOException) { } catch (UnauthorizedAccessException) { }
      Thread.Sleep(10); }
    Thread.Sleep(600); Close(b); return ms;
  }
  static List<IntPtr> away = new List<IntPtr>();
  public static int Clear() { foreach (var h in Shown()) if ((GetWindowLongW(h, -16) & 0x20000) != 0) { away.Add(h); ShowWindowAsync(h, 7); } return away.Count; }
  public static void Back() { for (int i = away.Count - 1; i >= 0; i--) if (IsWindow(away[i])) ShowWindowAsync(away[i], 9); }
}
'@
[B]::Init()
if ($SoloClase) { return }
if ($Copia) {
    [B]::With = $Con
    $base = Join-Path $Salida 'copia'; $r = [ordered]@{ modo = $Modo; error = '' }
    try {
        if (-not (Test-Path "$base\listo")) {
            [void](New-Item "$base\grande", "$base\muchos" -ItemType Directory -Force); $azar = New-Object Random 7
            $b = New-Object byte[] (64MB); $f = [IO.File]::Create("$base\grande\uno.bin"); foreach ($i in 1..16) { $azar.NextBytes($b); $f.Write($b, 0, $b.Length) }; $f.Close()
            $b = New-Object byte[] (20KB); foreach ($i in 1..2000) { $azar.NextBytes($b); [IO.File]::WriteAllBytes(("$base\muchos\{0:0000}.bin" -f $i), $b) }
            [IO.File]::WriteAllText("$base\listo", '')
        }
        Add-Type -AssemblyName System.Windows.Forms; [void][B]::Clear(); Start-Sleep 2
        foreach ($q in @('grande', 1, 1GB), @('muchos', 2000, (2000 * 20KB))) {
            $l = New-Object Collections.Specialized.StringCollection; $l.AddRange([string[]](Get-ChildItem "$base\$($q[0])").FullName)
            [Windows.Forms.Clipboard]::SetFileDropList($l); Start-Sleep 1
            $r[$q[0]] = @(foreach ($i in 1..([math]::Ceiling($Veces / 2))) {
                $to = "$base\destino-$($q[0])-$i"; [void](New-Item $to -ItemType Directory -Force)
                [math]::Round([B]::Paste($to, $q[1], $q[2])); Remove-Item $to -Recurse -Force -ErrorAction SilentlyContinue; Start-Sleep 1
            })
        }
    } catch { $r.error = "$_" } finally { [Windows.Forms.Clipboard]::Clear(); [B]::Back(); $r | ConvertTo-Json -Compress | Out-File (Join-Path $Salida "copia-$Modo.json") -Encoding utf8 }
    if ($Copia -and -not $Entero) { return }
}
$todo = [ordered]@{ modo = $Modo; fecha = (Get-Date -Format s) }
function Fotos { $m = @{}; foreach ($p in Get-CimInstance Win32_PerfRawData_PerfProc_Process) { if ($p.Name -ne '_Total' -and $p.Name -ne 'Idle') { $n = ($p.Name -replace '#.*').ToLower(); if (-not $m[$n]) { $m[$n] = @(0.0, 0.0, 0) }; $m[$n][0] += $p.WorkingSetPrivate / 1MB; $m[$n][1] += $p.PercentProcessorTime / 1e5; $m[$n][2]++ } }; $m }
function Repite($nombre, [scriptblock]$que, $n) {
    $r = @(foreach ($i in 1..$n) { , (& $que) }); $todo[$nombre] = @($r | ForEach-Object { , @([math]::Round($_[0]), [math]::Round($_[1])) })
}
try {
    $todo.apartadas = [B]::Clear(); Start-Sleep $Calma
    $a = Fotos; $t = [Diagnostics.Stopwatch]::StartNew(); $so = Get-CimInstance Win32_OperatingSystem; $c = Get-CimInstance Win32_PerfRawData_PerfOS_Memory
    $todo.libre = [math]::Round($so.FreePhysicalMemory / 1KB); $todo.comprometida = [math]::Round($c.CommittedBytes / 1MB); $todo.procesos = $so.NumberOfProcesses
    Start-Sleep $Reposo; $b = Fotos; $s = $t.Elapsed.TotalSeconds
    $todo.programas = [ordered]@{}
    foreach ($k in $b.Keys | Sort-Object) { $antes = if ($a[$k]) { $a[$k][1] } else { 0 }; $todo.programas[$k] = @([math]::Round($b[$k][0], 1), [math]::Round(($b[$k][1] - $antes) / $s, 2), $b[$k][2]) }
    Repite 'carpeta_pequena' { [B]::Open('C:\Windows\Web', '') } $Veces
    Repite 'carpeta_grande' { [B]::Open('C:\Windows\System32', '') } $Veces
    Repite 'mostrar' { [B]::Reveal('C:\Windows\Web\Screen\img103.jpg') } 4
    Repite 'inicio' { [B]::Start() } $Veces
    Repite 'programa' { [B]::Open('C:\Windows\System32\charmap.exe', '') } $Veces
    $a = Fotos; $todo.programas_despues = [ordered]@{}; foreach ($k in $a.Keys | Sort-Object) { $todo.programas_despues[$k] = @([math]::Round($a[$k][0], 1), $a[$k][2]) }
    $todo.comprometida_despues = [math]::Round((Get-CimInstance Win32_PerfRawData_PerfOS_Memory).CommittedBytes / 1MB)
} catch { $todo.error = "$_ ($($_.InvocationInfo.ScriptLineNumber))" }
finally { [B]::Back(); $todo | ConvertTo-Json -Depth 5 -Compress | Out-File (Join-Path $Salida "$Modo.json") -Encoding utf8 }
