//! Direct queue timestamps (`VICTORY_FRAME_PROFILE=1` or the diagnostics
//! switch `VICTORY_CARD_SPANS=1`). Read and recycle slots after the normal
//! submission fence, without adding a fence wait or splitting submissions.

use std::collections::VecDeque;
#[cfg(feature = "diagnostics")]
use std::sync::Mutex;

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

use super::Host;

/// Submissions stamped before the first stamps are read and used again.
const SPANS: usize = 64;

/// The stamps of one queue's submissions.
pub(super) struct Spans {
    _allocator: ID3D12CommandAllocator,
    _heap: ID3D12QueryHeap,
    _back: ID3D12Resource,
    /// The mapped results, two a submission.
    data: usize,
    lists: Vec<ID3D12CommandList>,
    ticks_per_ms: f64,
    next: usize,
    pending: VecDeque<(u64, usize)>,
    frame: Sums,
    #[cfg(feature = "diagnostics")]
    total: Sums,
    missed: u64,
}

// SAFETY: free-threaded objects and a mapping only read behind a lock.
unsafe impl Send for Spans {}

/// What the stamps read so far add up to.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
struct Sums {
    /// Submissions, ticks the card worked on them, ticks between them.
    count: u64,
    busy: u64,
    between: u64,
    /// Ticks of the longest one, and the last one's end.
    longest: u64,
    last: u64,
}

impl Sums {
    /// A submission that ran from `start` to `end` (card ticks), after those
    /// before it. The start's stamp may be of before the last one's end: the
    /// part before that end is the last one's.
    fn add(&mut self, start: u64, end: u64) {
        if start == 0 || end < start {
            return;
        }
        let start = start.max(self.last);
        let took = end.saturating_sub(start);
        if self.last != 0 {
            self.between += start - self.last;
        }
        self.count += 1;
        self.busy += took;
        self.longest = self.longest.max(took);
        self.last = end.max(self.last);
    }
}

#[cfg(feature = "diagnostics")]
fn legacy() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_CARD_SPANS").is_some_and(|v| v == "1"))
}

fn on() -> bool {
    #[cfg(feature = "diagnostics")]
    if legacy() {
        return true;
    }
    super::profile::on()
}

