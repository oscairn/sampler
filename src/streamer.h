// SPDX-License-Identifier: AGPL-3.0-or-later
// The process's one I/O thread ("osc-sampler-io", normal scheduling, never real-time), shared by every
// instance: it decodes ahead into each streaming voice's ring (pcm::Stream, by the rules in core/pcore.h),
// most urgent first, and takes released rings back. The audio thread never waits for it and never takes a
// lock it holds; a voice whose next frames come too late is shed by the core (docs/design.md, "Streaming").
#pragma once
#include <mutex>

#include "../core/pcore.h"
#include "packs.h"

namespace pcmshell {

// What the I/O thread plays for one region (a Stream's source): region frame f is frame start + f of the
// record. Stream frame 0 is region frame `head`; the frames run to `stop`, then kGuardPost zero frames when
// `tail` (a one-shot's end), or back to loopStart at loopEnd when `loop` (a loop too long to keep).
struct StreamSource {
    Record record;
    uint32_t start = 0, head = 0, stop = 0, loopStart = 0, loopEnd = 0;
    bool loop = false, tail = false;
};

// An instance's streams join and leave the thread (main thread). After detach returns the thread no longer
// touches them. The thread starts with the first instance and stops with the last.
void attachStreams(pcm::Stream* streams, uint32_t count);
void detachStreams(pcm::Stream* streams);
// The audio thread's wake: posts the thread if it sleeps (the core records that a ring changed and the shell calls this
// once a block; pcore.h's Stream rules). Never waits, locks or allocates.
void wakeStreams();
// An offline render's wait (the audio thread, through Stream::await, set at attach): blocks until stream frame `frames` of the ring
// is handed over, the thread has nothing more to hand over, or a bound of a few seconds passes. Allocates nothing.
void awaitStream(pcm::Stream& st, int64_t frames);
// Held while freeing what streams read (their sources, records and packs): the thread is between units.
std::unique_lock<std::mutex> holdStreams();
// Tests: stall the thread (it decodes nothing; released rings still come back), wait until it has
// filled every active ring (main thread), its passes that found nothing to do, and the wakeStreams calls.
void stallStreams(bool on);
// Tests: the thread pauses this many microseconds after each unit it decodes (0: no pause), a reader too slow for real time.
void throttleStreams(uint32_t microseconds);
void settleStreams();
uint64_t idleStreamPasses();
uint64_t streamWakes();

}  // namespace pcmshell
