// SPDX-License-Identifier: AGPL-3.0-or-later
#include "streamer.h"

#include <algorithm>
#include <atomic>
#include <chrono>
#include <condition_variable>
#include <thread>
#include <vector>

#ifdef _WIN32
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX  // windows.h would define min and max as macros
#include <windows.h>
#include <climits>
#elif defined(__APPLE__)
#include <dispatch/dispatch.h>  // macOS has no unnamed POSIX semaphores
#include <pthread.h>
#else
#include <pthread.h>
#include <semaphore.h>
#include <cerrno>
#endif

namespace pcmshell {

namespace {

struct Service {
    std::mutex lock;  // held by the thread for one pass or one unit; by main threads to attach, detach and free sources
    std::vector<std::pair<pcm::Stream*, uint32_t>> sets;
    std::thread thread;
    bool running = false;
    std::atomic<bool> stall{false};
    std::atomic<uint64_t> idle{0};  // passes that found nothing to do
    std::atomic<uint64_t> wakes{0};  // wakeStreams calls (the tests count them)
    // With nothing to do the thread sleeps on a semaphore, posted by whoever turns `sleeping` off: a post is counted, so
    // one made before the thread waits is not lost, and posting never blocks (wakeStreams).
    std::atomic<bool> sleeping{false};
    // An offline render's audio thread waits for frames (awaitStream) on `done`, notified after each unit the thread hands over.
    std::mutex doneLock;
    std::condition_variable done;
    std::atomic<int> waiters{0};
    std::atomic<uint32_t> throttle{0};  // tests: microseconds the thread pauses after each unit
#if defined(_WIN32)
    HANDLE sem = CreateSemaphoreW(nullptr, 0, LONG_MAX, nullptr);
    void post() { ReleaseSemaphore(sem, 1, nullptr); }
    void wait() { WaitForSingleObject(sem, INFINITE); }
#elif defined(__APPLE__)
    dispatch_semaphore_t sem = dispatch_semaphore_create(0);
    void post() { dispatch_semaphore_signal(sem); }
    void wait() { dispatch_semaphore_wait(sem, DISPATCH_TIME_FOREVER); }
#else
    sem_t sem;
    Service() { sem_init(&sem, 0, 0); }
    void post() { sem_post(&sem); }
    void wait() { while (sem_wait(&sem) && errno == EINTR) {} }
#endif
};
Service& service() { static Service* s = new Service; return *s; }  // never destroyed: no thread to join at exit

int64_t segEnd(const StreamSource& s) { return s.loop ? s.loopEnd : s.stop; }

// Frames the next unit hands over: the rest of the block holding the next frame (up to the loop's end or the stop),
// or up to 1,024 zero frames of a one-shot's tail.
int64_t unitFrames(const pcm::Stream& st, const StreamSource& s) {
    if (st.ioAt < segEnd(s)) {
        const uint32_t b = s.record.info.block_size, g = s.start + uint32_t(st.ioAt);
        return std::min<int64_t>(b - g % b, segEnd(s) - st.ioAt);
    }
    return std::min<int64_t>(st.ioZeros, 1024);
}

void produce(pcm::Stream& st, const StreamSource& s, int64_t n, Decoder& d) {
    const uint32_t c = s.record.info.channels;
    const int64_t w = st.written.load(std::memory_order_relaxed);
    bool fin = false;
    if (st.ioAt < segEnd(s)) {
        const uint32_t b = s.record.info.block_size, g = s.start + uint32_t(st.ioAt), at = g % b;
        const int32_t got = decodeBlock(s.record, g / b, d);  // a block that does not decode plays silence
        if (got < 0) { st.ioDone = true; return; }  // it cannot be read: nothing more comes, and the voice is shed as late
        for (int64_t k = 0; k < n; ++k)
            for (uint32_t ch = 0; ch < c; ++ch) st.ring[((w + k) % pcm::kStreamFrames) * c + ch] = int64_t(at) + k < got ? d.ch[ch][at + k] : 0;
        st.ioAt += n;
        if (s.loop && st.ioAt == s.loopEnd) st.ioAt = s.loopStart;
        else if (!s.loop && st.ioAt == s.stop && !s.tail) fin = true;
    } else {
        for (int64_t k = 0; k < n; ++k)
            for (uint32_t ch = 0; ch < c; ++ch) st.ring[((w + k) % pcm::kStreamFrames) * c + ch] = 0;
        fin = (st.ioZeros -= n) <= 0;
    }
    st.written.store(w + n, std::memory_order_release);
    if (fin) st.ioDone.store(true, std::memory_order_release);  // after the frames: a waiter that sees it has all of them
}

// Tells the offline waiters (if any) that a ring changed or finished: the change is published before the waiters count is read,
// a waiter counts itself before it reads the change (both fenced), so one of them sees the other.
void notifyWaiters(Service& sv) {
    std::atomic_thread_fence(std::memory_order_seq_cst);
    if (sv.waiters.load(std::memory_order_relaxed) <= 0) return;
    { std::lock_guard<std::mutex> g(sv.doneLock); }
    sv.done.notify_all();
}

void run() {
#if defined(_WIN32)
    SetThreadDescription(GetCurrentThread(), L"osc-sampler-io");
#elif defined(__APPLE__)
    pthread_setname_np("osc-sampler-io");
#else
    pthread_setname_np(pthread_self(), "osc-sampler-io");
#endif
    Service& sv = service();
    auto d = std::make_unique<Decoder>();
    bool armed = false;  // `sleeping` raised before this pass
    for (;;) {
        {
            std::unique_lock<std::mutex> g(sv.lock);
            if (!sv.running) return;
            // released rings come back; of the active ones with room for their next unit, the one that runs out first
            pcm::Stream* best = nullptr;
            int64_t bestN = 0;
            float bestT = 0;
            const bool stall = sv.stall.load(std::memory_order_relaxed);
            for (auto& [streams, count] : sv.sets)
                for (uint32_t k = 0; k < count; ++k) {
                    pcm::Stream& st = streams[k];
                    const uint8_t state = st.state.load(std::memory_order_acquire);
                    if (state == pcm::Stream::Released) {
                        st.written.store(0, std::memory_order_relaxed);
                        st.consumed.store(0, std::memory_order_relaxed);
                        st.ioFresh = true;
                        st.ioDone.store(false, std::memory_order_relaxed);  // not a finished voice's, for a waiter of the next
                        st.state.store(pcm::Stream::Free, std::memory_order_release);
                        continue;
                    }
                    if (state != pcm::Stream::Active) continue;
                    const StreamSource& s = *static_cast<const StreamSource*>(st.source);
                    if (st.ioFresh) { st.ioFresh = false; st.ioDone = false; st.ioAt = s.head; st.ioZeros = s.tail ? pcm::kGuardPost : 0; }
                    if (stall || st.ioDone) continue;
                    const int64_t n = unitFrames(st, s), w = st.written.load(std::memory_order_relaxed);
                    const int64_t c = st.consumed.load(std::memory_order_acquire);
                    if (w + n - c > int64_t(pcm::kStreamFrames)) continue;
                    const float t = float(w - c) / std::max(st.speed.load(std::memory_order_relaxed), 1e-3f);  // output frames left
                    if (!best || t < bestT) { best = &st; bestN = n; bestT = t; }
                }
            if (best) {
                if (armed) { sv.sleeping.store(false, std::memory_order_relaxed); armed = false; }  // a post already made is one extra pass
                produce(*best, *static_cast<const StreamSource*>(best->source), bestN, *d);
                notifyWaiters(sv);
                const uint32_t pause = sv.throttle.load(std::memory_order_relaxed);
                g.unlock();
                if (pause) std::this_thread::sleep_for(std::chrono::microseconds(pause));
                continue;
            }
            sv.idle.fetch_add(1, std::memory_order_release);
            // nothing to do: sleep until a ring starts, is released or is read from. The flag goes up before one more pass,
            // the audio thread changes a ring before its waker reads the flag (both fenced): either that pass sees the
            // change or the waker sees the flag and posts.
            if (!armed) {
                sv.sleeping.store(true, std::memory_order_relaxed);
                std::atomic_thread_fence(std::memory_order_seq_cst);
                armed = true;
                continue;
            }
        }
        sv.wait();
        armed = false;
    }
}

}  // namespace

void attachStreams(pcm::Stream* streams, uint32_t count) {
    Service& sv = service();
    std::lock_guard<std::mutex> g(sv.lock);
    for (uint32_t k = 0; k < count; ++k) streams[k].await = awaitStream;
    sv.sets.emplace_back(streams, count);
    if (!sv.running) { sv.running = true; sv.thread = std::thread(run); }
}

void detachStreams(pcm::Stream* streams) {
    Service& sv = service();
    std::thread t;
    {
        std::lock_guard<std::mutex> g(sv.lock);
        sv.sets.erase(std::remove_if(sv.sets.begin(), sv.sets.end(), [&](const auto& x) { return x.first == streams; }), sv.sets.end());
        if (sv.sets.empty()) { sv.running = false; t = std::move(sv.thread); }
    }
    wakeStreams();
    if (t.joinable()) t.join();
}

void wakeStreams() {
    Service& sv = service();
    sv.wakes.fetch_add(1, std::memory_order_relaxed);
    std::atomic_thread_fence(std::memory_order_seq_cst);  // the ring's change before the flag (see run)
    if (sv.sleeping.load(std::memory_order_relaxed) && sv.sleeping.exchange(false, std::memory_order_relaxed)) sv.post();
}

uint64_t streamWakes() { return service().wakes.load(std::memory_order_relaxed); }
void awaitStream(pcm::Stream& st, int64_t frames) {
    Service& sv = service();
    const auto until = std::chrono::steady_clock::now() + std::chrono::seconds(2);  // a stalled thread must not hang a render
    const auto ready = [&] { return st.written.load(std::memory_order_acquire) >= frames || st.ioDone.load(std::memory_order_acquire); };
    sv.waiters.fetch_add(1, std::memory_order_seq_cst);
    std::atomic_thread_fence(std::memory_order_seq_cst);
    wakeStreams();
    {
        std::unique_lock<std::mutex> g(sv.doneLock);
        while (!ready() && sv.done.wait_until(g, until) != std::cv_status::timeout) {}
    }
    sv.waiters.fetch_sub(1, std::memory_order_relaxed);
}

std::unique_lock<std::mutex> holdStreams() { return std::unique_lock<std::mutex>(service().lock); }

void stallStreams(bool on) { service().stall.store(on); wakeStreams(); }

void throttleStreams(uint32_t microseconds) { service().throttle.store(microseconds); }

void settleStreams() {
    Service& sv = service();
    const uint64_t i0 = sv.idle.load(std::memory_order_acquire);
    while (sv.idle.load(std::memory_order_acquire) < i0 + 2) { wakeStreams(); std::this_thread::sleep_for(std::chrono::microseconds(20)); }
}

uint64_t idleStreamPasses() { return service().idle.load(std::memory_order_relaxed); }

}  // namespace pcmshell
