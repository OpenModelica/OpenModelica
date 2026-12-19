/*
 * This file belongs to the OpenModelica Run-Time System
 *
 * Copyright (c) 1998-2026, Open Source Modelica Consortium (OSMC), c/o Linköpings
 * universitet, Department of Computer and Information Science, SE-58183 Linköping, Sweden. All rights
 * reserved.
 *
 * THIS PROGRAM IS PROVIDED UNDER THE TERMS OF THE BSD NEW LICENSE OR THE
 * AGPL VERSION 3 LICENSE OR THE OSMC PUBLIC LICENSE (OSMC-PL) VERSION 1.8. ANY
 * USE, REPRODUCTION OR DISTRIBUTION OF THIS PROGRAM CONSTITUTES RECIPIENT'S
 * ACCEPTANCE OF THE BSD NEW LICENSE OR THE OSMC PUBLIC LICENSE OR THE AGPL
 * VERSION 3, ACCORDING TO RECIPIENTS CHOICE.
 *
 * The OpenModelica software and the OSMC (Open Source Modelica Consortium) Public License
 * (OSMC-PL) are obtained from OSMC, either from the above address, from the URLs:
 * http://www.openmodelica.org or https://github.com/OpenModelica/ or
 * http://www.ida.liu.se/projects/OpenModelica, and in the OpenModelica distribution. GNU
 * AGPL version 3 is obtained from: https://www.gnu.org/licenses/licenses.html#GPL. The BSD NEW
 * License is obtained from: http://www.opensource.org/licenses/BSD-3-Clause.
 *
 * This program is distributed WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE, EXCEPT AS EXPRESSLY
 * SET FORTH IN THE BY RECIPIENT SELECTED SUBSIDIARY LICENSE CONDITIONS OF
 * OSMC-PL.
 *
 */

#pragma once
#ifndef id_pm_level_pool_hpp
#define id_pm_level_pool_hpp

#include <atomic>
#include <chrono>
#include <condition_variable>
#include <cstddef>
#include <mutex>
#include <thread>
#include <vector>

#if defined(__x86_64__) || defined(__i386__) || defined(_M_X64) || defined(_M_IX86)
#include <immintrin.h>
#define PM_SPIN_PAUSE() _mm_pause()
#else
#define PM_SPIN_PAUSE() std::this_thread::yield()
#endif

namespace openmodelica { namespace parmodelica {

/*! Threads that run the items of one level. An item always runs on the same
    thread, so the data of its tasks stays in the caches of one core from one
    evaluation to the next. The caller is one of the threads. */
template <typename Item>
class LevelPool {
    struct alignas(64) Counter {
        std::atomic<unsigned long> value{0};
    };

    const size_t             threads;
    std::vector<std::thread> workers;
    Counter                  generation;
    std::vector<Counter>     finished; /* the generation that a worker has done */
    std::atomic<bool>        stop{false};
    std::atomic<int>         sleepers{0};
    std::mutex               lock;
    std::condition_variable  wake;
    Item* const*             items = nullptr;
    size_t                   count = 0;

    /* The levels of one evaluation follow each other at once, and the next
       evaluation comes after one step of the solver: a worker that sleeps
       between them wakes up too late. */
    static std::chrono::microseconds spin_time() { return std::chrono::microseconds(1000); }

    void run_share(size_t w) const {
        const size_t end = (w + 1) * count / threads;
        for (size_t i = w * count / threads; i < end; ++i)
            items[i]->execute();
    }

    bool has_work(unsigned long seen) const {
        return generation.value.load() != seen || stop.load();
    }

    void wait_for_work(unsigned long seen) {
        const std::chrono::steady_clock::time_point start = std::chrono::steady_clock::now();
        for (unsigned spins = 1; !has_work(seen); ++spins) {
            PM_SPIN_PAUSE();
            if (spins % 256 == 0 && std::chrono::steady_clock::now() - start > spin_time()) {
                std::unique_lock<std::mutex> held(lock);
                sleepers.fetch_add(1);
                wake.wait(held, [&] { return has_work(seen); });
                sleepers.fetch_sub(1);
            }
        }
    }

    void work(size_t w) {
        unsigned long seen = 0;
        while (true) {
            wait_for_work(seen);
            if (stop.load())
                return;
            seen = generation.value.load();
            run_share(w);
            finished[w].value.store(seen, std::memory_order_release);
        }
    }

    void wake_sleepers() {
        if (sleepers.load() > 0) {
            std::lock_guard<std::mutex> held(lock);
            wake.notify_all();
        }
    }

  public:
    explicit LevelPool(size_t n) : threads(n ? n : 1), finished(threads) {
        for (size_t w = 1; w < threads; ++w)
            workers.emplace_back([this, w] { work(w); });
    }

    ~LevelPool() {
        stop.store(true);
        wake_sleepers();
        for (std::thread& t : workers)
            t.join();
    }

    LevelPool(const LevelPool&) = delete;
    LevelPool& operator=(const LevelPool&) = delete;

    /*! Runs its[0..n). Thread w has the w-th of the equal parts of the items. */
    void run(Item* const* its, size_t n) {
        items = its;
        count = n;
        const unsigned long g = generation.value.load() + 1;
        generation.value.store(g);
        wake_sleepers();
        run_share(0);
        for (size_t w = 1; w < threads; ++w) {
            for (unsigned spins = 1; finished[w].value.load(std::memory_order_acquire) != g; ++spins) {
                if (spins % 4096 == 0)
                    std::this_thread::yield();
                else
                    PM_SPIN_PAUSE();
            }
        }
    }
};

}} // namespace openmodelica::parmodelica

#endif
