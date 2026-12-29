# CPU thermometer

The unmodified, signed AMDFamily17.bin and IntelMSR.bin come from
[PawnIO.Modules 0.2.10](https://github.com/namazso/PawnIO.Modules/releases/tag/0.2.10)
under LGPL-2.1 (see COPYING). The source and build instructions are in
[the matching source tree](https://github.com/namazso/PawnIO.Modules/tree/0.2.10).
The release_0_2_10.zip SHA-256 is
971c7c974c538b62ac020e0442fa99d0423417bfb496dfe9a4a43ccc0abc0e63.
Replace the two modules here and rebuild smooth-shell to relink.

The Rust reader in ../src/pawnio.rs adapts the CPU reader from
[MiniMonitor](https://github.com/davidValades/minimonitor) and
[LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor/tree/825dc3d)
(PawnIo.cs, Mutexes.cs and Amd17Cpu.cs). The reader is under MPL-2.0
(see MPL-2.0.txt). PawnIO is optional. The packaged setup downloads the official signed installer only when needed.

## Shared reader

Shellite installs normally per user. Several accounts can opt into a shared
reader under Settings → Bar → Islands. Installation and removal require
administrator approval. The optional setup verifies the pinned SHA-256 of
[PawnIO Setup 2.2.0](https://github.com/namazso/PawnIO.Setup/releases/tag/2.2.0)
before opening it. Keep the official signed driver selected. An existing driver
is reused. Removing the reader leaves that driver available to other programs.

The only service executable is the embedded shellite-temperature.exe copied to
Program Files. ShelliteTemperature starts with Windows as LocalSystem to access
the driver. It checks the sensor once at startup and blocks between requests.
Interactive users can signal a sample and read a temperature with its timestamp.
The service accepts no register addresses, paths, or executable commands.
A disabled, missing, or incompatible reader leaves Windows telemetry available.
The shell updater does not replace the privileged binary. To upgrade that
component, remove it in Settings and install it again from the new package.

## Validation before release

On a disposable Windows installation, test cancellation, clean setup without
WinGet, setup with an existing driver, and an unsupported CPU. Verify the service
image path and permissions. Sign in as a standard user after restarting Windows,
open the island and check that no elevation is requested. Compare the temperature
with a known reference. Hide the bar and check for idle activity. Remove the reader
from another account with administrator approval and verify the service and its
binary are gone, PawnIO remains, and CPU and memory readings continue.
