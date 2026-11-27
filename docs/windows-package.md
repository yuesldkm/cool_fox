# CGBJ / cool_fox Windows x64 package

Download the `cool-fox-windows-x64-<commit>` artifact from the **Windows x64 package** run in GitHub Actions. Extract the build ZIP inside the artifact and keep its directory structure. The executable is at `target\release\victory.exe`. The package includes the launchers, a configuration template, the license, the source, the build commit, and a changelog with comparison commands.

Use Windows 10 or 11 x64, an AVX2-capable CPU, and a current Direct3D 12 graphics driver with shader model 6.6 and mesh shader support. The launchers require your own Xbox Series dump with `game_scarlett_master.exe` in the selected directory. Keep the dump outside the extracted package and any source checkout.

Open PowerShell in the extracted directory and run:

```powershell
$env:VICTORY_GAME_DIR = 'D:\Games\MyDump'
.\target\release\victory.exe --help
.\target\release\victory.exe config
.\Play-VIctory.cmd
```

Set the path in each new PowerShell session before running the launcher. For direct CLI use, you can also copy `victory.example.toml` to `victory.toml` and set `[paths].game_dir`. Both batch launchers use the environment variable for the title path.

## NVIDIA and experimental settings

For an RTX 4080, start with `Play-VIctory.cmd`. It selects Series X settings and defaults `VICTORY_THIN` and `VICTORY_JOIN_PARTS` to zero. The fork's launcher records missing head and skin meshes with the former option and repeated opening-video frames with the latter on NVIDIA. Its environment overrides remain available for experimenting. The 4 GB launcher uses Series S settings and enables those two options.

The Actions workflow checks the executable's help and configuration output and the launchers' missing-path handling. Workspace tests run without title data. Gameplay, rendering correctness, and performance on an RTX 4080 require a separate hardware test.
