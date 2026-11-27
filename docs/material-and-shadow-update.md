# Skin materials and tiled lighting

`BUILD-COMMIT.txt` identifies this package. Use the same save, resolution, and camera angle for comparisons. The outdoor porch is the reference for existing vegetation, ground detail, and environment lighting. The garage repro shows the same broad staircase pattern across the ground at about 81 ms per frame and 8,012 draws. The canopy and entrance are also unusually dark. Their first incorrect render pass still needs to be located.

## Rendering changes

- **Shared skin bake.** A decoration pixel shader reads texture indices from one constant buffer and a structured buffer of 304-byte records. Its baked material can survive for the whole session. The ordinary streaming queue could leave those inputs pending when the draw runs. VIctory now reads the bound records, prioritizes their named inputs, and publishes the views after the synchronous copy finishes. The upload allowance uses actual DXGI headroom, leaves 5% of the reported GPU budget free, and keeps the host commit guard. This addresses a missing source for the bake. Inspect the sampled view counts and compare multiple NPCs in the same scene to determine whether it addresses their black facial skin. `VICTORY_BAKE_SOURCES=0` selects the original queue. [Skin investigation](https://github.com/fxceless/victory-fork/issues/923) · [Bake inputs](https://github.com/fxceless/victory-fork/pull/1264) · [DXGI headroom](https://github.com/fxceless/victory-fork/pull/1422)
- **Indirect tiled lighting.** The previous clamp dropped work after 65,535 X groups on hosts such as NVIDIA. Two known lighting shaders walk independent 8×4 tile lists that can exceed that count. Their single-record indirect calls now issue legal chunks with the original logical group IDs and one combined budget charge. The continuation count stays on the GPU. The `tile_tail_groups` profile field reports how many groups beyond the old limit completed in the sampled submissions. This fixes the loss of those tiles. The garage canopy and porch stairs need matched gameplay comparisons to identify which artifacts came from that loss. `VICTORY_DISPATCH_SPLIT=0` selects the original clamp for comparison. [Upstream tile investigation](https://github.com/fxceless/victory-fork/pull/834)
- `7272a4f` already showed color bands in the supplied screenshots. `67014d9` changed texture residency and pipeline format matching. `a7c0a1b` added GFX10 lane and cascade-shadow lowering fixes and frame timing. This package retains those changes. The new fixes leave the launcher’s ambient settings, presentation format selection, shadow comparisons, and texture guard defaults as configured by the existing Series X launcher. [Previous rendering report](rendering-update.md) · [Previous shadow report](frame-and-shadow-update.md)

## Frame timing

The CPU readback merge now handles a contiguous piece without allocating an interval vector when no later CPU writes overlap it. In a synthetic 500,000-piece benchmark, preparing non-overlapping ranges took 20.0 ms before and 3.9 ms after, with 500,000 fewer allocations. The overlapping case took about 27 ms in both versions. Gameplay FPS needs measurement on the RTX 4080. `bake_upload_ms` measures the synchronous bake scope, including any fence wait. CPU scopes can overlap with one another. GPU timestamps and `tile_tail_groups` can arrive a few frames later because they come from completed submissions.

Enable logging in PowerShell in the extracted package folder. Point `VICTORY_GAME_DIR` to the directory containing your local `game_scarlett_master.exe`.

```powershell
$env:VICTORY_FRAME_PROFILE = '1'
$env:VICTORY_LOG = 'warn,victory_gpu::frame_profile=info,victory_gpu::bake_sources=info,victory_gpu::tile_dispatch=info'
cmd.exe /d /c '.\Play-VIctory.cmd 2>&1' | Tee-Object -FilePath .\victory-render.log
```

For the two scene comparisons, keep 30–60 seconds of profile rows around the porch and garage. Include the `decoration bake source views` rows, `tile_tail_groups`, shader translation warnings, and any failed pipeline hashes. A positive continuation count confirms that the build restored tile work around that frame. If the artifacts persist, comparing the first affected shadow mask and lighting accumulation target can locate the remaining fault. Keep render target dumps local and share only pass names, formats, frame numbers, and log excerpts. The diagnostics binary and capture settings are described in the [previous shadow report](frame-and-shadow-update.md).

The startup line beginning with `title` shows the save storage location. If progress appears reset, compare that line with the previous working build and check the configured data directory before moving any saves. Windows `joy.cpl` can confirm whether the controller is visible to Windows. In the game window, **Z** tests the built-in mapping for LT.