impl Spans {
    fn collect(&mut self, completed: u64) {
        while let Some(&(fence, slot)) = self.pending.front() {
            // All ones means the device failed. The fence cannot certify a read.
            if completed == u64::MAX || fence > completed {
                break;
            }
            self.pending.pop_front();
            // SAFETY: the slot is inside the persistent mapping, and its
            // timestamp resolve is complete on the queue that owns it.
            let (start, end) = unsafe {
                let at = (self.data as *const u64).add(2 * slot);
                (at.read_volatile(), at.add(1).read_volatile())
            };
            self.frame.add(start, end);
            #[cfg(feature = "diagnostics")]
            if legacy() {
                self.total.add(start, end);
            }
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct Sample {
    pub submissions: u64,
    pub pending: usize,
    pub missed: u64,
    pub queue_ms: f64,
    pub between_ms: f64,
    pub longest_ms: f64,
}

impl Host {
    /// The lists that go in front of and behind a submission about to be
    /// sent to the drawing queue, if stamps are asked for.
    pub(super) fn span_lists(&self, fence: u64) -> Option<[ID3D12CommandList; 2]> {
        if !on() {
            return None;
        }
        let mut made = self.spans.lock().unwrap_or_else(|e| e.into_inner());
        let spans = made
            .get_or_insert_with(|| {
                self.make_spans()
                    .inspect_err(|e| tracing::warn!(error = %e, "no stamps around submissions"))
                    .ok()
            })
            .as_mut()?;
        // SAFETY: a query of this queue's fence. Submits are serialized.
        let completed = unsafe { self.fence.GetCompletedValue() };
        spans.collect(completed);
        if completed == u64::MAX || spans.pending.len() == SPANS {
            spans.missed += 1;
            return None;
        }
        let i = spans.next;
        spans.next = (i + 1) % SPANS;
        spans.pending.push_back((fence, i));
        Some([spans.lists[2 * i].clone(), spans.lists[2 * i + 1].clone()])
    }

    pub(super) fn span_sample(&self) -> Option<Sample> {
        let mut made = self.spans.lock().unwrap_or_else(|e| e.into_inner());
        let spans = made.as_mut()?.as_mut()?;
        // SAFETY: a nonblocking query on the live queue's fence.
        spans.collect(unsafe { self.fence.GetCompletedValue() });
        let last = spans.frame.last;
        let s = std::mem::replace(
            &mut spans.frame,
            Sums {
                last,
                ..Sums::default()
            },
        );
        let ms = |ticks: u64| ticks as f64 / spans.ticks_per_ms;
        Some(Sample {
            submissions: s.count,
            pending: spans.pending.len(),
            missed: std::mem::take(&mut spans.missed),
            queue_ms: ms(s.busy),
            between_ms: ms(s.between),
            longest_ms: ms(s.longest),
        })
    }

    fn make_spans(&self) -> windows::core::Result<Spans> {
        let device = &self.device;
        // SAFETY: plain object creation; lists of one allocator recorded one
        // after the other.
        unsafe {
            let mut heap: Option<ID3D12QueryHeap> = None;
            device.CreateQueryHeap(
                &D3D12_QUERY_HEAP_DESC {
                    Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP,
                    Count: 2 * SPANS as u32,
                    NodeMask: 0,
                },
                &mut heap,
            )?;
            let heap = heap.ok_or_else(windows::core::Error::empty)?;
            let back = self
                .read_back_buffer(16 * SPANS as u64)
                .ok_or_else(windows::core::Error::empty)?;
            let mut data = std::ptr::null_mut();
            back.Map(0, None, Some(&mut data))?;
            let allocator: ID3D12CommandAllocator =
                device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;
            let mut lists = Vec::with_capacity(2 * SPANS);
            for i in 0..2 * SPANS as u32 {
                let list: ID3D12GraphicsCommandList = device.CreateCommandList(
                    0,
                    D3D12_COMMAND_LIST_TYPE_DIRECT,
                    &allocator,
                    None,
                )?;
                list.EndQuery(&heap, D3D12_QUERY_TYPE_TIMESTAMP, i);
                if i % 2 == 1 {
                    list.ResolveQueryData(
                        &heap,
                        D3D12_QUERY_TYPE_TIMESTAMP,
                        i - 1,
                        2,
                        &back,
                        u64::from(i - 1) * 8,
                    );
                }
                list.Close()?;
                lists.push(list.cast()?);
            }
            Ok(Spans {
                _allocator: allocator,
                _heap: heap,
                _back: back,
                data: data as usize,
                lists,
                ticks_per_ms: self.queue.GetTimestampFrequency()? as f64 / 1000.0,
                next: 0,
                pending: VecDeque::with_capacity(SPANS),
                frame: Sums::default(),
                #[cfg(feature = "diagnostics")]
                total: Sums::default(),
                missed: 0,
            })
        }
    }
}

/// The GPU timestamps the title was given since the last frame-rate line:
/// how many, how often a later one was 1 ms or more after the one before
/// (written with another submission), and where the first few lie.
#[cfg(feature = "diagnostics")]
static STAMPED: Mutex<(u64, u64, u64, Vec<usize>)> = Mutex::new((0, 0, 0, Vec::new()));

/// The title's GPU timestamp at `at` was given the value `now` (ticks of 10
/// ns).
#[cfg(feature = "diagnostics")]
pub(crate) fn stamped(at: usize, now: u64) {
    if !legacy() {
        return;
    }
    let mut s = STAMPED.lock().unwrap_or_else(|e| e.into_inner());
    s.0 += 1;
    s.1 += u64::from(now.saturating_sub(s.2) > 100_000);
    s.2 = now;
    if s.3.len() < 64 && !s.3.contains(&at) {
        s.3.push(at);
        tracing::info!(
            address = format_args!("{at:#x}"),
            now,
            "a GPU timestamp of the title"
        );
    }
}

/// The viewports' sizes seen (each said once): whether the title draws its
/// scene at sizes of its choice.
#[cfg(feature = "diagnostics")]
pub(crate) fn viewport(width: u32, height: u32) {
    if !legacy() || width < 1024 || height < 576 {
        return;
    }
    static SEEN: Mutex<Vec<(u32, u32)>> = Mutex::new(Vec::new());
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if seen.len() < 200 && !seen.contains(&(width, height)) {
        seen.push((width, height));
        tracing::info!(width, height, "a viewport of the title");
    }
}

/// For the frame-rate line: what the stamps read since the last one say, per
/// frame, using completed submissions only.
#[cfg(feature = "diagnostics")]
pub(super) fn line(frames: f64) {
    if !legacy() {
        return;
    }
    {
        let mut s = STAMPED.lock().unwrap_or_else(|e| e.into_inner());
        if s.0 > 0 {
            tracing::info!(
                "GPU timestamps the title asked for per frame: {:.1}, in {:.1} groups written at one time",
                s.0 as f64 / frames,
                s.1 as f64 / frames
            );
        }
        (s.0, s.1) = (0, 0);
    }
    let Some(host) = super::host() else { return };
    let mut made = host.spans.lock().unwrap_or_else(|e| e.into_inner());
    let Some(Some(spans)) = made.as_mut() else {
        return;
    };
    // SAFETY: a query on the live direct queue's fence.
    spans.collect(unsafe { host.fence.GetCompletedValue() });
    let last = spans.total.last;
    let s = std::mem::replace(
        &mut spans.total,
        Sums {
            last,
            ..Sums::default()
        },
    );
    let ms = |ticks: u64| ticks as f64 / spans.ticks_per_ms / frames;
    tracing::info!(
        "the card's own stamps per frame: {:.1} submissions, working {:.1} ms, {:.1} ms between them, the longest {:.1} ms",
        s.count as f64 / frames,
        ms(s.busy),
        ms(s.between),
        s.longest as f64 / spans.ticks_per_ms
    );
}

#[cfg(test)]
mod tests {
    use super::Sums;

    #[test]
    fn submissions_add_up_without_counting_anything_twice() {
        let mut s = Sums::default();
        s.add(100, 150);
        s.add(140, 200); // began before the last one ended
        s.add(260, 270);
        assert_eq!(
            (s.count, s.busy, s.between, s.longest, s.last),
            (3, 110, 60, 50, 270)
        );
        // Never written, or nonsense: nothing.
        s.add(0, 0);
        s.add(300, 290);
        assert_eq!(s.count, 3);
        // Whole inside the last one.
        s.add(265, 268);
        assert_eq!((s.count, s.busy, s.between), (4, 110, 60));
    }

    #[test]
    fn a_direct_queue_timestamp_pair_is_read_only_after_its_fence() {
        use windows::Win32::Graphics::Direct3D12::{D3D12_FENCE_FLAG_NONE, ID3D12Fence};
        let Some(host) = super::super::host() else {
            return;
        };
        let mut spans = host.make_spans().expect("direct queue timestamps");
        spans.pending.push_back((1, 0));
        spans.collect(0);
        assert_eq!(spans.pending.len(), 1);
        assert_eq!(spans.frame.count, 0);
        // SAFETY: a private test fence and closed lists from this device.
        unsafe {
            let fence: ID3D12Fence = host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
            host.queue
                .ExecuteCommandLists(&[Some(spans.lists[0].clone()), Some(spans.lists[1].clone())]);
            host.queue.Signal(&fence, 1).unwrap();
            // A null event blocks this test caller until the fence is reached.
            fence.SetEventOnCompletion(1, Default::default()).unwrap();
            spans.collect(fence.GetCompletedValue());
        }
        assert!(spans.pending.is_empty());
        assert_eq!(spans.frame.count, 1);
    }
}
