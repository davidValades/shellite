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
(see MPL-2.0.txt). PawnIO itself is installed separately by the user.
