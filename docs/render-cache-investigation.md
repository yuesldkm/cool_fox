# Shader cache consistency and cold startup

## Follow-up to `887d15d` on RTX 4080

The daytime gas station and sunset shots are the visual baseline for this update. In the evening shots, the same scene can contain a correctly colored face beside a black one. A separate NPC has colored noise over an intact face. Those observations support checking individual material inputs in addition to the scene's lighting.

### Source fixes

- BCPack applies channel rotation only in BC7 modes 4 and 5. The regression fixture could trip a shift overflow in the previous decoder, and the test also checks the packed color bits. All 512 entries in the shipped control table already use valid rotation bits, so the stock table rules out this bug as the cause of the captured rainbow faces. [Upstream decoder change](https://github.com/DoubleGhosty/cool_fox/commit/e7a40a4)
- The shader translator sign-extends a 16-bit low-word result when the SDWA instruction specifies it. Previously a result of −1 became `0x0000FFFF` in a 32-bit consumer. The D3D12 regression checks sign extension, zero padding, preserving the previous word, and high-word placement. Whether a broken material or lighting pass uses this instruction is still open. [Upstream translator change](https://github.com/DoubleGhosty/cool_fox/commit/e7a40a4)
- Aliased texture copies keep their source resource alive until the copy has been recorded. The lifetime test releases the source through the guest interface while the copier still holds it. [Upstream aliasing change](https://github.com/fxceless/victory-fork/pull/1336)
- In-place graphics memory now tracks direct Windows placeholder reservations as well as console-style 64 KiB reservations. The Windows test places the physical slices in address order even when the title maps the second half first. This addresses an input placement issue discussed upstream for blendshape initialization. [Upstream memory change](https://github.com/DoubleGhosty/cool_fox/commit/46714eb)
- The idle texture sweep wraps when its cursor runs out of entries. A pending mip or fingerprint retry keeps its own schedule when VRAM becomes available. Both paths have tests for the previously stuck state. [Upstream residency changes](https://github.com/DoubleGhosty/cool_fox/commit/ebf9299)

### Lighting and compute passes

With the native ray-tracing builder off, the standard launcher uses `VICTORY_AMBIENT=constant:0.8`. That resolve uses depth and a constant value, so it cannot reconstruct the scene's probe lighting. Three earlier frame traces recorded the probe resolve with matching 2560×1440 input and output dimensions. They establish that the guest dispatch was recorded. We still need GPU evidence for the light it produced and for the contributions from direct lights, shadows, and tone mapping. The F8 trace now reports whether the ambient fallback ran, and records compute dispatches whose resource binding failed after pipeline creation. The existing exposure and lighting settings are retained. [Ray tracing and ambient implementation](https://github.com/yuesldkm/cool_fox/blob/codex/cool-fox-windows-build/docs/fork-ray-tracing.md)

| Reported hash | What upstream traced | Status in this build |
|---|---|---|
| `02384a60fda6f2d0` | `CS_DefragHeap_ComputeRelocations`, a face-data relocation pass in a 128-thread group | The Wave32 translation remains unsupported. Upstream reports include successful dispatches with faces still dark and a separate lowering that failed driver testing. [Face dispatch report](https://github.com/DoubleGhosty/cool_fox/issues/67) · [Lowering report](https://github.com/SrGoes/vai-funcionar/issues/30) |
| `5dc3b25986622949` and `6f225b641c5b0708` | `CS_TransmissionVolumetrics_Tiled` and `CS_TransmissionVolumetrics_Tiled_LocalLights` in the water shading pipeline | The earlier Wave32 route was removed upstream after it produced flickering rectangles. The newer exact implementation depends on paired-lane lowering absent here. The two shaders remain unresolved on Wave32. [Water artifact report](https://github.com/DoubleGhosty/cool_fox/issues/50) · [Paired translation](https://github.com/fxceless/victory-fork/commit/e3307c7) |

### Timing

The constant ambient resolve does not read the estimator's radiance samples. It now omits those two extra dispatches while retaining the guest's radiance dispatch and its UAV ordering. Tiled copies reuse row offsets for aligned mips contained in one tile. With identical output checksums across four synthetic mip chains, the median CPU copy time from 11 paired runs improved from 1.48 to 0.82 µs for 64-wide BC7 and 41.4 to 35.4 µs for 257-wide RGBA. Larger BC7 chains showed no consistent improvement. These are Linux CPU measurements, with the benchmark available as `cargo run --release --locked -p victory-formats --example texture_copy_bench`. RTX 4080 gameplay frame time, daytime visual parity, and the remaining nighttime and NPC symptoms require hardware comparison. [Upstream row-run benchmark](https://github.com/DoubleGhosty/cool_fox/commit/14f4bea)

Use an isolated `RunId` for each executable and compare after the pipelines have settled. The profiling report includes frame time, sampled direct-queue GPU time, CPU recording and wait scopes, pending pipelines, texture uploads, and VRAM. CPU scopes can overlap. Keep one daytime control and capture the dark scene under the same settings. The `-DrawTrace` run can also capture one frame with a working and a broken NPC together. It prints both the report path and the F8 trace folder. Leave `VICTORY_GPU_TIMING` unset for the FPS comparison because it changes submission timing.

## Earlier cache investigation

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

## Partial texture uploads

The five RTX 4080 traces contain different views and include uneven amounts of command recording. They do show recurring results.

- Frames 5242 and 5249 recorded the mesh/pixel pipeline `4f23fd8d99482703` / `6b6db9f1a526daeb` and pixel shader `c8df7216c69cecbd`, which failed descriptor-size translation in earlier upstream reports. Frames 5242, 5249, and 5329 also recorded `5ad3a82b1c3cc63a`. The corresponding size-only lowering and structured-view meshlet-culling support are already in this fork. Shader translation and host recording succeeded for these calls. The traces omit the GPU-generated work counts and the pixels each draw covered. [Upstream renderer reports](https://github.com/Marvisak/VIctory/issues/1528)
- The three larger traces each recorded cascade shader `f133e35efed2a48a` and both tiled-lighting dispatches. Those traces also show compute translation failures for `5dc3b25986622949` and `6f225b641c5b0708`. All five show a failure for compute `02384a60fda6f2d0`. The per-run text log contains the translation error and code offset. One indexed draw in frame 5329 waited for a pipeline variant that was recorded later in the same trace. The generic `DROPPED being made` lines omit shader hashes and can include intentionally omitted ray passes.
- The no-wait first-upload fallback here already copies readable pages and requeues short reads. It counts successfully copied pages regardless of their color values. The upstream change also fills a never-initialized texture after a failed whole read, using a mapped-page copy and testing its bytes for a nonzero value. Both paths preserve previously filled data on a subsequent failed unlocked read. The fork's POPS lowering and the smaller head range for packed tint-palette views were already in place. [Skin investigation](https://github.com/fxceless/victory-fork/issues/923) · [Upstream partial upload change](https://github.com/fxceless/victory-fork/commit/83a5593b66c201b34e5e24e79019920fa1b17702)
- The fork already selects a contiguous initialized mip run and uses a nearby resident mip if the requested run is absent. The upstream sampling change has the same goal. Its queue ordering and tile-mapping batching are separate performance changes. [Resident mip selection and WARP check](https://github.com/fxceless/victory-fork/pull/1031)

### Correction

After a partial unlocked read, the renderer used a second look at the mapping to decide which mips to publish. A page mapped between the two operations could make a mip appear ready even though its staging bytes were still placeholder zeros. The reader now tracks the byte ranges it actually copied. The upload exposes detiled mips backed by those ranges and retries a now-mapped mip that the read missed. A later complete read also refreshes residency when the new bytes are valid zeros and the digest is unchanged. A Windows test reproduces this order using reserved and committed pages and checks that mip 0 stays hidden until it is read.

Compute drop lines now identify the shader hashes, operation, pipeline key, and actual skip or failure reason. The launcher still uses Series X and the same NVIDIA settings. The translator and shader-cache record format are shared with `24351ad`. The change addresses a texture residency defect. The quality of the final face, character geometry, exposure, and shadow edges needs a matched gameplay check.

### Compare image quality

Use separate directories for the two ZIPs, the same save and resolution, and the same spot and camera angle. Warm each isolated cache before taking the screenshots. Use the existing cache helper with distinct run IDs to keep the caches independent. For the face, capture the same character at the same distance in both builds and check whether the skin is visible and textured. For shadows and colors, compare the same frame composition at the garage or porch, with the same time of day if possible. The new run log reports `partly mapped upload missed a now-mapped mip` if it encountered the corrected path. This is evidence that the guard ran. The screenshots show its effect on the scene.
