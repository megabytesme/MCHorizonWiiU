# gx2-mem1-probe: Cafe OS MEM1 Ownership & Capacity Verification

Host C + Rust verification harness and Cafe OS MEM1 capacity reference for
`wiiu/loading_host/world_scale.{c,h,rs}`.

## Root Cause of Physical `w1-t2` `result=unverified_arena`

Disassembly of `libwut.a` (`gfx_heap.o:GfxHeapInitMEM1`) proves:

1. `base_mem1 = MEMGetBaseHeapHandle(MEM_BASE_HEAP_MEM1)` (`'FRMH'`, `0x46524D48`)
2. `MEMRecordStateForFrmHeap(base_mem1, 0x123DECAF)`
3. `size = MEMGetAllocatableSizeForFrmHeapEx(base_mem1, 4)`
4. `ptr = MEMAllocFromFrmHeapEx(base_mem1, size, 4)`
5. `sGfxHeapMEM1 = MEMCreateExpHeapEx(ptr, size, 0)` (`'EXPH'`, `0x45585048`, `flags = 0`)

`GfxHeapInitMEM1` never calls `MEMSetBaseHeapHandle(MEM_BASE_HEAP_MEM1, sGfxHeapMEM1)`.
On real Cafe OS `coreinit.rpl`, `MEMGetArena(handle)` inspects `sBaseHeaps[]`, so
`MEMGetArena(sGfxHeapMEM1)` does not return `MEM_BASE_HEAP_MEM1` (`0`) (whereas Cemu 2.6
HLE classifies `MEMGetArena` by virtual address range `0xF4000000..0xF6000000`).

`world_scale.c` now proves Cafe OS MEM1 ownership without trusting raw virtual addresses
or `MEMGetArena(child_heap)`:

- `base_mem1 = MEMGetBaseHeapHandle(MEM_BASE_HEAP_MEM1)` has `tag == MEM_FRAME_HEAP_TAG`
  and valid `[base_start, base_end)` (`<= 32 MiB`).
- All 4 WHB display surfaces (`tv_color`, `tv_depth`, `drc_color`, `drc_depth`) are
  live, pairwise distinct, inside `[base_start, base_end)`, and share identical
  `contain = MEMFindContainHeap(display[i]->image)`.
- Resolves `owner` (`MEM_EXPANDED_HEAP_TAG`), verifies `MEMFindParentHeap(owner)` is
  `base_mem1` (or `NULL` on HLE stubs, rejecting any non-`base_mem1` parent), proves
  `owner` header and `[owner->dataStart, owner->dataEnd)` lie strictly inside
  `[base_start, base_end)`, and proves all 4 WHB display surfaces lie inside `owner`.
- Enforces render-thread-only + `ProcUIIsRunning() && ProcUIInForeground()` for all
  `flags = 0` heap operations, and registers flanking `PROCUI_CALLBACK_RELEASE`
  callbacks (`priority = 150` and `50` around WHB's `100`) to restore WHB attachments,
  drain GPU (`GX2Flush` + `GX2DrawDone`, `retired >= submitted`), and `MEMFreeToExpHeap`
  all owned slots before `GfxHeapDestroyMEM1()`.

## Running Host + PowerPC Checks

```bash
source /var/tmp/mchorizon-rc70-toolchain-1.1.1/environment.sh
bash wiiu/diagnostics/gx2-mem1-probe/check-host.sh /var/tmp/antigravity-phase2-20261205/source
```
