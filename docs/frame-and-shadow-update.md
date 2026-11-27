# Shadows, color, and frame timing

`BUILD-COMMIT.txt` identifies this build. The earlier `7272a4f` screenshots already show color bands. The difference from `7272a4f` to `67014d9` covers material texture residency, pixel shader translation, and matching graphics pipeline formats to the bound targets. Both revisions have the same single-plane presentation path, including its existing 8-bit, RGB10A2, and RGBA16F format choices. The screenshots cover different scenes, so they cannot establish the cause of the jet-ski scene's shadow tiles or color bands.

## Renderer corrections

- `ds_bpermute_b32` now selects a source in the executing lane's own 32-lane half. On GFX10 the guest instruction uses that scope even in wave64. The old wave64 lowering could read the other half and refused the same operation on a host with two 32-lane waves. Checkerboard shadow-mask producers use the operation to read neighboring samples. [Upstream ISA fix](https://github.com/Belobug/VIctory-Belobug-AMD/pull/363)
- Wave32 lowering recognizes an empty-EXEC branch that skips a long jump to the program end. It also follows scalar copies through joins where all inputs agree. A branch with side effects or a changed scalar is kept. This gives some cascade shadow shaders a path to an exact cross-half reduction on NVIDIA. The tests exercise both empty-EXEC handling and the flow of a result from lane 40 to lanes 0–31. [Upstream cascade investigation](https://github.com/avatarmanz/VIctory-7900XTX/pull/82)
- Pixel shaders carrying the guest's depth-before-shader mode now declare early depth/stencil in DXIL when their outputs permit it. This prevents occluded pixels from writing unordered outputs before a late depth or stencil rejection. Output shaders that write depth, stencil, or sample coverage retain their required ordering. [Upstream depth/stencil fix](https://github.com/fxceless/victory-fork/pull/907)
- A named `CS_BakeACESWithGamutCompressLUT` pipeline joins the existing early queue for scene inputs. This reduces the chance of missing a color LUT bake during a cold launch. The profiler logs when a prioritized input pipeline is unavailable. Whether this bake affects the reported color bands remains open. [Upstream banding report](https://github.com/fxceless/victory-fork/issues/1203)

The shader defects above have synthetic regression tests. The remaining visible bands could originate in a source buffer, a color LUT, a view's linear or sRGB interpretation, or later lighting and post-processing. The next step for that scene is to find the first wrong buffer. This build keeps the prior material fixes and Series X launcher defaults, including the existing ambient, texture guard, and asynchronous submission settings.

## Work removed from the CPU path

- Recording uses the resolved PSO again for the draw or dispatch's bookkeeping, including its decision about whether guest writes invalidate an indirect batch. Previously the same successful draw or indirect command could resolve the same PSO twice. The texture prefetch frame marker also avoids a shared atomic write on subsequent draws of the same frame.
- Compute shader name scans are cached per shared shader container. Pipeline workers wake the recording threads waiting on that pipeline. Rendering work, texture readiness checks, and barriers continue to run for the affected commands.

## Reproduce and profile on Windows

Extract this ZIP in a new folder. For an FPS comparison, warm both builds first and use the same save, camera, resolution, driver, and launcher. Shader changes naturally make the first run compile new translations. Measure the same few seconds with profiling disabled, then repeat with profiling enabled to see where the time goes.

```powershell
Get-Content .\BUILD-COMMIT.txt
$env:VICTORY_GAME_DIR = 'D:\Games\MyDump'
$env:VICTORY_FRAME_PROFILE = '1'
$env:VICTORY_LOG = 'warn,victory_gpu::frame_profile=info'
& .\Play-VIctory.cmd 2>&1 | Tee-Object .\victory-frame-profile.log
```

Each `frame profile` row reports the time between host presents, CPU draw/dispatch and barrier recording, submission lock and preparation, fence waits, copy-back, texture refreshes and queue passes, shader and PSO creation, pacing, and DXGI present. It includes shader and PSO cache activity, texture bytes read and queued, VRAM usage and budget, and system commit headroom. CPU scopes overlap across threads and within nested calls. When the GPU is queued ahead, its completed timestamps can be reported a frame later. `gpu_pending` and `gpu_missed` show how complete the sample is. The direct queue timestamps cover the normal submitted lists. Separate copy work can contribute to the reported gaps or CPU waits.

Use the regular binary for frame timing. The included diagnostics executable can identify the pass that first produces the bad image. In a separate capture run, set `VICTORY_CAPTURE` to a local directory, `VICTORY_CAPTURE_FRAMES` to a frame number from the profile log near the problem, and `VICTORY_DUMP_TARGETS=1` for that frame's surfaces. In a fresh package directory, copy `target\diag\victory.exe` to `victory-3d-rtx-pareto-residency.exe` to select it with the same launcher. Remove that copy to return to the regular executable.

For the porch repro, keep the frame number, the first target that shows the color bands, the shadow-mask and atlas formats, and the pass name or shader hash. Keep game files and render target dumps local. Frame profile rows, failure hashes, and target metadata are enough to compare the next run.
