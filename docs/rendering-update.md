# CGBJ rendering update

This build follows the Windows x64 baseline at `7272a4f`. The ZIP's `BUILD-COMMIT.txt` identifies the exact revision. For the initial launch, use the Series X launcher and its existing NVIDIA settings.

## Changes

- Small placed textures now use their actual size, up to 4 KiB, when deciding whether a new view replaces an old one. Adjacent tint palettes can remain bound together. The partial-upload path also keeps the last staged fingerprint when an all-zero partial read leaves the staging buffer alone. These fixes can restore material inputs that were missing or stale. The baseline already captured readable pages when `VICTORY_TEXTURE_NO_WAIT=1` missed the remapping lock. [Palette investigation](https://github.com/fxceless/victory-fork/issues/923#issuecomment-7173284806) · [Upstream partial upload](https://github.com/fxceless/victory-fork/pull/1392)
- Sparse texture views use a contiguous run of initialized resident mips. Descriptor refreshes now follow changes to the whole resident mask. The view keeps its resource-relative minimum LOD where the selected run permits it. The bindless texture queue sorts only the retries and new entries it can serve, keeping its existing order. These changes target zero samples from unmapped mips and CPU work in a backed-up queue. [fxceless texture queue and residency work](https://github.com/fxceless/victory-fork/pull/1031)
- The ordered pixel-section lowering seeds distinct wave and collision IDs so a wave with an empty execution mask can leave the synthetic wait. This uses the existing rasterizer-ordered view lowering. Other unsupported SGPRs still report a translation failure. Computed constant table loads also omit instruction bytes from host shader constants, with the prefix retained for a fixed load that references it. [POPS translation](https://github.com/fxceless/victory-fork/pull/215) · [Wave-ID correction](https://github.com/Marvisak/VIctory/commit/7ac1f54d) · [Constant tables](https://github.com/Marvisak/VIctory/commit/e04c0781)
- Graphics PSOs now get cached variants for mismatched float and normalized RTV formats. The variant takes the formats from the actual host RTVs and keeps the declared depth, stencil, blend, and input state. This addresses cases such as an HDR pass declaring `R10G10B10A2_UNORM` while drawing into `R11G11B10_FLOAT`. Set `VICTORY_TARGET_VARIANTS=0` for a comparison run. [Leafy RTV format variants](https://github.com/101Leafy/victory-leafy/commit/6d5b4dc7)
- The depth-bounds test uses a WARP-compatible depth state and binds both descriptor heaps for its directly indexed signature. The indirect tests now check exact charges under the current default in which an oversized record leaves the remaining budget available to later records. These changes are to the test fixtures. [Belobug depth-bounds fixture](https://github.com/Belobug/VIctory-Belobug-AMD/pull/328)

## What the logs can distinguish

- The PS_PedTex permutations in issue #923 use the POPS collision-wave SGPR. Other reports on the same issue show valid geometry in the normal buffer with black base color, or dark faces with no skin-shader error in the log. On this build, a `shader does not translate` line provides the shader stage, hash, and offset. Skin geometry that draws with bad color needs a separate texture or lighting diagnosis. [Issue #923](https://github.com/fxceless/victory-fork/issues/923)
- The existing ambient constant is a diffuse-light approximation. The BVH builder and trace/resolve passes determine what ray-traced lighting can contribute. A dark backlit face, a black sky, fog, and exposure may involve different passes. The baseline already has pixel quad reads and cube gradient work. RTX 4080 validation is needed to identify which scene failures the new texture and target-format fixes address. [Indirect lighting investigation](https://github.com/fxceless/victory-fork/issues/512) · [DexNom Radeon renderer work](https://github.com/DexNom/VIctory/commit/921d8d3b)
- Slots `0x1c8` and `0x218` return an unsupported result. The warning now records frame, likely pipeline kind, and size fields from the loose descriptor. Leafy has an opt-in implementation for the compute slot; graphics register and input-layout decoding remain incomplete. The warnings alone cannot identify the scene or pass that used those calls. [Leafy loose pipeline investigation](https://github.com/101Leafy/victory-leafy/commit/96fa23ba)
- The view-heap warning now includes the actual backed title range, host capacity, and dynamic slot reserve. Title descriptors that exceed the directly indexed range can still read null. Table-based bindings can rebuild their views. The port 1 warning is a fallback to a copied buffer when zero-copy placement fails. The host memory warning records physical availability, commit headroom, and the commit limit. At roughly 4 GiB of available commit the existing residency policy can limit speculative texture work, and tighter limits apply as headroom falls. Frame timing and upload counters show which of these paths is costly in a given scene.

## Compare on Windows

Extract the new ZIP in a separate folder. Open PowerShell there, then run:

```powershell
Get-Content .\BUILD-COMMIT.txt
$env:VICTORY_GAME_DIR = 'D:\Games\MyDump'
$env:VICTORY_LOG = 'info'
.\target\release\victory.exe config
& .\Play-VIctory.cmd 2>&1 | Tee-Object .\victory-render-test.log
```

Keep the same save, resolution, driver and launcher settings across runs. Compare the same cutscene in both builds after each has had a warm-up run. Record the scene, frame time, draw count, and whether skin geometry is absent or visible with the wrong color. Keep the renderer log, especially shader or pipeline refusals, texture-queue and refresh timing lines, and warnings about descriptor capacity and commit headroom. For a repeatable black-material case, try a separate run with only `VICTORY_TEXTURE_NO_WAIT=0` and record whether it changes the symptom and frame time.

Keep game data, shader dumps, and render targets local. Text timestamps, shader hashes, counts, and timing lines are sufficient for an initial comparison.
