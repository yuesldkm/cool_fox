# Shader cache consistency and cold startup

The same `a7c0a1b` executable produced two different results on the RTX 4080. The shared cache launch had severe posterization and dark facial materials. A separate `cache-old-test` launch started black and then showed much smoother car, road, and environment colors after compilation. The character's head surface was missing while the eyes, teeth, and hat still drew. This records a difference across launches and establishes that `a44cdb8` is unnecessary to reproduce the posterization. The result does not identify a corrupt cache entry or a particular head shader.

## What the source confirms

- Both launchers defaulted to `%LOCALAPPDATA%\VIctory\cache-pareto`. The 4 GB launcher also replaced an explicit `VICTORY_CACHE_DIR` value. The program caches translated shaders under `shaders` and compiled host pipelines and early and slow compilation lists under `pipelines`. Its writable title storage uses the separate configured `data_dir`.
- Running the actual fingerprint calculation on both source revisions gave `c1fa2f26866e…` for `a7c0a1b` and `e7fb0ef39697…` for `a44cdb8`. This isolates the two versions' translated DXIL even when the directory is the same. The host pipeline library can reuse entries with matching shaders, root signature, and graphics state. The early and slow lists can influence startup compile order across versions.
- Both releases could drop a known one-time color LUT or skin bake once the frame's shared wait budget ran out. Compiling that pipeline later cannot undo the missed dispatch. A head shader can also be rejected during translation or host pipeline creation. The new audit distinguishes those cases and tags a requested `PS_PedTex` permutation when its name is present in the container. [Earlier posterization observations](https://github.com/fxceless/victory-fork/issues/1203) · [Face shader investigation](https://github.com/fxceless/victory-fork/issues/923)

## Changes in this build

- Known early scene inputs, including the color LUT and the recognized character bakes, wait for their worker's compile result even after the shared budget is exhausted. Other draws retain their existing budget. Cold startup can spend more time compiling before these inputs are drawn. Use `VICTORY_SCENE_INPUT_WAIT=0` for a targeted comparison in this build.
- Translated shader records carry a versioned integrity check. Content damage is detected even when record lengths still parse. A cache publication failure uses the successfully translated shader from memory so a disk error cannot drop its draws. The key now uses the shader translator's build-generated list of settings, the selected adapter's capabilities, the profile, and the tile split switch. `VICTORY_DISPATCH_SPLIT=0` selects the original group ID lowering and indirect dispatch behavior.
- The launchers use a new `cache-pareto-v2` default and honor an explicit cache directory. The Series X, NVIDIA, and material settings and the renderer changes from `a44cdb8` are retained. The two earlier cache directories and existing saves can be kept for comparison. Use the helper below to avoid an inherited cache setting in the current shell.

## Compare the same scene

Open PowerShell in the new package. Point `-GameDir` at the folder with your local `game_scarlett_master.exe`. Run this twice, quitting the game completely after the first pass. The first run starts an isolated cache. The second uses the same new cache. Pick a fresh `RunId` if you want another cold launch. Both runs keep the same save location.

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\Test-VIctoryCache.ps1 -RunId garage -GameDir 'D:\Games\MyDump'
```

The helper prints the path and SHA256 of the binary the launcher will actually run. A loose `victory-3d-rtx-pareto-residency.exe` takes precedence in the Series X launcher. `BUILD-COMMIT.txt` alone identifies the package. `-Inspect` reports the resolved paths and binary without launching the game. `-LauncherDefaults` removes inherited VIctory overrides for that launch while keeping the game path, config file, and save location. Try it independently after the cache comparison.

The helper also accepts `-PackageDir` to select an older extracted package and `-SeedFrom` to test a copy of an earlier cache. Choose a new `RunId` for each seed. It copies the derived shader entries and host pipeline files to an isolated folder. VIctory rebuilds the image cache during normal startup. The original cache paths are read only during this operation. A seed supplies DXIL hits only to a matching translator version and settings. The machine's NVIDIA and Windows caches are separate from these folders.

The report includes shader hashes, DXIL hashes, face shader tags, and pipeline outcomes. At the garage, save one screenshot after startup settles in each run and keep the two reports. Lines containing `PS_PedTex shader requested`, `shader does not translate`, `title pipeline result`, `host pipeline cache result`, or `shader cache write failed` are enough for a first comparison of the missing head. A successful shader translation is distinct from a successful host pipeline and a visible draw. Hardware testing is still required for the head, shadow edges, and persistent color.

## Near and far on the same NPC

Use the helper with `-RunId garage-trace -DrawTrace` to select the diagnostics executable and start a separate cache check. After compilation settles, face the same NPC from far enough away to see the head. Hold **F8** in the game window until the console prints `F8 draw trace armed`. Move close without changing the viewing direction, then repeat when the head disappears or turns black. Each key press records one text listing in the printed trace folder. Keep the two corresponding screenshots and the two `frame-*-ops.txt` files.

```powershell
.\scripts\Compare-VIctoryDraws.ps1 -Far 'path\to\far\frame-1200-ops.txt' -Near 'path\to\near\frame-1325-ops.txt'
```

The comparison lists changed draw counts, shader hashes, bound color formats, selected pipeline variant keys, draw arguments, and recorded drop reasons. The selected variant matters when the same shaders are used with different color targets. Use `-Shader` to filter to a candidate hash. The full frame includes other objects and cannot assign a changed draw to the NPC by itself. A GPU indirect command in the listing can still have zero visible groups. The trace helps decide whether to inspect the close-range pipeline, its culling arguments, or the material bindings. If geometry appears in the depth and normals of a local capture while the face is black, inspect the material inputs for that draw. `VICTORY_LIST_SLOTS` can record texture slot state for specific shader hashes in a follow-up trace.
